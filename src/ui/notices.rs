//! Connection status and window-level notices. Resolve button clicks against
//! the displayed message, even when a preceding transient notice has expired.
use crate::{
    app::{App, INFO_TOAST_LIFETIME},
    backend::LinkStatus,
    i18n::gettext,
    macos::WindowHost,
    model::{AccountId, Action, Toast, ToastKind},
    theme::{Color32, Icon},
};
use serde::Serialize;
use std::{cell::RefCell, ffi::c_void, time::Instant};

#[derive(Serialize, PartialEq)]
struct Banner {
    rect: [f32; 4],
    text: String,
    svg: &'static str,
    color: u32,
    retry: Option<String>,
}

#[derive(Serialize, PartialEq)]
struct Message {
    text: String,
    error: bool,
    #[serde(serialize_with = "age")]
    created: Instant,
}
fn age<S: serde::Serializer>(created: &Instant, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_f32(created.elapsed().as_secs_f32())
}

impl From<&Toast> for Message {
    fn from(toast: &Toast) -> Self {
        Self {
            text: toast.message.clone(),
            error: toast.kind == ToastKind::Error,
            created: toast.created,
        }
    }
}

impl Message {
    fn action(&self, current: &[Toast], copy: bool) -> Option<Action> {
        if !self.error {
            return None;
        }
        let index = current.iter().position(|t| {
            t.kind == ToastKind::Error && t.created == self.created && t.message == self.text
        })?;
        Some(if copy {
            Action::CopyText(self.text.clone())
        } else {
            Action::DismissToast(index)
        })
    }
}

#[derive(Serialize, PartialEq)]
struct Display {
    #[serde(skip)]
    owner: AccountId,
    area: [f32; 4],
    bottom: f32,
    lifetime: f32,
    banner: Option<Banner>,
    messages: Vec<Message>,
    colors: [u32; 5],
    copy: String,
    dismiss: String,
}

