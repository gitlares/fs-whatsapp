//! Playback controls for the voice message playing in a different chat.
//! AppKit owns the controls. Only the chat layout reserves space for them.
use crate::{app::App, audio::State, i18n::gettext, macos::WindowHost, model::Action};
use std::ffi::{CString, c_char, c_void};

use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) const HEIGHT: f32 = 44.;
unsafe extern "C" {
    fn fs_voice_bar(
        view: *mut c_void,
        layout: *const f64,
        labels: *const *const c_char,
        colors: *const u8,
        playing: bool,
        target: u64,
        wake: extern "C" fn(),
    ) -> i32;
}

pub(super) fn sync(app: &mut App, ppp: f32, host: WindowHost<'_>, popup: bool) {
    let Some(view) = host.view() else { return };
    let bar = app.voice_bar.take().zip(app.voice_elsewhere()).filter(|_| {
        !popup
            && !app.media_overlay_up()
            && !app.call_screen_up()
            && app.dialog.is_none()
            && !app.app_lock.is_locked()
    });
    let Some(([x, y, w, h], (chat, message))) = bar else {
        // SAFETY: an absent layout only removes the view.
        unsafe {
            fs_voice_bar(
                view,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                false,
                0,
                crate::macos::wake_process,
            );
        }
        return;
    };
    // A click may be waiting while playback advances or the user switches accounts.
    let mut target = DefaultHasher::new();
    (&app.account().id, &chat, &message).hash(&mut target);
    let status = app.player.status(&message);
    let playing = status.state == State::Playing;
    let title = app.voice_chat_title(&chat);
    let description =
        gettext(app.locale, "Voice message playing in {chat}").replace("{chat}", &title);
    let labels = [
        title,
        crate::util::duration(status.position.as_secs() as u32),
        gettext(app.locale, if playing { "Pause" } else { "Play" }).into_owned(),
        gettext(app.locale, "Stop").into_owned(),
        description,
    ]
    .map(|s| CString::new(s.replace('\0', "�")).unwrap_or_default());
    let ptrs = labels.each_ref().map(|s| s.as_ptr());
    let p = app.palette;
    let colors = [p.panel, p.surface_hover, p.text, p.secondary, p.accent]
        .map(|c| c.to_srgba_unmultiplied());
    let fraction = if status.total.is_zero() {
        0.
    } else {
        (status.position.as_secs_f32() / status.total.as_secs_f32()).clamp(0., 1.)
    };
    let layout = [x, y, w, h, ppp, fraction].map(f64::from);
    // SAFETY: the native view copies the stack data during this call.
    let event = unsafe {
        fs_voice_bar(
            view,
            layout.as_ptr(),
            ptrs.as_ptr(),
            colors.as_flattened().as_ptr(),
            playing,
            target.finish(),
            crate::macos::wake_process,
        )
    };
    let action = match event {
        1 => Action::ToggleVoice,
        2 => Action::StopVoice,
        3 => Action::OpenMessage { chat, message },
        _ => return,
    };
    app.actions.push(action);
    crate::macos::wake_process();
}
