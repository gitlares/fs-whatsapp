//! The query field lives inside the Swift inspector. A pending edit belongs
//! to one account and conversation and expires when the field is unmounted.
use crate::{
    app::App,
    model::{AccountId, ChatId},
};
use std::cell::RefCell;

struct Editor {
    owner: AccountId,
    chat: Option<ChatId>,
    pending: Option<String>,
    keys: [bool; 3],
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

impl Editor {
    fn matches(&self, app: &App) -> bool {
        self.owner == app.account().id && self.chat == app.open_chat
    }
}

pub(crate) fn mount(app: &App) {
    EDITOR.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|editor| !editor.matches(app)) {
            *slot = Some(Editor {
                owner: app.account().id.clone(),
                chat: app.open_chat.clone(),
                pending: None,
                keys: [false; 3],
            });
        }
    });
}

pub(crate) extern "C" fn notify(bytes: *const u8, len: usize, command: i32) {
    EDITOR.with_borrow_mut(|slot| {
        let Some(editor) = slot else { return };
        match command {
            0 => {
                let data = if len == 0 {
                    &[]
                } else if !bytes.is_null() {
                    // SAFETY: the Swift callback borrows this slice only for this call.
                    unsafe { std::slice::from_raw_parts(bytes, len) }
                } else {
                    return;
                };
                editor.pending = std::str::from_utf8(data).ok().map(str::to_owned);
            }
            1..=3 => editor.keys[command as usize - 1] = true,
            _ => return,
        }
        super::wake_process();
    });
}

pub(crate) fn take(app: &App) -> (Option<String>, [bool; 3]) {
    EDITOR.with_borrow_mut(|slot| {
        if let Some(editor) = slot
            && app.accounts.get(app.active).is_some()
            && editor.matches(app)
            && app.chat_search_visible()
            && !app.app_lock.is_locked()
            && app.dialog.is_none()
            && !app.call_screen_up()
            && !app.media_overlay_up()
            && !app.dropping
        {
            return (editor.pending.take(), std::mem::take(&mut editor.keys));
        }
        *slot = None;
        Default::default()
    })
}

pub fn close() {
    EDITOR.take();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_and_navigation_are_bound_to_the_current_chat() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        app.open_chat = Some("example".into());
        app.chat_search_open = true;
        mount(&app);
        for text in ["a", "Áda 🧑🏽‍💻"] {
            notify(text.as_ptr(), text.len(), 0);
        }
        notify(std::ptr::null(), 0, 2);
        assert_eq!(take(&app), (Some("Áda 🧑🏽‍💻".into()), [false, true, false]));
        notify(std::ptr::null(), 0, 0);
        assert_eq!(take(&app).0, Some(String::new()));
        notify(b"abc".as_ptr(), 3, 0);
        app.open_chat = Some("other".into());
        assert_eq!(take(&app), Default::default());
        close();
    }
}
