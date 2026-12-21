//! The list header owns layout and Tab order. AppKit owns the button and
//! invokes the same New Chat action as the application menu.
use crate::{app::App, macos::WindowHost, theme::Icon};
use std::ffi::c_void;

unsafe extern "C" {
    fn fs_new_chat(
        view: *mut c_void,
        layout: *const f64,
        focused: bool,
        normal: *const u8,
        hover: *const u8,
        svg: *const u8,
        svg_len: usize,
        label: *const u8,
        label_len: usize,
        activate: extern "C" fn(),
    ) -> bool;
}

extern "C" fn activate() {
    super::EVENTS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push("new".into());
    super::wake_process();
}

pub(crate) struct Placement {
    pub rect: [f32; 4],
    pub size: f32,
    pub focused: bool,
    pub tooltip: String,
}

/// Remove the hit target in the same pass that opens a modal or viewer.
pub fn sync(app: &mut App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let placement = app.new_chat_button.take();
    let Some(view) = host.view() else { return };
    let ready = app.dialog.is_none()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !app.app_lock.is_locked()
        && !popup;
    let ok = if let Some(p) = placement.filter(|_| ready) {
        let layout = [p.rect[0], p.rect[1], p.rect[2], p.size, ppp].map(f64::from);
        let svg = Icon::SquarePen.bytes();
        // SAFETY: the view belongs to this main-thread frame. AppKit copies
        // the label and image during the call. The callback is static.
        unsafe {
            fs_new_chat(
                view,
                layout.as_ptr(),
                p.focused,
                app.palette.secondary.to_srgba_unmultiplied().as_ptr(),
                app.palette.text.to_srgba_unmultiplied().as_ptr(),
                svg.as_ptr(),
                svg.len(),
                p.tooltip.as_ptr(),
                p.tooltip.len(),
                activate,
            )
        }
    } else {
        // SAFETY: null layout only removes the view, ignoring other pointers.
        unsafe {
            fs_new_chat(
                view,
                std::ptr::null(),
                false,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                activate,
            );
        }
        true
    };
    if !ok {
        app.new_chat_failed = true;
        super::wake_process();
    }
}