#[derive(Default)]
struct State {
    pending: Option<Banner>,
    shown: Option<Display>,
    serial: u64,
    clicked: Option<(i32, usize)>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

unsafe extern "C" {
    fn fs_notices_update(
        host: *mut c_void,
        bytes: *const u8,
        count: usize,
        ppp: f64,
        serial: u64,
        notify: extern "C" fn(u64, i32, usize),
    ) -> bool;
    fn fs_notices_close();
}

extern "C" fn notify(serial: u64, command: i32, index: usize) {
    STATE.with_borrow_mut(|s| {
        if s.serial == serial && s.shown.is_some() {
            s.clicked = Some((command, index));
        }
    });
    crate::macos::wake_process();
}

pub fn begin(app: &mut App) {
    STATE.with_borrow_mut(|s| {
        s.pending = None;
        let Some((command, index)) = s.clicked.take() else {
            return;
        };
        let Some(old) = &s.shown else { return };
        if app.app_lock.is_locked()
            || app.dialog.is_some()
            || app
                .accounts
                .get(app.active)
                .is_none_or(|a| a.id != old.owner)
        {
            return;
        }
        let action = match command {
            0 if old.banner.as_ref().is_some_and(|b| b.retry.is_some()) && can_retry(&app.link) => {
                Some(Action::Reconnect)
            }
            1 | 2 => old
                .messages
                .get(index)
                .and_then(|item| item.action(&app.toasts, command == 1)),
            _ => None,
        };
        if let Some(action) = action {
            app.actions.push(action);
        }
    })
}

fn can_retry(link: &LinkStatus) -> bool {
    matches!(
        link,
        LinkStatus::Disconnected { .. } | LinkStatus::Failed(_)
    )
}
fn rgba(color: Color32) -> u32 {
    u32::from_be_bytes(color.to_srgba_unmultiplied())
}

/// Reserve the banner at the top of the detail column only on pages
/// without their own status line. Progress events already wake the window.
pub fn banner(app: &App, area: [f32; 4]) -> [f32; 4] {
    let p = app.palette;
    let locale = app.locale;
    let (icon, text, color) = match &app.link {
        LinkStatus::Connected if app.syncing => (
            Icon::Refresh,
            match app.sync_percent {
                Some(percent) => gettext(locale, "Loading chat history… {percent}%")
                    .replace("{percent}", &percent.to_string()),
                None => gettext(locale, "Loading chat history…").into_owned(),
            },
            p.accent,
        ),
        LinkStatus::Connected => return area,
        LinkStatus::Starting | LinkStatus::Connecting => (
            Icon::Refresh,
            gettext(locale, "Connecting to WhatsApp…").into_owned(),
            p.secondary,
        ),
        LinkStatus::Disconnected { reason } => (
            Icon::WifiOff,
            gettext(locale, "Offline ({reason}). Reconnecting…").replace("{reason}", reason),
            p.warning,
        ),
        LinkStatus::Failed(message) => (Icon::CircleAlert, message.clone(), p.danger),
        LinkStatus::Unlinked { .. } | LinkStatus::LoggedOut => (
            Icon::Smartphone,
            gettext(locale, "Not linked to a phone").into_owned(),
            p.warning,
        ),
    };
    let [x, y, w, h] = area;
    let retry = can_retry(&app.link).then(|| gettext(locale, "Retry").into_owned());
    let height = h.min(if retry.is_some() { 42. } else { 34. });
    let value = Banner {
        rect: [x, y, w, height],
        text,
        svg: std::str::from_utf8(icon.bytes()).expect("embedded SVG"),
        color: rgba(color),
        retry,
    };
    STATE.with_borrow_mut(|s| s.pending = Some(value));
    [x, y + height, w, h - height]
}

/// The photo viewer alone covers the chat, so notices go above it.
fn over_viewer(app: &App) -> bool {
    app.image_preview.is_some()
        && app.sticker_view.is_none()
        && app.picture_edit.is_none()
        && app.camera.is_none()
}

pub fn sync(app: &mut App, host: WindowHost<'_>, area: [f32; 4], ppp: f32) {
    let banner = STATE.with_borrow_mut(|s| s.pending.take());
    let Some(view) = host.view() else { return };
    // Copying from the photo viewer must say whether it worked.
    let viewing = over_viewer(app);
    if app.app_lock.is_locked()
        || app.accounts.get(app.active).is_none()
        || (app.media_overlay_up() && !viewing)
        || (app.toasts.is_empty() && banner.is_none())
    {
        close();
        return;
    }
    let p = app.palette;
    let bottom = if viewing {
        area[1] + area[3] - 110.
    } else {
        super::conversation::bounds().map_or(area[1] + area[3] - 20., |r| r[1] - 12.)
    };
    let data = Display {
        owner: app.account().id.clone(),
        area,
        bottom,
        lifetime: INFO_TOAST_LIFETIME.as_secs_f32(),
        banner: banner.filter(|_| !app.call_screen_up() && !viewing),
        messages: app.toasts.iter().map(Message::from).collect(),
        colors: [p.panel, p.text, p.accent, p.danger, p.secondary].map(rgba),
        copy: gettext(app.locale, "Copy this message").into_owned(),
        dismiss: gettext(app.locale, "Dismiss").into_owned(),
    };
    let (serial, changed) = STATE.with_borrow_mut(|s| {
        let changed = s.shown.as_ref() != Some(&data);
        if changed {
            s.serial = s.serial.wrapping_add(1);
        }
        (s.serial, changed)
    });
    let bytes = if changed {
        let Ok(buf) = serde_json::to_vec(&data) else {
            close();
            return;
        };
        buf
    } else {
        Vec::new()
    };
    // SAFETY: the view and snapshot are borrowed on the main thread until
    // this call returns. The callback retains no application pointers.
    if unsafe {
        fs_notices_update(
            view,
            bytes.as_ptr(),
            bytes.len(),
            ppp.into(),
            serial,
            notify,
        )
    } {
        if changed {
            STATE.with_borrow_mut(|s| s.shown = Some(data));
        }
    } else {
        close();
    }
}

pub fn close() {
    let active = STATE.with_borrow_mut(|s| {
        s.pending = None;
        s.clicked = None;
        s.shown.take().is_some()
    });
    // SAFETY: only invoked from the AppKit main thread, never a worker.
    if active {
        unsafe { fs_notices_close() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn error_buttons_follow_the_actual_message() {
        let toast = Toast {
            message: "Error".into(),
            kind: ToastKind::Error,
            created: Instant::now(),
        };
        let item = Message::from(&toast);
        let mut list = vec![
            Toast {
                kind: ToastKind::Info,
                ..toast.clone()
            },
            toast,
        ];
        assert!(matches!(
            item.action(&list, false),
            Some(Action::DismissToast(1))
        ));
        list.remove(0);
        assert!(matches!(
            item.action(&list, false),
            Some(Action::DismissToast(0))
        ));
        assert!(matches!(item.action(&list,true),Some(Action::CopyText(t)) if t=="Error"));
        list[0].created += std::time::Duration::from_secs(1);
        assert!(item.action(&list, false).is_none());
    }
    #[test]
    fn retry_is_only_for_a_broken_connection() {
        assert!(can_retry(&LinkStatus::Failed("offline".into())));
        assert!(can_retry(&LinkStatus::Disconnected {
            reason: "offline".into()
        }));
        for link in [
            LinkStatus::Connected,
            LinkStatus::Starting,
            LinkStatus::Connecting,
            LinkStatus::LoggedOut,
        ] {
            assert!(!can_retry(&link));
        }
    }
}
