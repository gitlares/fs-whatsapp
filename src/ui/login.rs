//! Native linking card. Rust keeps the account binding and QR payload.
use crate::{
    app::App,
    backend::LinkStatus,
    i18n::{Locale, gettext},
    macos::WindowHost,
    model::{AccountId, Action, Dialog},
    qr::Qr,
};
use std::{cell::RefCell, ffi::c_void};

unsafe extern "C" {
    fn fs_login(
        view: *mut c_void,
        data: *const u8,
        len: usize,
        pixels: *const u8,
        count: usize,
        mark: *const u8,
        mark_len: usize,
        notify: extern "C" fn(i32),
    );
    fn fs_login_close();
}

#[derive(PartialEq)]
struct State {
    owner: AccountId,
    link: LinkStatus,
    locale: Locale,
    multiple: bool,
    adding: bool,
    disabled: bool,
    inset: f32,
    scale: f32,
    colors: [u32; 7],
}

#[derive(Default)]
struct Card {
    current: Option<State>,
    clicked: Option<i32>,
    inset: f32,
}

thread_local! {
    static CARD:RefCell<Card>=RefCell::new(Card::default());
}

extern "C" fn notify(tag: i32) {
    CARD.with_borrow_mut(|card| card.clicked = Some(tag));
    crate::macos::wake_process();
}

impl State {
    fn matches(&self, app: &App) -> bool {
        self.owner == app.core.id
            && self.link == app.link
            && self.multiple == app.has_several_accounts()
            && self.adding == app.adding_account
            && !self.disabled
            && app.dialog.is_none()
            && !app.app_lock.is_locked()
    }

    fn snapshot(&self) -> (Vec<u8>, Vec<u8>) {
        let locale = self.locale;
        let mut title = String::new();
        let mut detail = String::new();
        let mut code = String::new();
        let mut steps = Vec::new();
        let mut busy = String::new();
        let mut pixels = Vec::new();
        let mut error = false;
        let mut buttons = Vec::new();
        match &self.link {
            LinkStatus::Starting | LinkStatus::Connecting => {
                busy = gettext(locale, "Connecting to WhatsApp…").into_owned()
            }
            LinkStatus::Connected | LinkStatus::Disconnected { .. } => {
                busy = gettext(locale, "Linked. Waiting for your chats…").into_owned()
            }
            LinkStatus::LoggedOut => {
                detail = gettext(
                    locale,
                    "This computer was unlinked from your phone. Requesting a new code.",
                )
                .into_owned();
                busy = gettext(locale, "Requesting a new code…").into_owned();
            }
            LinkStatus::Failed(message) => {
                error = true;
                detail = message.clone();
                buttons.push((1, gettext(locale, "Try again")));
                if archive_key_lost(message) {
                    buttons.push((2, gettext(locale, "Start over…")));
                }
            }
            LinkStatus::Unlinked {
                qr,
                pair_code,
                pairing_phone,
            } => {
                if let Some(pair) = pair_code {
                    title = gettext(locale, "Enter this code on your phone").into_owned();
                    code = if pair.len() == 8 && pair.is_ascii() && !pair.contains('-') {
                        format!("{}-{}", &pair[..4], &pair[4..])
                    } else {
                        pair.clone()
                    };
                    if let Some(phone) = pairing_phone {
                        detail = gettext(locale, "for +{phone}").replace("{phone}", phone);
                    }
                    buttons.push((3, gettext(locale, "Copy code")));
                } else if let Some(phone) = pairing_phone {
                    busy = gettext(locale, "Requesting a code for +{phone}…")
                        .replace("{phone}", phone);
                } else if let Some(text) = qr {
                    title = gettext(locale, "Link this computer").into_owned();
                    if let Some(qr) = Qr::encode(text) {
                        pixels = qr.grayscale();
                    } else {
                        error = true;
                    }
                    buttons.push((4, gettext(locale, "Link with phone number instead")));
                } else {
                    busy = gettext(locale, "Waiting for a code from WhatsApp…").into_owned();
                }
                if !title.is_empty() {
                    steps.push(gettext(locale, "Open WhatsApp on your phone"));
                    steps.push(gettext(locale, "Tap Menu or Settings, then Linked devices"));
                    steps.push(if pair_code.is_some() {
                        gettext(
                            locale,
                            "Tap Link a device, then Link with phone number instead",
                        )
                    } else {
                        gettext(locale, "Tap Link a device and point the phone at this code")
                    });
                }
            }
        }
        if self.multiple {
            if self.adding {
                buttons.push((5, gettext(locale, "Cancel")));
            } else {
                buttons.push((6, gettext(locale, "Use another account")));
                buttons.push((7, gettext(locale, "Remove this account")));
            }
        }
        let json = serde_json::json!({
            "title":title, "detail":detail, "code":code, "steps":steps, "busy":busy, "error":error,
            "buttons":buttons.into_iter().map(|(tag,label)|serde_json::json!({"tag":tag,"label":label})).collect::<Vec<_>>(),
            "switcher":self.multiple.then(||gettext(locale,"Switch account")),
            "disabled":self.disabled, "inset":self.inset, "scale":self.scale,"colors":self.colors,
            "disclaimer":gettext(locale,"Unofficial client. Using it may be against WhatsApp's terms of service."),
        });
        (json.to_string().into_bytes(), pixels)
    }
}

