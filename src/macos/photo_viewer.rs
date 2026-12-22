//! AppKit media viewer. Only a window of album thumbnails crosses the
//! bridge. Rust resolves every queued click against the current preview.
use super::chat_list::FfiStr;
use crate::app::App;
use crate::backend::Waker;
use crate::image_preview::PreviewState;
use crate::macos::WindowHost;
use crate::model::{Action, Content, Dialog, MediaItem, MediaState, Motion};
use std::{
    cell::{Cell, RefCell},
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
    movie: super::movie::Movie,
    time: FfiStr,
    error: FfiStr,
    motion_hint: FfiStr,
    clip: u8,
    motion: u8,
    downloading: u8,
    unreadable: u8,
    /// The message in the transcript and its card, so the picture can leave
    /// from its bubble and go back to it. Zero is no message.
    row: u64,
    card: i32,
}

unsafe extern "C" {
    fn fs_photo_viewer(
        host: *mut c_void,
        frame: *const Frame,
        notify: extern "C" fn(u64, i32, u64, f64),
    );
}

#[derive(Clone, Copy)]
struct Layout {
    lights: f32,
    scale: f32,
}

#[derive(Default)]
struct State {
    owner: Option<Waker>,
    host: usize,
    requested: Option<Layout>,
    shown: u64,
    first: usize,
    events: Vec<(u64, i32, u64, f64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    // Keep callbacks from a previous window distinct even when it had
    // exactly the same account, message and path.
    static SESSION: Cell<u64> = const { Cell::new(0) };
}

impl State {
    fn belongs_to(&self, owner: &Waker) -> bool {
        self.owner.as_ref().is_some_and(|w| w.same_target(owner))
    }

    fn bind(&mut self, host: usize, owner: Waker) {
        if self.host != host || !self.belongs_to(&owner) {
            SESSION.set(SESSION.get().wrapping_add(1));
            *self = Self {
                host,
                owner: Some(owner),
                ..Default::default()
            };
        }
        self.requested = None;
    }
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
    {
        return None;
    }
    Some(hash((
        SESSION.get(),
        &app.core.id,
        p.chat(),
        p.message(),
        p.card(),
        p.path(),
        p.shows_video(&app.viewer_media),
        p.motion(),
    )))
}

extern "C" fn notify(token: u64, kind: i32, value: u64, factor: f64) {
    let owner = STATE.with_borrow_mut(|s| {
        if token == 0 || s.shown != token {
            return None;
        }
        s.events.push((token, kind, value, factor));
        s.owner.clone()
    });
    if let Some(owner) = owner {
        owner.wake();
    }
}

fn motion<'a>(app: &'a App, p: &PreviewState) -> Option<&'a Motion> {
    let row = app.conversations.get(p.chat())?.message(p.message())?;
    if let Content::Image { motion, .. } = &row.content {
        return motion.as_ref();
    }
    None
}

fn playing_item(app: &App, p: &PreviewState) -> bool {
    p.shows_video(&app.viewer_media)
        && p.clip_path().is_some()
        && app.video.message() == Some(p.message())
        && app.video.path() == p.clip_path()
}

fn downloading(app: &App, p: &PreviewState) -> bool {
    matches!(
        app.viewer_media_state.get(p.message()),
        Some(MediaState::Downloading)
    )
}

fn can_edit(app: &App, p: &PreviewState) -> bool {
    p.path().is_some()
        && !p.shows_video(&app.viewer_media)
        && !p.stands_alone()
        && app.open_chat.as_deref() == Some(p.chat())
        && !app.pending_view_once
}

