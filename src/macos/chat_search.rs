//! In-place AppKit editor for the list and conversation searches. Rust still owns the query,
//! navigation and results. AppKit draws the text even between edits.
use crate::{
    app::App,
    macos::ControlInput,
    macos::WindowHost,
    model::{AccountId, ChatId},
};

use std::{cell::RefCell, ffi::c_void};

type Notify = extern "C" fn(*const u8, usize, i32);

unsafe extern "C" {
    fn fs_chat_search(
        view: *mut c_void,
        conversation: bool,
        focus: bool,
        geometry: *const f64,
        text: *const u8,
        size: usize,
        label: *const u8,
        length: usize,
        rgb: *const u8,
        notify: Notify,
    ) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    List,
    Conversation,
}

struct Editor {
    owner: AccountId,
    field: Field,
    chat: Option<ChatId>,
    pending: Option<String>,
    keys: Vec<ControlInput>,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

fn available(app: &App, id: Field) -> bool {
    app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && (id == Field::List
            || (id == Field::Conversation
                && app.chat_search_visible()
                && !app.chat_search_calendar))
}

impl Editor {
    fn matches(&self, app: &App, id: Field) -> bool {
        self.field == id
            && available(app, id)
            && self.owner == app.id
            && (id == Field::List || self.chat == app.open_chat)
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
            editor.keys.push(match command {
                1 => ControlInput::Up,
                2 => ControlInput::Down,
                3 => ControlInput::Enter,
                4 => ControlInput::Escape,
                5 | 6 => ControlInput::Tab {
                    reverse: command == 6,
                },
                _ => return,
            });
        }
        super::wake_process();
    });
}

/// Feed navigation through the same shortcuts as the original field.
pub(crate) fn input(app: &App, deliver: impl FnMut(ControlInput)) {
    EDITOR.with_borrow_mut(|slot| {
        if let Some(editor) = slot {
            if editor.matches(app, editor.field) {
                editor.keys.drain(..).for_each(deliver);
            } else {
                editor.pending = None;
                editor.keys.clear();
            }
        }
    });
}

pub(crate) fn take_query(app: &App, id: Field) -> Option<String> {
    EDITOR.with_borrow_mut(|slot| {
        let editor = slot.as_mut()?;
        if !editor.matches(app, id) {
            return None;
        }
        editor.pending.take()
    })
}

struct Placement([f32; 3], [u8; 4], String);

thread_local! {
    static PLACEMENTS: RefCell<[Option<Placement>; 2]> = const { RefCell::new([None, None]) };
}

pub(crate) fn place(field: Field, geometry: [f32; 3], ink: [u8; 4], hint: &str) {
    PLACEMENTS.with_borrow_mut(|slots| {
        slots[field as usize] = Some(Placement(geometry, ink, hint.into()))
    });
}

pub fn close() {
    EDITOR.take();
    PLACEMENTS.take();
}

/// The final focused field can change after layout, including through Tab.
pub(crate) fn sync(app: &App, focused: Option<Field>, ppp: f32, host: WindowHost<'_>) {
    let mut placements = PLACEMENTS.take();
    let Some(view) = host.view() else { return };
    let mut editing = None;
    for field in [Field::List, Field::Conversation] {
        let conversation = field == Field::Conversation;
        let placement = placements[field as usize].take().filter(|_| {
            app.accounts.get(app.active).is_some()
                && !app.app_lock.is_locked()
                && app.dialog.is_none()
                && !app.call_screen_up()
                && !app.media_overlay_up()
                && (!conversation || app.chat_search_visible())
        });
        let Some(Placement(rect, color, hint)) = placement else {
            // SAFETY: null geometry removes only this field without reading slices.
            unsafe {
                fs_chat_search(
                    view,
                    conversation,
                    false,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    notify,
                );
            }
            continue;
        };
        let focus = focused == Some(field)
            && available(app, field)
            && EDITOR.with_borrow(|slot| slot.as_ref().is_none_or(|old| old.matches(app, field)));
        let geometry = [rect[0], rect[1], rect[2], ppp].map(f64::from);
        let text = if conversation {
            &app.chat_search
        } else {
            &app.search
        };
        // SAFETY: host borrows the main-thread NSView. AppKit copies the slices
        // synchronously and retains only the static callback.
        if unsafe {
            fs_chat_search(
                view,
                conversation,
                focus,
                geometry.as_ptr(),
                text.as_ptr(),
                text.len(),
                hint.as_ptr(),
                hint.len(),
                color.as_ptr(),
                notify,
            )
        } {
            editing = Some(field);
        }
    }
    EDITOR.with_borrow_mut(|slot| {
        if slot.as_ref().map(|old| old.field) != editing {
            *slot = editing.map(|field| Editor {
                owner: app.id.clone(),
                field,
                chat: if field == Field::Conversation {
                    app.open_chat.clone()
                } else {
                    None
                },
                pending: None,
                keys: Vec::new(),
            });
            super::wake_process();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_fields_keep_their_placement_when_focus_moves() {
        close();
        for field in [Field::List, Field::Conversation, Field::List] {
            place(field, [8., 20., 140.], [0, 0, 0, 255], "Search");
        }
        for placement in PLACEMENTS.take() {
            assert_eq!(placement.unwrap().0, [8., 20., 140.]);
        }
        assert!(PLACEMENTS.take().iter().all(Option::is_none));
    }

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
                owner: app.id.clone(),
                field: Field::Conversation,
                chat: app.open_chat.clone(),
                pending: Some("café".into()),
                keys: Vec::new(),
            });
        });
        assert_eq!(take_query(&app, Field::List), None);
        assert_eq!(
            take_query(&app, Field::Conversation).as_deref(),
            Some("café")
        );
        assert_eq!(take_query(&app, Field::Conversation), None);
        notify(b"abc".as_ptr(), 3, 0);
        app.open_chat = Some("other".into());
        assert_eq!(take_query(&app, Field::Conversation), None);
        close();
    }

    #[test]
    fn chat_search_native_edits_keep_unicode_and_navigation_separate() {
        EDITOR.with_borrow_mut(|slot| {
            *slot = Some(Editor {
                owner: AccountId("fixture".into()),
                field: Field::List,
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
        assert_eq!(
            editor.keys,
            [
                ControlInput::Up,
                ControlInput::Down,
                ControlInput::Enter,
                ControlInput::Escape,
                ControlInput::Tab { reverse: false },
                ControlInput::Tab { reverse: true },
            ]
        );
    }
}