pub fn show(app: &mut App, inset: f32) {
    let tag = CARD.with_borrow_mut(|card| {
        card.inset = inset;
        card.clicked
            .take()
            .filter(|_| card.current.as_ref().is_some_and(|s| s.matches(app)))
    });
    match (tag, &app.link) {
        (Some(1), LinkStatus::Failed(_)) => app.actions.push(Action::Reconnect),
        (Some(2), LinkStatus::Failed(msg)) if archive_key_lost(msg) => app
            .actions
            .push(Action::ShowDialog(Dialog::ConfirmStartOver)),
        (
            Some(3),
            LinkStatus::Unlinked {
                pair_code: Some(code),
                ..
            },
        ) => {
            let code = code.clone();
            app.actions.push(Action::CopyText(code));
        }
        (
            Some(4),
            LinkStatus::Unlinked {
                qr: Some(_),
                pair_code: None,
                pairing_phone: None,
            },
        ) => app.actions.push(Action::ShowDialog(Dialog::PairWithPhone)),
        (Some(5), _) if app.adding_account => app.actions.push(Action::CancelAddAccount),
        (Some(7), _) if !app.adding_account && app.has_several_accounts() => {
            let owner = app.core.id.clone();
            app.actions
                .push(Action::ShowDialog(Dialog::ConfirmRemoveAccount(owner)));
        }
        _ => {}
    }
    if app.has_several_accounts() && app.window_attached {
        super::accounts::update(app, [14. + inset, 12., 34., 34.], tag == Some(6));
    }
}

pub fn sync(app: &App, host: WindowHost<'_>, scale: f32) {
    let Some(view) = host.view() else { return };
    if app.is_linked() || app.app_lock.is_locked() {
        close();
        return;
    }
    let p = &app.palette;
    let colors = [
        p.sidebar(),
        p.panel,
        p.text,
        p.secondary,
        p.accent,
        p.danger,
        p.outline,
    ]
    .map(|c| u32::from_be_bytes(c.to_srgba_unmultiplied()));
    let next = State {
        owner: app.core.id.clone(),
        link: app.link.clone(),
        locale: app.locale,
        multiple: app.has_several_accounts(),
        adding: app.adding_account,
        disabled: app.dialog.is_some(),
        inset: CARD.with_borrow(|card| card.inset),
        scale,
        colors,
    };
    let Some((data, pixels)) = CARD.with_borrow_mut(|card| {
        if card.current.as_ref() == Some(&next) {
            return None;
        }
        let snapshot = next.snapshot();
        card.current = Some(next);
        card.clicked = None;
        Some(snapshot)
    }) else {
        return;
    };
    const MARK: &[u8] = include_bytes!("../../packaging/macos/FS-Wink-Plano.svg");
    // SAFETY: Swift copies all bytes before returning. WindowHost has a
    // main-thread NSView. The only retained callback is static.
    unsafe {
        fs_login(
            view,
            data.as_ptr(),
            data.len(),
            pixels.as_ptr(),
            pixels.len(),
            MARK.as_ptr(),
            MARK.len(),
            notify,
        )
    }
}