fn dispatch(app: &mut App, kind: i32, value: u64, factor: f64) {
    let Some(p) = app.image_preview.as_ref() else {
        return;
    };
    let clip = p.shows_video(&app.viewer_media);
    let photo = !clip && p.path().is_some();
    if !photo && matches!(kind, 2..=6 | 15 | 16 | 18) {
        return;
    }
    let mut close = false;
    let action = match kind {
        0 => Action::CloseImagePreview,
        1 => match p.path() {
            Some(path) => Action::OpenFile(path.to_owned()),
            None => return,
        },
        2 => Action::CopyImage(p.path().unwrap().to_owned()),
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
                    None if downloading(app, p) => return,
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
        20 if p.path().is_none() && !downloading(app, p) => Action::Download {
            chat: p.chat().into(),
            message: p.message().into(),
            manual: true,
            card: p.card(),
        },
        20 if clip => {
            let Some(path) = p.clip_path() else { return };
            Action::PlayVideo {
                message: p.message().into(),
                path: path.to_owned(),
            }
        }
        21 if playing_item(app, p) => Action::ToggleVideoSound,
        22 if playing_item(app, p) => Action::CycleVideoSpeed,
        23 if playing_item(app, p) && (0.0..=1.0).contains(&factor) => Action::SeekVideo {
            message: p.message().into(),
            fraction: factor as f32,
        },
        24 => {
            let Some(m) = motion(app, p) else { return };
            if matches!(m.state, MediaState::Downloading) {
                return;
            }
            match (p.motion(), &m.path) {
                (Some(_), _) => Action::ViewImage {
                    message: p.message().into(),
                    card: None,
                },
                (None, Some(path)) => Action::ExpandVideo {
                    message: p.message().into(),
                    path: path.clone(),
                },
                (None, None) => Action::DownloadMotion {
                    chat: p.chat().into(),
                    message: p.message().into(),
                },
            }
        }
        25 | 26 if playing_item(app, p) => {
            let Some(status) = app.video.status(p.message()) else {
                return;
            };
            let seconds = if kind == 25 { -5.0 } else { 5.0 };
            let Some(action) =
                crate::image_preview::seek(p.message(), status.position, status.total, seconds)
            else {
                return;
            };
            action
        }
        12 | 25 => Action::ViewerStep(-1),
        13 | 26 => Action::ViewerStep(1),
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

pub fn begin(app: &mut App, host: WindowHost<'_>) {
    crate::ui::attachment_preview::begin(app);
    let Some(view) = host.view() else { return };
    let owner = app.process_waker();
    let (replace, events) = STATE.with_borrow_mut(|s| {
        let replace = s.shown != 0 && s.host == view as usize && !s.belongs_to(&owner);
        s.bind(view as usize, owner);
        (replace, std::mem::take(&mut s.events))
    });
    if replace {
        hide(view);
    }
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
            _ => dispatch(app, kind, value, factor),
        }
        // Ignore any remaining clicks from the previous photo.
        if matches!(kind, 0 | 7..=14 | 24..=26) {
            break;
        }
    }
}

fn available(app: &App) -> bool {
    identity(app).is_some() && STATE.with_borrow(|s| s.belongs_to(&app.process_waker()))
}

pub(crate) fn reserve(app: &App, lights: f32, scale: f32) -> bool {
    if !available(app) {
        return false;
    }
    STATE.with_borrow_mut(|s| s.requested = Some(Layout { lights, scale }));
    true
}

fn hide(view: *mut c_void) {
    // SAFETY: called synchronously on the main thread before host teardown.
    unsafe { fs_photo_viewer(view, std::ptr::null(), notify) };
}

pub fn close() {
    crate::ui::attachment_preview::close();
    let s = STATE.with_borrow_mut(std::mem::take);
    if s.shown != 0 && objc2::MainThreadMarker::new().is_some() {
        hide(s.host as *mut c_void);
    }
}

