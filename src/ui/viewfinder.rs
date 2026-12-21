//! Camera overlay. AppKit owns the shutter, focus and mirrored preview.
//! The pixel allocation is handed directly to a CGDataProvider.
use crate::{
    app::App,
    i18n::gettext,
    macos::WindowHost,
    model::{Action, RgbaImage},
};
use std::ffi::{CString, c_void};

unsafe extern "C" {
    fn fs_viewfinder(
        view: *mut c_void,
        visible: bool,
        failed: bool,
        scale: f64,
        owner: *mut c_void,
        pixels: *const u32,
        width: usize,
        height: usize,
        release: extern "C" fn(*mut c_void),
        labels: *const *const std::ffi::c_char,
        colors: *const u8,
        wake: extern "C" fn(),
    ) -> i32;
}

extern "C" fn release(owner: *mut c_void) {
    // SAFETY: AppKit releases this exact box once when the last consumer
    // lets go, or immediately if the provider could not be constructed.
    unsafe { drop(Box::from_raw(owner.cast::<RgbaImage>())) }
}

pub(super) fn sync(app: &mut App, scale: f32, host: WindowHost<'_>) {
    let Some(view) = host.view() else { return };
    let camera = app.camera.as_ref().filter(|_| !app.app_lock.is_locked());
    let failed = camera.is_some_and(|c| c.error().is_some());
    let mut width = 0;
    let mut height = 0;
    let mut owner = std::ptr::null_mut();
    let mut pixels = std::ptr::null();
    if let Some(frame) = camera.and_then(|c| c.take_preview())
        && !failed
        && !frame.words.is_empty()
        && frame.size[0].checked_mul(frame.size[1]) == Some(frame.words.len())
    {
        [width, height] = frame.size;
        pixels = frame.words.as_ptr();
        owner = Box::into_raw(Box::new(frame)).cast();
    }
    let labels = camera.map(|_| {
        [
            "Close (Esc)",
            "Take photo (Enter)",
            if failed {
                "The camera could not open"
            } else {
                "Opening the camera…"
            },
        ]
        .map(|s| CString::new(gettext(app.locale, s).as_bytes()).unwrap_or_default())
    });
    let ptrs = labels
        .as_ref()
        .map(|l| l.each_ref().map(|s| s.as_ptr()))
        .unwrap_or([std::ptr::null(); 3]);
    let p = app.palette;
    let colors = [p.window, p.accent, p.on_accent, p.secondary].map(|c| c.to_srgba_unmultiplied());
    // SAFETY: the main-thread host is alive for the call. Only the owned
    // image outlives it. The view copies strings and colors synchronously.
    let event = unsafe {
        fs_viewfinder(
            view,
            camera.is_some(),
            failed,
            scale.into(),
            owner,
            pixels,
            width,
            height,
            release,
            ptrs.as_ptr(),
            colors.as_flattened().as_ptr(),
            crate::macos::wake_process,
        )
    };
    if camera.is_some() {
        match event {
            1 => app.actions.push(Action::CloseCamera),
            2 if !failed => app.actions.push(Action::TakePhoto),
            _ => return,
        }
        crate::macos::wake_process();
    }
}
