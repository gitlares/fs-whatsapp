//! The account switcher: our own avatar at the foot of the navigation rail
//! opens a menu of the numbers linked here and a way to add another. The
//! settings keep their own button above it.

use crate::{
    app::App,
    i18n::gettext,
    model::{AccountId, Action},
};
use std::{cell::RefCell, ffi::c_void};

#[cfg(any(test, feature = "demo"))]
#[path = "../demo/account_menu.rs"]
pub(crate) mod fixture;

/// What the switcher lists for one account.
struct Entry {
    id: AccountId,
    name: String,
    detail: String,
    #[cfg(any(test, feature = "demo"))]
    me: String,
    picture: Option<std::path::PathBuf>,
    unread: u32,
    current: bool,
    /// Whether this account's desktop notifications are off.
    muted: bool,
}

fn entries(app: &mut App) -> Vec<Entry> {
    let locale = app.locale;
    let active = app.active;
    (0..app.accounts.len())
        .map(|index| {
            let account = &mut app.accounts[index];
            let me = account.me.clone().unwrap_or_default();
            let picture = (!me.is_empty()).then(|| account.avatar(&me)).flatten();
            let name = account.display_label(locale);
            let detail = if account.is_linked() {
                account
                    .phone()
                    .filter(|phone| *phone != name)
                    .unwrap_or_default()
            } else {
                gettext(locale, "Not linked").into_owned()
            };
            Entry {
                id: account.id.clone(),
                name,
                detail,
                #[cfg(any(test, feature = "demo"))]
                me,
                picture,
                unread: account.unread_chat_count(),
                current: index == active,
                muted: !account.settings.notifications,
            }
        })
        .collect()
}

/// What the bell of an account row does when clicked.
fn bell_label(app: &App, entry: &Entry) -> String {
    if entry.muted {
        gettext(app.locale, "Unmute notifications").into_owned()
    } else {
        gettext(app.locale, "Mute notifications").into_owned()
    }
}

/// What a screen reader says for an account row.
fn row_label(app: &App, entry: &Entry) -> String {
    let mut label = entry.name.clone();
    if !entry.detail.is_empty() {
        label.push_str(", ");
        label.push_str(&entry.detail);
    }
    if entry.unread > 0 {
        label.push_str(", ");
        label.push_str(
            &gettext(app.locale, "{count} unread chats")
                .replace("{count}", &entry.unread.to_string()),
        );
    }
    if entry.muted {
        label.push_str(", ");
        label.push_str(&gettext(app.locale, "notifications muted"));
    }
    label
}

/// No account identifiers cross into the popover. Bind the buttons to the
/// ids in the originating snapshot, even if another account is later added.
struct Picker {
    owner: AccountId,
    ids: Vec<AccountId>,
    actions: Vec<Action>,
    pending: Option<([f32; 4], Vec<u8>)>,
    visible: bool,
    closed: bool,
}
thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    fn fs_account_picker(
        view: *mut c_void,
        anchor: *const f64,
        rows: *const u8,
        length: usize,
        notify: extern "C" fn(i32, i32),
    );
    fn fs_account_dismiss();
}

extern "C" fn notify(index: i32, event: i32) {
    PICKER.with_borrow_mut(|state| {
        let Some(picker) = state.as_mut().filter(|p| !p.closed) else {
            return;
        };
        match event {
            0 => picker.closed = true,
            1 => picker.actions.push(Action::AddAccount),
            2..=4 => {
                if let Some(id) = picker.ids.get(index as usize) {
                    picker.actions.push(match event {
                        2 => Action::SwitchAccount(id.clone()),
                        _ => Action::SetAccountNotifications(id.clone(), event == 4),
                    });
                }
            }
            _ => {}
        }
    });
    crate::macos::wake_process();
}