pub fn sync(app: &App, host: WindowHost<'_>) {
    crate::ui::attachment_preview::sync(app, host);
    let Some(view) = host.view() else { return };
    let owner = app.process_waker();
    let Some(requested) = STATE
        .with_borrow(|s| (s.host == view as usize && s.belongs_to(&owner)).then_some(s.requested))
    else {
        return;
    };
    let Some((layout, token)) = requested.zip(identity(app)) else {
        let visible = STATE.with_borrow_mut(|s| std::mem::take(&mut s.shown) != 0);
        if visible {
            hide(view);
            owner.wake();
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
    let clip = p.shows_video(album);
    let active = playing_item(app, p);
    let time = if active {
        app.video.saw(p.message());
        if app.video.inline_pixels().is_none() && app.video.is_active() {
            owner.wake_after(std::time::Duration::from_millis(40));
        }
        app.video
            .status(p.message())
            .map(|status| {
                format!(
                    "{} / {}",
                    crate::util::duration(status.position.as_secs() as u32),
                    crate::util::duration(status.total.as_secs() as u32)
                )
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let error = match app.viewer_media_state.get(p.message()) {
        Some(MediaState::Failed(reason)) if p.path().is_none() => reason.as_str(),
        _ => "",
    };
    let (motion_state, motion_hint) = match motion(app, p) {
        None => (0, std::borrow::Cow::Borrowed("")),
        Some(m) if matches!(m.state, MediaState::Downloading) => {
            (3, crate::i18n::gettext(app.locale, "Downloading…"))
        }
        Some(_) if p.motion().is_some() => (2, crate::i18n::gettext(app.locale, "Show the photo")),
        Some(m) => (
            1,
            match &m.state {
                MediaState::Failed(reason) => std::borrow::Cow::Borrowed(reason.as_str()),
                _ => crate::i18n::gettext(app.locale, "Play motion photo"),
            },
        ),
    };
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
        "Play",
        "Pause",
        "Mute",
        "Unmute",
        "Playback speed",
        "Back to the message (Esc)",
        "Download",
        "This image could not be displayed in FS Whats.",
        "Open externally",
        "Seek",
        "Downloading…",
    ]
    .map(|label| crate::i18n::gettext(app.locale, label));
    let strings = labels.each_ref().map(|s| FfiStr::of(s));
    let palette = &app.palette;
    let data = Frame {
        token,
        path: p
            .path()
            .and_then(|path| path.to_str())
            .map_or(FfiStr::EMPTY, FfiStr::of),
        title: FfiStr::of(&title),
        labels: strings.as_ptr(),
        background: palette.overlay.to_srgba_unmultiplied(),
        ink: palette.text.to_srgba_unmultiplied(),
        secondary: palette.secondary.to_srgba_unmultiplied(),
        accent: palette.accent.to_srgba_unmultiplied(),
        lights: f64::from(layout.lights),
        scale: f64::from(layout.scale),
        zoom: p.zoom(),
        fit: u8::from(p.is_fit()),
        markup: u8::from(can_edit(app, p)),
        selected: position.unwrap_or(usize::MAX),
        count: album.len(),
        first,
        length: tiles.len(),
        tiles: tiles.as_ptr(),
        movie: if active {
            super::movie::frame(app)
        } else {
            Default::default()
        },
        time: FfiStr::of(&time),
        error: FfiStr::of(error),
        motion_hint: FfiStr::of(&motion_hint),
        clip: u8::from(clip),
        motion: motion_state,
        downloading: u8::from(p.path().is_none() && downloading(app, p)),
        unreadable: u8::from(p.path().is_some_and(|path| path.to_str().is_none())),
        row: super::row_of(p.message()),
        card: super::card_of(p.card()),
    };
    // SAFETY: the live window and all inputs outlive this synchronous call.
    // AppKit copies the strings and visible thumbnail data before returning.
    unsafe { fs_photo_viewer(view, &raw const data, notify) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_rejects_callbacks_after_rebinding_the_same_photo() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("preview"));
        let owner = app.process_waker();
        let (tx, rx) = std::sync::mpsc::channel();
        owner.attach(move |delay| {
            let _ = tx.send(delay);
        });

        // A host owned by a different app cannot reserve this gallery.
        STATE.with_borrow_mut(|s| s.bind(1, Waker::default()));
        assert!(!reserve(&app, 65.0, 1.25));
        let stale = identity(&app).unwrap();
        STATE.with_borrow_mut(|s| {
            s.shown = stale;
            s.events.push((stale, 0, 0, 0.0));
            s.bind(1, owner.clone());
            assert!(s.events.is_empty());
        });
        assert!(reserve(&app, 65.0, 1.25));
        let token = identity(&app).unwrap();
        assert_ne!(token, stale);
        STATE.with_borrow_mut(|s| s.shown = token);
        notify(stale, 0, 0, 0.0);
        assert!(rx.try_recv().is_err());
        notify(token, 0, 0, 0.0);
        assert_eq!(rx.try_recv().unwrap(), std::time::Duration::ZERO);
        STATE.with_borrow_mut(|s| {
            s.bind(1, owner);
            assert_eq!(s.events, [(token, 0, 0, 0.0)]);
            *s = State::default();
        });
    }

    #[test]
    fn viewer_keeps_downloads_and_controls_bound_to_the_current_clip() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("video"));
        let chat = app.open_chat.clone().unwrap();
        let path = app.dirs.media_cache_dir().join("demo-video.mp4");
        app.image_preview = Some(PreviewState::new_clip(
            path.clone(),
            chat.clone(),
            "demo-video".into(),
        ));
        app.actions.clear();
        let token = identity(&app).unwrap();
        STATE.with_borrow_mut(|s| s.shown = token);
        for kind in [2, 3, 4, 5, 6, 15, 16, 18, 21, 22, 23, 24] {
            dispatch(&mut app, kind, 0, 0.5);
        }
        assert!(app.actions.is_empty());
        dispatch(&mut app, 20, 0, 0.);
        assert!(
            matches!(app.actions.pop(), Some(Action::PlayVideo { message, path: p })
            if message == "demo-video" && p == path)
        );
        app.video.toggle("demo-video", &path);
        assert!(playing_item(&app, app.image_preview.as_ref().unwrap()));
        for fraction in [f64::NAN, -1.0, 2.0] {
            dispatch(&mut app, 23, 0, fraction);
        }
        dispatch(&mut app, 21, 0, 0.);
        dispatch(&mut app, 22, 0, 0.);
        dispatch(&mut app, 23, 0, 0.5);
        assert!(matches!(app.actions.as_slice(), [Action::ToggleVideoSound,
            Action::CycleVideoSpeed, Action::SeekVideo { message, fraction: 0.5 }] if message == "demo-video"));
        app.actions.clear();
        app.image_preview
            .as_mut()
            .unwrap()
            .show_album_item(None, "next".into(), Some(2));
        assert!(identity(&app).is_some()); // The album may still be loading.
        handle_events(&mut app, vec![(token, 21, 0, 0.0)]);
        app.viewer_media_state
            .insert("next".into(), MediaState::Downloading);
        dispatch(&mut app, 20, 0, 0.);
        assert!(app.actions.is_empty());
        app.viewer_media_state
            .insert("next".into(), MediaState::Failed("retry".into()));
        dispatch(&mut app, 20, 0, 0.);
        assert!(matches!(app.actions.pop(),Some(Action::Download {
            message, chat: c, card: Some(2), manual: true
        }) if c == chat && message == "next"));
        STATE.with_borrow_mut(|s| *s = State::default());
    }

    #[test]
    fn motion_control_returns_to_the_same_still() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("motion"));
        let chat = app.open_chat.clone().unwrap();
        app.image_preview = Some(PreviewState::new(
            Some("photo.jpg".into()),
            chat,
            "demo-motion".into(),
        ));
        app.actions.clear();
        let still = identity(&app).unwrap();
        dispatch(&mut app, 24, 0, 0.);
        let Some(Action::ExpandVideo { message, path }) = app.actions.pop() else {
            panic!()
        };
        assert_eq!(message, "demo-motion");
        app.image_preview.as_mut().unwrap().play_motion(path);
        assert_ne!(identity(&app), Some(still));
        dispatch(&mut app, 24, 0, 0.);
        assert!(
            matches!(app.actions.pop(), Some(Action::ViewImage {message, card: None}) if message == "demo-motion")
        );
    }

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
        assert_ne!(identity(&app), Some(token));
        handle_events(&mut app, vec![(token, 2, 0, 0.)]);
        assert!(app.actions.is_empty());
        STATE.with_borrow_mut(|s| *s = State::default());
    }
}
