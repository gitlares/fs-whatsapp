//! The layout only needs the standard buttons' trailing edge. AppKit owns
//! the buttons, press tracking and double-click policy for each window.

use super::WindowHost;

unsafe extern "C" {
    fn fs_window_chrome(view: *mut std::ffi::c_void, height: f64, inset: *mut f64) -> isize;
    fn fs_window_chrome_press(window: isize, held: bool);
}

/// A window's measurements in AppKit points, with no borrowed view.
#[derive(Clone, Copy)]
pub(crate) struct Chrome {
    window: isize,
    pub(crate) inset: f32,
}

impl Default for Chrome {
    fn default() -> Self {
        // Headless layouts use the standard pre-Tahoe button spacing.
        Self {
            window: 0,
            inset: 84.0,
        }
    }
}

impl Chrome {
    pub(crate) fn align(host: WindowHost<'_>, height: f32) -> Self {
        let Some(view) = host.view() else {
            return Self::default();
        };
        let mut inset = f64::from(Self::default().inset);
        // SAFETY: WindowHost lends the main thread's view and Swift writes
        // the measured width synchronously. Neither pointer escapes.
        let window = unsafe { fs_window_chrome(view, f64::from(height), &mut inset) };
        Self {
            window,
            inset: inset as f32,
        }
    }

    pub(crate) fn press(self, held: bool) {
        if self.window > 0 {
            // SAFETY: Swift revalidates the number and corresponding press
            // on the main thread before entering the window's drag loop.
            unsafe { fs_window_chrome_press(self.window, held) };
        }
    }
}
