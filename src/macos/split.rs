//! AppKit owns the divider and the two panes. Rust keeps the user's preferred
//! width across window recreation and supplies the same limits to headless UI.
use std::ffi::c_void;

use super::WindowHost;
use crate::{app::App, ui::rail};

const MIN_LIST: f32 = 260.0;

fn max_list(window: f32) -> f32 {
    (window - rail::WIDTH - 300.0).clamp(MIN_LIST, 520.0)
}

pub(crate) fn list_width(window: f32, preferred: f32) -> f32 {
    preferred.clamp(MIN_LIST, max_list(window))
}

#[derive(Clone, Copy, Debug, Hash)]
#[repr(i32)]
pub(crate) enum InspectorKind {
    Search = 1,
    Info = 2,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Inspector {
    pub kind: i32,
    pub width: f32,
    pub min: f32,
    pub max: f32,
}

pub struct Workspace<'a> {
    pub sidebar: WindowHost<'a>,
    pub detail: WindowHost<'a>,
    pub inspector: WindowHost<'a>,
}

unsafe extern "C" {
    fn fs_workspace(
        root: *mut c_void,
        width: f64,
        rail: f64,
        min: f64,
        max: f64,
        zoom: f64,
        visible: bool,
        enabled: bool,
        wake: extern "C" fn(),
        sidebar: *mut *mut c_void,
        detail: *mut *mut c_void,
        inspector: *mut *mut c_void,
        kind: *mut i32,
        change: *mut f64,
    ) -> f64;
    fn fs_workspace_finish(
        root: *mut c_void,
        kind: i32,
        width: f64,
        min: f64,
        max: f64,
        visible: bool,
    );
}

extern "C" fn wake() {
    super::wake_process();
}

pub fn begin<'a>(
    app: &mut App,
    host: WindowHost<'a>,
    width: f32,
    zoom: f32,
    popup_open: bool,
) -> Workspace<'a> {
    app.window_attached = host.view().is_some();
    app.inspector = Inspector::default();
    let Some(root) = host.view() else {
        return Workspace {
            sidebar: host,
            detail: host,
            inspector: host,
        };
    };
    let visible = app.is_linked()
        && !app.app_lock.is_locked()
        && !app.media_overlay_up()
        && !app.call_screen_up();
    let enabled = visible && app.dialog.is_none() && !popup_open;
    let mut kind = 0;
    let mut change = 0.0;
    let mut inspector = std::ptr::null_mut();
    let mut sidebar = std::ptr::null_mut();
    let mut detail = std::ptr::null_mut();
    // SAFETY: the host retains its split view and both children until the
    // window is dropped. The only callback is a static repaint request.
    let changed = unsafe {
        fs_workspace(
            root,
            app.settings.sidebar_width.into(),
            rail::WIDTH.into(),
            MIN_LIST.into(),
            max_list(width).into(),
            zoom.into(),
            visible,
            enabled,
            wake,
            &mut sidebar,
            &mut detail,
            &mut inspector,
            &mut kind,
            &mut change,
        )
    };
    if changed >= 0.0 && app.settings.sidebar_width != changed as f32 {
        app.settings.sidebar_width = changed as f32;
        app.mark_settings_dirty();
    }
    if kind != 0 {
        match kind {
            x if x == InspectorKind::Search as i32 => {
                app.settings.search_pane_width = change as f32
            }
            x if x == InspectorKind::Info as i32 => app.settings.info_pane_width = change as f32,
            _ => unreachable!("unknown workspace divider"),
        }
        app.mark_settings_dirty();
    }
    // SAFETY: both views are retained by the same borrowed root (see above).
    unsafe {
        Workspace {
            sidebar: host.child(sidebar),
            detail: host.child(detail),
            inspector: host.child(inspector),
        }
    }
}

/// Apply the final layout after actions that may have opened a viewer.
pub fn finish(app: &App, host: WindowHost<'_>) {
    let Some(root) = host.view() else { return };
    let spec = app.inspector;
    let visible = app.is_linked()
        && !app.app_lock.is_locked()
        && !app.media_overlay_up()
        && !app.call_screen_up();
    // SAFETY: root is borrowed on the main thread for this synchronous call.
    unsafe {
        fs_workspace_finish(
            root,
            spec.kind,
            spec.width.into(),
            spec.min.into(),
            spec.max.into(),
            visible,
        );
    }
}

impl<'a> Workspace<'a> {
    pub fn inspector_host(&self, app: &App, root: WindowHost<'a>) -> WindowHost<'a> {
        if app.inspector.kind == 0 {
            root
        } else {
            self.inspector
        }
    }
}
