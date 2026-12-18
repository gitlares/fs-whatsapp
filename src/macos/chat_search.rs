//! In-place AppKit editor for the list and conversation searches. Rust still owns the query,
//! navigation and results. The editor lives only while this field has focus.
use crate::{
    app::App,
    model::{AccountId, ChatId},
    ui::pane,
};
use egui::{Color32, Context, Event, Id, Key, Modifiers, RawInput, Rect, Ui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, ffi::c_void};

type Notify = extern "C" fn(*const u8, usize, i32);

unsafe extern "C" {
    fn fs_chat_search(
        view: *mut c_void,
        geometry: *const f64,
        text: *const u8,
        size: usize,
        label: *const u8,
        length: usize,
        rgb: *const u8,
        notify: Notify,
    ) -> bool;
}

struct Editor {
    ctx: Context,
    owner: AccountId,
    field: Id,
    chat: Option<ChatId>,
    pending: Option<String>,
    keys: Vec<Event>,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

fn list_field() -> Id {
    Id::unique("chat-search")
}

fn available(app: &App, id: Id) -> bool {
    app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && (id == list_field()
            || (id == pane::field_id() && app.chat_search_visible() && !app.chat_search_calendar))
}

impl Editor {
    fn matches(&self, app: &App, id: Id) -> bool {
        self.field == id
            && available(app, id)
            && self.owner == app.id
            && (id == list_field() || self.chat == app.open_chat)
    }
}

extern "C" fn notify(bytes: *const u8, len: usize, command: i32) {
    EDITOR.with_borrow_mut(|slot| {
        let Some(editor) = slot else { return };
        if command == 0 && !bytes.is_null() {
            // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
            let data = unsafe { std::slice::from_raw_parts(bytes, len) };
            editor.pending = std::str::from_utf8(data).ok().map(str::to_owned);
        } else {
            let key = match command {
                1 => Key::ArrowUp,
                2 => Key::ArrowDown,
                3 => Key::Enter,
                4 => Key::Escape,
                5 | 6 => Key::Tab,
                _ => return,
            };
            let modifiers = Modifiers {
                shift: command == 6,
                ..Default::default()
            };
            for pressed in [true, false] {
                editor.keys.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
        }
        editor.ctx.request_repaint();
    });
}

/// Feed navigation through the same shortcuts as the original field.
pub fn input(app: &App, input: &mut RawInput) {
    EDITOR.with_borrow_mut(|slot| {
        if let Some(editor) = slot {
            if editor.matches(app, editor.field) {
                input.events.append(&mut editor.keys);
            } else {
                editor.pending = None;
                editor.keys.clear();
            }
        }
    });
}

pub(crate) fn take_query(app: &App, id: Id) -> Option<String> {
    EDITOR.with_borrow_mut(|slot| {
        let editor = slot.as_mut()?;
        if !editor.matches(app, id) {
            return None;
        }
        editor.pending.take()
    })
}

#[derive(Clone)]
struct Placement(Id, Rect, Color32, String);

pub(crate) fn place(ui: &Ui, id: Id, rect: Rect, ink: Color32, hint: &str) -> bool {
    if (id != list_field() && id != pane::field_id())
        || !ui.is_enabled()
        || !ui.clip_rect().contains_rect(rect)
        || !ui.memory(|m| m.has_focus(id))
        || egui::Popup::is_any_open(ui.ctx())
    {
        return false;
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            list_field().with("native"),
            Some(Placement(id, rect, ink, hint.into())),
        )
    });
    EDITOR.with_borrow(|slot| slot.as_ref().is_some_and(|editor| editor.field == id))
}

/// Release the old window's repaint handle before the shell reopens.
pub fn close() {
    EDITOR.take();
}