impl Picker {
    fn new(app: &mut App, rect: [f32; 4]) -> Self {
        let entries = entries(app);
        let rows: Vec<_> = entries
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "name": entry.name,
                    "detail": entry.detail,
                    "picture": entry.picture.as_deref().and_then(|path| path.to_str()),
                    "unread": entry.unread,
                    "current": entry.current,
                    "muted": entry.muted,
                    "access": row_label(app,entry),
                    "bell": bell_label(app,entry),
                })
            })
            .collect();
        let payload = serde_json::json!({
            "rows": rows,
            "add": gettext(app.locale,"Add account"),
            "mute": gettext(app.locale,"Mute notifications"),
            "unmute": gettext(app.locale,"Unmute notifications"),
        });
        Self {
            owner: app.core.id.clone(),
            ids: entries.into_iter().map(|entry| entry.id).collect(),
            actions: Vec::new(),
            pending: Some((rect, payload.to_string().into_bytes())),
            visible: true,
            closed: false,
        }
    }
}

pub(super) fn update(app: &mut App, rect: [f32; 4], clicked: bool) {
    let show = std::mem::take(&mut app.account_menu) || clicked;
    if app.dialog.is_some() || app.app_lock.is_locked() || app.call_screen_up() {
        return;
    }
    PICKER.with_borrow_mut(|state| {
        if let Some(picker) = state {
            if picker.owner != app.core.id {
                return;
            }
            picker.visible = true;
            for action in picker.actions.drain(..) {
                match &action {
                    Action::SwitchAccount(id) if id == &picker.owner => continue,
                    Action::SwitchAccount(id) | Action::SetAccountNotifications(id, _)
                        if !app.accounts.iter().any(|account| &account.id == id) =>
                    {
                        continue;
                    }
                    _ => app.actions.push(action),
                }
            }
            if !picker.closed {
                return;
            }
            *state = None;
        }
        if show {
            *state = Some(Picker::new(app, rect));
        }
    });
}

/// Called once after window layout, using its borrowed NSView. A hidden
/// rail (lock, media viewer, call) must also drop the popover and its ids.
pub fn sync(host: crate::macos::WindowHost<'_>, ppp: f32, covered: bool) {
    let Some(view) = host.view() else { return };
    let (dismiss, pending) = PICKER.with_borrow_mut(|state| {
        let Some(p) = state else { return (false, None) };
        if covered || !std::mem::take(&mut p.visible) {
            *state = None;
            return (true, None);
        }
        (false, p.pending.take())
    });
    if dismiss {
        // SAFETY: host.view() only supplies a main-thread window.
        unsafe { fs_account_dismiss() };
    }
    if let Some(([x, y, w, h], bytes)) = pending {
        let anchor = [x, y, w, h, ppp].map(f64::from);
        // SAFETY: Swift decodes the bytes and copies geometry during this call.
        unsafe { fs_account_picker(view, anchor.as_ptr(), bytes.as_ptr(), bytes.len(), notify) };
    }
}
pub(crate) fn close() {
    if PICKER.take().is_some() && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: on the window's main thread.
        unsafe { fs_account_dismiss() };
    }
}

/// The demo compositor receives straight RGBA, borrowed for this one draw.
#[cfg(feature = "demo")]
pub fn overlay(buffer: &mut image::RgbaImage) {
    unsafe extern "C" {
        fn fs_accounts_overlay(bytes: *mut u8, width: u32, height: u32);
    }
    let (width, height) = buffer.dimensions();
    // SAFETY: the image contains width * height * 4 contiguous bytes. Swift
    // draws synchronously, and never keeps the pointer after returning.
    unsafe { fs_accounts_overlay(buffer.as_mut_ptr(), width, height) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{paths::AppDirs, settings::Settings};

    #[test]
    fn account_picker_keeps_target_and_ignores_clicks_after_dismissal() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        let owner = app.core.id.clone();
        update(&mut app, [0.; 4], true);
        notify(8, 3);
        notify(0, 3);
        notify(0, 4);
        notify(0, 2);
        notify(0, 1);
        notify(0, 0);
        notify(0, 1);
        update(&mut app, [0.; 4], false);
        assert_eq!(
            app.actions,
            vec![
                Action::SetAccountNotifications(owner.clone(), false),
                Action::SetAccountNotifications(owner, true),
                Action::AddAccount,
            ]
        );
        assert!(PICKER.take().is_none());
    }
}
