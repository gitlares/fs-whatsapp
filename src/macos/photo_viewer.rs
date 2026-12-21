//! AppKit still-photo viewer. Only a window of album thumbnails crosses the
//! bridge. Rust resolves every queued click against the current preview.
use super::chat_list::FfiStr;
use crate::app::App;
use crate::image_preview::PreviewState;
use crate::model::{Action, Content, Dialog, MediaItem};
use egui::Context;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    ffi::c_void,
    hash::{Hash, Hasher},
};

const PAGE: usize = 48;

#[repr(C)]
struct Tile {
    key: u64,
    path: FfiStr,
    bytes: *const u8,
    len: usize,
    video: u8,
}

#[repr(C)]
struct Frame {
    token: u64,
    path: FfiStr,
    title: FfiStr,
    labels: *const FfiStr,
    background: [u8; 4],
    ink: [u8; 4],
    secondary: [u8; 4],
    accent: [u8; 4],
    lights: f64,
    scale: f64,
    zoom: f32,
    fit: u8,
    markup: u8,
    selected: usize,
    count: usize,
    first: usize,
    length: usize,
    tiles: *const Tile,
}

unsafe extern "C" {
    fn fs_photo_viewer(
        host: *mut c_void,
        frame: *const Frame,
        notify: extern "C" fn(u64, i32, u64, f64),
    );
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    host: usize,
    requested: bool,
    shown: u64,
    failed: u64,
    first: usize,
    events: Vec<(u64, i32, u64, f64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn hash(value: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish() | 1
}

fn key(item: &MediaItem) -> u64 {
    hash((&item.id, item.card))
}

fn identity(app: &App) -> Option<u64> {
    let p = app.image_preview.as_ref()?;
    if app.accounts.get(app.active).is_none()
        || app.app_lock.is_locked()
        || app.call_screen_up()
        || app.picture_edit.is_some()
        || app.sticker_view.is_some()
        || app.dialog.is_some()
        || p.shows_video(&app.viewer_media)
        || p.path()?.to_str().is_none()
        || app
            .conversations
            .get(p.chat())
            .and_then(|c| c.message(p.message()))
            .is_some_and(|m| {
                matches!(
                    &m.content,
                    Content::Image {
                        motion: Some(_),
                        ..
                    }
                )
            })
    {
        return None;
    }
    Some(hash((
        &app.core.id,
        p.chat(),
        p.message(),
        p.card(),
        p.path(),
    )))
}

extern "C" fn notify(token: u64, kind: i32, value: u64, factor: f64) {
    STATE.with_borrow_mut(|s| {
        s.events.push((token, kind, value, factor));
        if let Some(ctx) = &s.ctx {
            ctx.request_repaint();
        }
    });
}

fn can_edit(app: &App, p: &PreviewState) -> bool {
    !p.stands_alone() && app.open_chat.as_deref() == Some(p.chat()) && !app.pending_view_once
}

fn dispatch(app: &mut App, kind: i32, value: u64, factor: f64) {
    let Some(p) = app.image_preview.as_ref() else {
        return;
    };
    let Some(path) = p.path() else { return };
    let mut close = false;
    let action = match kind {
        0 => Action::CloseImagePreview,
        1 => Action::OpenFile(path.to_owned()),
        2 => Action::CopyImage(path.to_owned()),
        3 => Action::ZoomImageIn,
        4 if p.is_fit() => Action::ImageActualSize,
        4 | 18 => Action::FitImage,
        5 => Action::ZoomImageOut,
        6 if can_edit(app, p) => Action::MarkupPicture(None),
        7..=11 => {
            let Some(i) = p.position(&app.viewer_media) else {
                return;
            };
            let item = &app.viewer_media[i];
            let message = p.message().to_owned();
            let chat = p.chat().to_owned();
            close = true;
            match kind {
                7 => Action::Reply(message),
                8 => Action::OpenReactionPicker {
                    chat,
                    message,
                    beside_menu: false,
                    from_list: false,
                },
                9 => Action::ShowDialog(Dialog::Forward {
                    chat,
                    messages: vec![message],
                }),
                10 => match &item.path {
                    Some(path) => Action::SaveAttachmentAs {
                        path: path.clone(),
                        name: path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("attachment")
                            .into(),
                    },
                    None => Action::Download {
                        chat,
                        message,
                        card: item.card,
                        manual: true,
                    },
                },
                _ => Action::ScrollTo(message),
            }
        }
        12 => Action::ViewerStep(-1),
        13 => Action::ViewerStep(1),
        14 => {
            let Some(item) = app.viewer_media.iter().find(|m| key(m) == value) else {
                return;
            };
            Action::ViewImage {
                message: item.id.clone(),
                card: item.card,
            }
        }
        15 if factor.is_finite() && factor > 0.0 => Action::ZoomImageBy(factor as f32),
        16 => {
            if let Some(p) = app.image_preview.as_mut() {
                p.set_fit_scale(factor as f32);
            }
            return;
        }
        _ => return,
    };
    if close {
        app.actions.push(Action::CloseImagePreview);
    }
    app.actions.push(action);
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    objc2::MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(handle) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.ns_view.as_ptr())
}

pub fn begin(app: &mut App, ctx: &Context, frame: &eframe::Frame) {
    let Some(view) = host(frame) else { return };
    let events = STATE.with_borrow_mut(|s| {
        if s.ctx.is_none() {
            s.ctx = Some(ctx.clone());
        }
        s.host = view as usize;
        s.requested = false;
        std::mem::take(&mut s.events)
    });
    handle_events(app, events);
}

fn handle_events(app: &mut App, events: Vec<(u64, i32, u64, f64)>) {
    if events.is_empty() {
        return;
    }
    let Some(current) = identity(app) else { return };
    for (token, kind, value, factor) in events {
        if current != token || !STATE.with_borrow(|s| s.shown == token) {
            continue;
        }
        match kind {
            17 => STATE.with_borrow_mut(|s| s.first = value as usize),
            19 => STATE.with_borrow_mut(|s| s.failed = token),
            _ => dispatch(app, kind, value, factor),
        }
        // Ignore any remaining clicks from the previous photo.
        if matches!(kind, 0 | 7..=14 | 19) {
            break;
        }
    }
}

pub(crate) fn reserve(app: &App, ctx: &Context) -> bool {
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_VIEWER").is_some_and(|v| v == "1") {
        return false;
    }
    let Some(token) = identity(app) else {
        return false;
    };
    STATE.with_borrow_mut(|s| {
        s.requested = s.host != 0 && s.failed != token && s.ctx.as_ref() == Some(ctx);
        s.requested
    })
}