pub fn close() {
    if CARD.with_borrow(|c| c.current.is_some()) {
        CARD.take();
        if objc2::MainThreadMarker::new().is_some() {
            // SAFETY: NSView removal on the main thread.
            unsafe { fs_login_close() }
        }
    }
}

/// Whether the archive's key is gone for good, rather than the keyring being
/// locked or unavailable, which "Try again" can fix.
fn archive_key_lost(message: &str) -> bool {
    message.contains("OS keyring key is missing")
        || message.contains("archive key in the OS keyring is invalid")
        || message.contains("could not be unlocked with its OS keyring key")
}

/// The demo compositor receives straight RGBA, borrowed for this one draw.
#[cfg(feature = "demo")]
pub fn overlay(buffer: &mut image::RgbaImage) {
    unsafe extern "C" {
        fn fs_login_overlay(bytes: *mut u8, width: u32, height: u32);
    }
    let (width, height) = buffer.dimensions();
    // SAFETY: the image contains width * height * 4 contiguous bytes. Swift
    // draws synchronously, and never keeps the pointer after returning.
    unsafe { fs_login_overlay(buffer.as_mut_ptr(), width, height) }
}

#[cfg(test)]
mod start_over_tests {
    use super::*;

    fn state(link: LinkStatus) -> State {
        State {
            owner: AccountId::parse("1").unwrap(),
            link,
            locale: Locale::English,
            multiple: false,
            adding: false,
            disabled: false,
            inset: 84.,
            scale: 2.,
            colors: [0; 7],
        }
    }

    #[test]
    fn only_the_bitmap_crosses_for_a_qr() {
        let sentinel = "sample-fixture-not-a-live-account";
        let (data, pixels) = state(LinkStatus::Unlinked {
            qr: Some(sentinel.into()),
            pair_code: None,
            pairing_phone: None,
        })
        .snapshot();
        assert!(!pixels.is_empty());
        assert!(!String::from_utf8(data.clone()).unwrap().contains(sentinel));
        let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(value["buttons"][0]["tag"], 4);
        assert_eq!(value["steps"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn pair_code_displays_separator_and_copies_original_only_if_still_current() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.link = LinkStatus::Unlinked {
            qr: None,
            pair_code: Some("ABCD1234".into()),
            pairing_phone: None,
        };
        let mut page = state(app.link.clone());
        page.owner = app.core.id.clone();
        page.adding = app.adding_account;
        let (data, pixels) = page.snapshot();
        assert!(pixels.is_empty());
        let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(value["code"], "ABCD-1234");
        CARD.with_borrow_mut(|c| c.current = Some(page));
        notify(3);
        show(&mut app, 84.);
        assert_eq!(app.actions.pop(), Some(Action::CopyText("ABCD1234".into())));
        app.link = LinkStatus::Starting;
        notify(3);
        show(&mut app, 84.);
        assert!(app.actions.is_empty());
        CARD.take();
    }

    #[test]
    fn only_a_lost_key_offers_to_start_over() {
        for lost in [
            "The archive is encrypted but its OS keyring key is missing. Restore the original keyring; the archive has not been changed",
            "The archive key in the OS keyring is invalid",
            "The archive could not be unlocked with its OS keyring key: file is not a database",
        ] {
            assert!(super::archive_key_lost(lost), "{lost}");
        }
        for recoverable in [
            "Unlock your OS keyring and restart FS Whats",
            "The OS keyring could not open FS Whats's archive key",
        ] {
            assert!(!super::archive_key_lost(recoverable), "{recoverable}");
        }
    }
}