/// Called after layout so a hidden sidebar or a modal cannot strand the editor.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    let layout = ctx.data_mut(|data| {
        data.remove_temp::<Option<Placement>>(list_field().with("native"))
            .flatten()
    });
    let active = EDITOR.with_borrow(Option::is_some);
    if layout.is_none() && !active {
        return;
    }
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr();
    // Tear down the shared field editor before switching searches. AppKit
    // selection, marked text and undo history belong to the old search.
    let show = layout.filter(|Placement(id, ..)| {
        available(app, *id)
            && ctx.memory(|m| m.has_focus(*id))
            && !egui::Popup::is_any_open(ctx)
            && EDITOR
                .with_borrow(|slot| slot.as_ref().is_none_or(|editor| editor.matches(app, *id)))
    });
    let mounted = if let Some(Placement(id, rect, color, hint)) = &show {
        let geometry = [
            rect.left(),
            rect.center().y,
            rect.width(),
            ctx.pixels_per_point(),
        ]
        .map(f64::from);
        let text = if *id == pane::field_id() {
            &app.chat_search
        } else {
            &app.search
        };
        // SAFETY: eframe owns this main-thread NSView. AppKit copies the slices
        // synchronously and retains only the static callback.
        unsafe {
            fs_chat_search(
                view,
                geometry.as_ptr(),
                text.as_ptr(),
                text.len(),
                hint.as_ptr(),
                hint.len(),
                color.to_array().as_ptr(),
                notify,
            )
        }
    } else {
        // SAFETY: null geometry removes the child without reading any slices.
        unsafe {
            fs_chat_search(
                view,
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                notify,
            )
        }
    };
    EDITOR.with_borrow_mut(|slot| {
        if !mounted {
            *slot = None;
        } else if slot.is_none()
            && let Some(Placement(field, ..)) = show
        {
            *slot = Some(Editor {
                ctx: ctx.clone(),
                owner: app.id.clone(),
                field,
                chat: if field == pane::field_id() {
                    app.open_chat.clone()
                } else {
                    None
                },
                pending: None,
                keys: Vec::new(),
            });
        }
    });
    if active != mounted {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_cannot_consume_pending_conversation_search() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        app.open_chat = Some("example".into());
        app.chat_search_open = true;
        EDITOR.with_borrow_mut(|slot| {
            *slot = Some(Editor {
                ctx: Context::default(),
                owner: app.id.clone(),
                field: pane::field_id(),
                chat: app.open_chat.clone(),
                pending: Some("café".into()),
                keys: Vec::new(),
            });
        });
        assert_eq!(take_query(&app, list_field()), None);
        assert_eq!(take_query(&app, pane::field_id()).as_deref(), Some("café"));
        assert_eq!(take_query(&app, pane::field_id()), None);
        notify(b"abc".as_ptr(), 3, 0);
        app.open_chat = Some("other".into());
        assert_eq!(take_query(&app, pane::field_id()), None);
        close();
    }

    #[test]
    fn chat_search_native_edits_keep_unicode_and_navigation_separate() {
        EDITOR.with_borrow_mut(|slot| {
            *slot = Some(Editor {
                ctx: Context::default(),
                owner: AccountId("fixture".into()),
                field: list_field(),
                chat: None,
                pending: None,
                keys: Vec::new(),
            });
        });
        for value in ["a", "Áda 🧑🏽‍💻"] {
            notify(value.as_ptr(), value.len(), 0);
        }
        for command in 1..=6 {
            notify(std::ptr::null(), 0, command);
        }
        let editor = EDITOR.take().unwrap();
        assert_eq!(editor.pending.as_deref(), Some("Áda 🧑🏽‍💻"));
        let expected = [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::Enter,
            Key::Escape,
            Key::Tab,
            Key::Tab,
        ];
        assert_eq!(editor.keys.len(), expected.len() * 2);
        for (index, event) in editor.keys.iter().enumerate() {
            let Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } = event
            else {
                panic!("unexpected event")
            };
            assert_eq!(*key, expected[index / 2]);
            assert_eq!(*pressed, index % 2 == 0);
            assert_eq!(modifiers.shift, index >= 10);
        }
    }
}