fn hide(view: *mut c_void) {
    // SAFETY: called synchronously on the main thread before host teardown.
    unsafe { fs_photo_viewer(view, std::ptr::null(), notify) };
}

pub fn close() {
    let s = STATE.with_borrow_mut(std::mem::take);
    if s.shown != 0 && objc2::MainThreadMarker::new().is_some() {
        hide(s.host as *mut c_void);
    }
}

pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    let Some(view) = host(frame) else { return };
    let requested = STATE.with_borrow(|s| s.requested);
    let Some(token) = identity(app).filter(|_| requested) else {
        let visible = STATE.with_borrow_mut(|s| {
            if app.image_preview.is_none() {
                s.failed = 0;
            }
            std::mem::take(&mut s.shown) != 0
        });
        if visible {
            hide(view);
            ctx.request_repaint();
        }
        return;
    };
    let p = app.image_preview.as_ref().unwrap();
    let album = &app.viewer_media;
    let position = p.position(album);
    let current = position.map(|i| &album[i]);
    let first = STATE.with_borrow_mut(|s| {
        if s.shown != token {
            s.first = position.unwrap_or(0).saturating_sub(PAGE / 2);
        }
        s.shown = token;
        s.first = s.first.min(album.len().saturating_sub(PAGE));
        s.first
    });
    let tiles: Vec<_> = album[first..]
        .iter()
        .take(PAGE)
        .map(|m| {
            let data = m
                .thumbnail
                .as_deref()
                .filter(|bytes| bytes.len() <= 65536)
                .unwrap_or_default();
            Tile {
                key: key(m),
                video: u8::from(m.video),
                path: m
                    .path
                    .as_ref()
                    .and_then(|p| p.to_str())
                    .map_or(FfiStr::EMPTY, FfiStr::of),
                bytes: data.as_ptr(),
                len: data.len(),
            }
        })
        .collect();
    let title = crate::ui::image_preview::photo_title(app, p, current);
    let saved = current.is_some_and(|i| i.path.is_some());
    let labels = [
        "Close preview (Esc)",
        "Open in another app",
        "Copy image",
        "Zoom in",
        if p.is_fit() {
            "Show at original size"
        } else {
            "Fit to the window (0)"
        },
        "Zoom out",
        "Markup",
        "Reply",
        "React",
        "Forward",
        if saved { "Save as…" } else { "Download" },
        "Show in the chat",
        "Previous (Left arrow)",
        "Next (Right arrow)",
        "Fit",
        "Photo",
        "Video",
    ]
    .map(|label| crate::i18n::gettext(app.locale, label));
    let strings = labels.each_ref().map(|s| FfiStr::of(s));
    let palette = &app.palette;
    let data = Frame {
        token,
        path: FfiStr::of(p.path().unwrap().to_str().unwrap()),
        title: FfiStr::of(&title),
        labels: strings.as_ptr(),
        background: palette.overlay.to_srgba_unmultiplied(),
        ink: palette.text.to_srgba_unmultiplied(),
        secondary: palette.secondary.to_srgba_unmultiplied(),
        accent: palette.accent.to_srgba_unmultiplied(),
        lights: f64::from(crate::ui::rail::lights_past(ctx, 0.0)),
        scale: f64::from(ctx.zoom_factor()),
        zoom: p.zoom(),
        fit: u8::from(p.is_fit()),
        markup: u8::from(can_edit(app, p)),
        selected: position.unwrap_or(usize::MAX),
        count: album.len(),
        first,
        length: tiles.len(),
        tiles: tiles.as_ptr(),
    };
    // SAFETY: the live window and all inputs outlive this synchronous call.
    // AppKit copies the strings and visible thumbnail data before returning.
    unsafe { fs_photo_viewer(view, &raw const data, notify) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_viewer_routes_only_current_actions_in_order() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("preview"));
        let token = identity(&app).unwrap();
        STATE.with_borrow_mut(|s| s.shown = token);
        app.actions.clear();
        let target = key(&app.viewer_media[2]);
        app.viewer_media.swap(0, 2);
        handle_events(
            &mut app,
            vec![
                (token ^ 2, 0, 0, 0.0),
                (token, 16, 0, 0.45),
                (token, 14, target, 0.0),
                (token, 7, 0, 0.0),
            ],
        );
        assert_eq!(app.image_preview.as_ref().unwrap().scale(), 0.45);
        assert!(
            matches!(app.actions.as_slice(), [Action::ViewImage {message, ..}] if message == "preview-2")
        );
        app.actions.clear();
        dispatch(&mut app, 14, 0, 0.);
        dispatch(&mut app, 2, 0, 0.);
        dispatch(&mut app, 7, 0, 0.);
        assert!(matches!(app.actions.as_slice(),
            [Action::CopyImage(_), Action::CloseImagePreview, Action::Reply(m)] if m == "preview-1"));
        app.actions.clear();
        dispatch(&mut app, 10, 0, 0.);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::CloseImagePreview, Action::SaveAttachmentAs { .. }]
        ));
        app.actions.clear();
        app.viewer_media[1].video = true;
        assert_eq!(identity(&app), None);
        handle_events(&mut app, vec![(token, 2, 0, 0.)]);
        assert!(app.actions.is_empty());
        STATE.with_borrow_mut(|s| *s = State::default());
    }
}
