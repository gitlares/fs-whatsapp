//! The password never passes through a general text editor, UI snapshot,
//! clipboard or a serialized view model. AppKit submits it to the lock only.
use crate::{app::App, app_lock::Forgetting, i18n::gettext, macos::WindowHost, model::Action};
use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn fs_secure_card(
        view: *mut c_void,
        mode: i32,
        enabled: bool,
        ppp: f64,
        labels: *const *const c_char,
        colors: *const u8,
        wake: extern "C" fn(),
        target: *mut c_void,
        submit: extern "C" fn(*mut c_void, *const u8, usize),
    ) -> i32;
}

pub(crate) fn labels(app: &App) -> [String; 9] {
    let l = app.locale;
    let mut result=["FS Whats is locked","Enter your password to unlock.","Password","Unlock",
        "Forgot password? Unlink this computer","Unlink this computer?",
        "Without the password, the only way back in is to unlink. This removes the device from WhatsApp, deletes the chats stored here, and turns the app lock off. You can link again with a new code.",
        "Cancel","Unlink"].map(|s|gettext(l,s).into_owned());
    if app.app_lock.forgetting == Forgetting::Unlinking {
        result[1] = gettext(l, "Unlinking this computer…").into_owned();
    } else if let Some(wait) = app.app_lock.wait_left() {
        result[1] = gettext(l, "Too many wrong passwords. Try again in {seconds} s.")
            .replace("{seconds}", &wait.as_secs_f32().ceil().max(1.).to_string());
    } else if app.app_lock.wrong {
        result[1] = gettext(l, "Wrong password. Try again.").into_owned();
    }
    result
}

extern "C" fn submit(target: *mut c_void, bytes: *const u8, len: usize) {
    if bytes.is_null() || len == 0 {
        return;
    }
    // SAFETY: Swift calls once, synchronously, before returning from
    // fs_secure_card. Neither the pointer nor the UTF-8 slice escapes.
    let app = unsafe { &mut *target.cast::<App>() };
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    if app.app_lock.is_locked()
        && app.app_lock.forgetting == Forgetting::No
        && !app.app_lock.checking()
        && app.app_lock.wait_left().is_none()
        && let Ok(password) = std::str::from_utf8(bytes)
    {
        app.app_lock.entry = password.to_owned();
        app.actions.push(Action::UnlockApp);
        crate::macos::wake_process();
    }
}

pub fn sync(app: &mut App, host: WindowHost<'_>, ppp: f32) {
    let Some(view) = host.view() else { return };
    let mode = if !app.app_lock.is_locked() {
        0
    } else {
        match app.app_lock.forgetting {
            Forgetting::Confirming => 2,
            Forgetting::Unlinking => 3,
            Forgetting::No if app.app_lock.checking() => 4,
            Forgetting::No => 1,
        }
    };
    let labels = (mode != 0).then(|| labels(app).map(|s| CString::new(s).unwrap_or_default()));
    let ptrs = labels
        .as_ref()
        .map(|l| l.each_ref().map(|s| s.as_ptr()))
        .unwrap_or([std::ptr::null(); 9]);
    let p = app.palette;
    let colors = [
        p.window,
        p.panel,
        p.text,
        if app.app_lock.wrong || app.app_lock.wait_left().is_some() {
            p.danger
        } else {
            p.secondary
        },
        p.accent,
        p.danger,
        p.outline,
    ]
    .map(|c| c.to_srgba_unmultiplied());
    // SAFETY: all borrowed arguments remain live until return. Only the
    // no-argument static wake function is retained by the native view.
    let event = unsafe {
        fs_secure_card(
            view,
            mode,
            app.app_lock.wait_left().is_none(),
            ppp.into(),
            ptrs.as_ptr(),
            colors.as_flattened().as_ptr(),
            crate::macos::wake_process,
            std::ptr::from_mut(app).cast(),
            submit,
        )
    };
    let action = match (mode, event) {
        (1, 2) => Action::ForgotAppPassword(true),
        (2, 3) => Action::ForgotAppPassword(false),
        (2, 4) => Action::UnlinkLockedApp,
        _ => return,
    };
    app.actions.push(action);
    crate::macos::wake_process();
}
