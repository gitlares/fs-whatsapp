//! One native review surface, scoped to the active window, account and chat.
//! Swift borrows only bounded previews and returns the staged ID on each click.
use super::image_preview::Playback;
use crate::app::{App, Pending, Staged};
use crate::backend::Waker;
use crate::macos::WindowHost;
use crate::model::{Action, MediaState, PictureSource};
use std::{
    cell::RefCell,
    ffi::c_void,
    hash::{Hash, Hasher},
};

#[repr(C)]
#[derive(Default)]
struct Text {
    ptr: *const u8,
    len: usize,
}
fn text(s: &str) -> Text {
    Text {
        ptr: s.as_ptr(),
        len: s.len(),
    }
}

#[repr(C)]
#[derive(Default)]
struct Item {
    id: u64,
    path: Text,
    pixels: *const u8,
    width: usize,
    height: usize,
    kind: u8,
    straight: u8,
}
impl Item {
    fn rgba(&mut self, size: [usize; 2], bytes: &[u8], straight: bool) {
        if size.iter().all(|n| (1..=1024).contains(n)) && bytes.len() == 4 * size[0] * size[1] {
            self.pixels = bytes.as_ptr();
            [self.width, self.height] = size;
            self.straight = straight.into();
        }
    }
    fn staged(s: &Staged) -> Self {
        let mut item = Self {
            id: s.id,
            ..Default::default()
        };
        match &s.item {
            Pending::File(path) | Pending::Document(path) => {
                item.path = text(path.to_str().unwrap_or_default());
                if editable(&s.item) {
                    item.kind = 1
                }
            }
            Pending::Picture {
                rgba,
                width,
                height,
                ..
            } => {
                item.kind = 2;
                if let Some(p) = &s.preview {
                    item.rgba(p.size, p.pixels().as_flattened(), false)
                } else {
                    item.rgba([*width, *height], rgba, true)
                }
            }
        }
        item
    }
}

#[repr(C)]
#[derive(Default)]
struct Frame {
    token: u64,
    selected: u64,
    items: *const Item,
    count: usize,
    labels: *const Text,
    stage: [f32; 4],
    strip: [f32; 4],
    scale: f32,
    width: u32,
    height: u32,
    crop: [u32; 4],
    mode: u8,
    turns: u8,
    sound: u8,
    favorite: u8,
    background: [u8; 4],
    accent: [u8; 4],
    ink: [u8; 4],
    dim: [u8; 4],
    shadow: [u8; 4],
}
unsafe extern "C" {
    fn fs_media_review(
        view: *mut c_void,
        frame: *const Frame,
        notify: extern "C" fn(u64, i32, u64, f64, f64),
    );
}

#[derive(Default)]
struct State {
    owner: Option<Waker>,
    host: usize,
    token: u64,
    events: Vec<(i32, u64, f64, f64)>,
    send: bool,
    selected: std::collections::HashMap<u64, u64>,
    stage: Option<([f32; 4], u64)>,
    strip: [f32; 4],
    scale: f32,
    sticker: Option<Playback>,
    original: Option<std::sync::Arc<std::sync::OnceLock<Option<crate::model::RgbaImage>>>>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
fn hash(value: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish() | 1
}
fn scope(app: &App) -> u64 {
    hash((&app.core.id, &app.open_chat))
}
fn identity(app: &App) -> u64 {
    if app.accounts.get(app.active).is_none()
        || !app.is_linked()
        || app.app_lock.is_locked()
        || app.call_screen_up()
        || app.dialog.is_some()
        || app.camera.is_some()
        || app.image_preview.is_some()
    {
        return 0;
    }
    if app.picture_edit.is_none() && app.sticker_view.is_none() && app.pending.is_empty() {
        return 0;
    }
    let scope = scope(app);
    if let Some(edit) = &app.picture_edit {
        return hash((scope, 1, edit.target));
    }
    if let Some(p) = &app.sticker_view {
        return hash((scope, 2, p.path(), &p.sound));
    }
    if app.pending.is_empty()
        || !app.chat_view()
        || app.picker.is_some()
        || app.emoji_start.is_some()
        || app.mention_start.is_some()
        || app.reaction_target.is_some()
        || app.selection.is_some()
        || app.editing.is_some()
        || app.recording.is_some()
        || !app.current_chat().is_some_and(|c| c.can_send())
    {
        return 0;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (scope, 0, app.pending.len()).hash(&mut h);
    for staged in &app.pending {
        staged.id.hash(&mut h);
        std::mem::discriminant(&staged.item).hash(&mut h);
        match &staged.item {
            Pending::File(path) | Pending::Document(path) => path.hash(&mut h),
            Pending::Picture { rgba, .. } => std::sync::Arc::as_ptr(rgba).hash(&mut h),
        }
    }
    h.finish() | 1
}
fn editable(item: &Pending) -> bool {
    match item {
        Pending::Picture { .. } => true,
        Pending::File(p) => Pending::is_picture_file(p),
        Pending::Document(_) => false,
    }
}
extern "C" fn notify(token: u64, kind: i32, id: u64, dx: f64, dy: f64) {
    let owner = STATE.with_borrow_mut(|s| {
        if token == 0 || token != s.token {
            return None;
        }
        s.events.push((kind, id, dx, dy));
        s.owner.clone()
    });
    if let Some(w) = owner {
        w.wake()
    }
}

pub(crate) fn begin(app: &mut App) {
    STATE.with_borrow_mut(|s| {
        let owner = app.process_waker();
        if !s.owner.as_ref().is_some_and(|old| old.same_target(&owner)) {
            *s = State {
                owner: Some(owner),
                ..Default::default()
            };
        }
        s.send = false;
        s.stage = None;
        let events = std::mem::take(&mut s.events);
        if events.is_empty() || s.token == 0 || s.token != identity(app) {
            return;
        }
        for (kind, id, dx, dy) in events {
            if app.picture_edit.is_some() {
                super::image_editor::command(app, kind, dx, dy);
                if matches!(kind, 10 | 11) {
                    break;
                }
                continue;
            }
            if app.sticker_view.is_some() {
                super::image_preview::sticker_action(app, kind);
                break;
            }
            let Some(i) = app.staged_at(id) else { continue };
            let item = &app.pending[i].item;
            let action = match kind {
                0 => {
                    if s.selected.len() >= 128 {
                        s.selected.clear()
                    }
                    s.selected.insert(scope(app), id);
                    continue;
                }
                1 => Action::RemovePending(i),
                2 => Action::Attach { documents: false },
                3 => {
                    s.send = true;
                    break;
                }
                4 => Action::ClearPending,
                5 if !matches!(item, Pending::Picture { .. }) => Action::PreviewAttachment(id),
                6 if editable(item) => Action::MarkupPicture(Some(id)),
                7 if editable(item) => Action::EditPicture(id),
                _ => continue,
            };
            app.actions.push(action);
            break;
        }
    })
}
pub(super) fn bar(app: &App, rect: [f32; 4], scale: f32) -> bool {
    STATE.with_borrow_mut(|s| {
        s.strip = rect;
        s.scale = scale;
        std::mem::take(&mut s.send) && s.token == identity(app)
    })
}
pub(super) fn stage(rect: [f32; 4], app: &App) {
    STATE.with_borrow_mut(|s| s.stage = Some((rect, identity(app))))
}

pub(crate) fn close() {
    let old = STATE.with_borrow_mut(std::mem::take);
    if old.host != 0 && old.token != 0 && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: called before the host leaves the main thread.
        unsafe { fs_media_review(old.host as *mut c_void, std::ptr::null(), notify) }
    }
}

pub(crate) fn sync(app: &App, host: WindowHost<'_>) {
    let Some(view) = host.view() else { return };
    let mut token = identity(app);
    if token == 0 && STATE.with_borrow(|s| s.token == 0) {
        return;
    }
    let mut state = STATE.with_borrow_mut(std::mem::take);
    if app.picture_edit.is_none()
        && app.sticker_view.is_none()
        && state.stage.is_none_or(|(_, key)| key != token)
    {
        token = 0
    }
    if state.token != token {
        state.sticker = None;
        state.original = None;
        if token == 0 {
            // SAFETY: the host is alive on the main thread.
            unsafe { fs_media_review(view, std::ptr::null(), notify) }
        }
    }
    state.token = token;
    state.host = view as usize;
    if token != 0 {
        present(app, view, &mut state)
    }
    STATE.with_borrow_mut(|s| *s = state)
}

fn present(app: &App, view: *mut c_void, s: &mut State) {
    let p = app.palette;
    let mut f = Frame {
        token: s.token,
        scale: s.scale,
        strip: s.strip,
        stage: s.stage.map_or([0.; 4], |v| v.0),
        background: p.window.to_srgba_unmultiplied(),
        accent: p.accent.to_srgba_unmultiplied(),
        ink: p.text.to_srgba_unmultiplied(),
        dim: p.secondary.to_srgba_unmultiplied(),
        shadow: p.shadow.to_srgba_unmultiplied(),
        ..Default::default()
    };
    let mut labels = [
        "Add attachments",
        "Remove attachment",
        "Send",
        "Discard attachments",
        "Quick Look",
        "Markup",
        "Edit picture",
        "Cancel (Esc)",
        "Keep this crop",
        "Turn left",
        "Turn right",
        "Reset",
        "Photo {}",
        "Attachment {}",
        "Add to favorites",
        "Play the sticker's sound",
        "",
        "",
    ]
    .map(|key| crate::i18n::gettext(app.locale, key).into_owned());
    let mut items = Vec::new();
    if let Some(edit) = &app.picture_edit {
        f.mode = 1;
        f.turns = edit.turns;
        (f.width, f.height) = edit.displayed_size();
        let c = edit.crop;
        f.crop = [c.x, c.y, c.width, c.height];
        let mut item = Item {
            id: edit.target,
            ..Default::default()
        };
        let staged = app.pending.iter().find(|s| s.id == edit.target);
        match (&edit.source, staged) {
            (PictureSource::File(path), _) => {
                item.path = text(path.to_str().unwrap_or_default());
                item.kind = 1
            }
            (PictureSource::Pasted(rgba), Some(staged)) if matches!(&staged.item,Pending::Picture{rgba:source,..} if std::sync::Arc::ptr_eq(source,rgba)) =>
            {
                // The first crop can reuse the draft's bounded preview. A
                // second crop after the file replaced it needs its original.
                item = Item::staged(staged);
            }
            (PictureSource::Pasted(rgba), _) => {
                item.kind = 2;
                let result = s.original.get_or_insert_with(|| {
                    let result = std::sync::Arc::new(std::sync::OnceLock::new());
                    let out = result.clone();
                    let owner = app.process_waker();
                    let rgba = rgba.clone();
                    let (w, h) = (edit.width as usize, edit.height as usize);
                    let _ = std::thread::Builder::new()
                        .name("crop-preview".into())
                        .spawn(move || {
                            let _ = out.set(crate::backend::picture_edit::preview(w, h, &rgba));
                            owner.wake();
                        });
                    result
                });
                if let Some(Some(image)) = result.get() {
                    item.rgba(image.size, image.pixels().as_flattened(), false)
                }
            }
        }
        items.push(item);
    } else if let Some(preview) = &app.sticker_view {
        f.mode = 2;
        labels[16] = preview.pack_name().unwrap_or_default().to_owned();
        labels[17] = preview.publisher().unwrap_or_default().to_owned();
        if preview.path().extension().is_none_or(|ext| ext != "was") {
            f.favorite = 1;
            if preview.favorite(&app.stickers_saved).is_some() {
                f.favorite = 2;
                labels[14] = crate::i18n::gettext(app.locale, "Remove from favorites").into_owned();
            }
        }
        if let Some(message) = &preview.sound
            && let Some(audio) = app
                .open_chat
                .as_ref()
                .and_then(|chat| app.conversations.get(chat))
                .and_then(|c| c.message(message))
                .and_then(|m| m.content.sticker_audio())
        {
            f.sound = match (app.player.status(message).state, &audio.state) {
                (crate::audio::State::Loading, _) | (_, MediaState::Downloading) => 3,
                (crate::audio::State::Playing, _) => {
                    labels[15] =
                        crate::i18n::gettext(app.locale, "Stop the sticker's sound").into_owned();
                    2
                }
                (_, MediaState::Failed(e)) => {
                    labels[15] = e.clone();
                    4
                }
                _ => 1,
            };
        }
        let owner = app.process_waker();
        let play = s.sticker.get_or_insert_with(|| {
            Playback::load(preview.path(), preview.animated(), owner.clone())
        });
        let mut item = Item {
            kind: 2,
            ..Default::default()
        };
        if let Some((image, i)) = play.current(f.sound == 2, &owner) {
            item.id = i as u64 + 1;
            item.rgba(image.size, image.pixels().as_flattened(), false);
        }
        items.push(item);
    } else {
        f.selected = s
            .selected
            .get(&scope(app))
            .copied()
            .filter(|id| app.staged_at(*id).is_some())
            .unwrap_or(app.pending[0].id);
        items.extend(app.pending.iter().map(Item::staged));
    }
    let strings = labels.each_ref().map(|s| text(s));
    f.labels = strings.as_ptr();
    f.items = items.as_ptr();
    f.count = items.len();
    // SAFETY: the synchronous call borrows the strings, tiles and current
    // pixels. Swift copies any bytes it uses after this call.
    unsafe { fs_media_review(view, &f, notify) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_events_require_the_same_draft_and_recheck_editability() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        crate::demo::populate(&mut app);
        let id = app.stage(Pending::Document("picture.png".into()));
        begin(&mut app);
        let token = identity(&app);
        assert_ne!(token, 0);
        STATE.with_borrow_mut(|s| s.token = token);
        app.actions.clear();
        notify(token, 7, id, 0., 0.);
        begin(&mut app);
        assert!(app.actions.is_empty(), "a document is never cropped");
        notify(token, 5, id, 0., 0.);
        begin(&mut app);
        assert_eq!(app.actions, vec![Action::PreviewAttachment(id)]);
        notify(token, 3, id, 0., 0.);
        begin(&mut app);
        app.stage(Pending::Document("another.pdf".into()));
        assert!(
            !bar(&app, [0.; 4], 1.),
            "a stale send must not include new files"
        );
        close();
    }

    #[test]
    fn native_view_only_borrows_bounded_valid_paste_data() {
        let mut item = Item::default();
        let pixel = [12, 14, 16, 255];
        item.rgba([1025, 1], &pixel, true);
        assert!(item.pixels.is_null());
        item.rgba([1, 1], &pixel[..3], true);
        assert!(item.pixels.is_null());
        item.rgba([1, 1], &pixel, true);
        assert_eq!(item.pixels, pixel.as_ptr());
        assert_eq!(item.straight, 1);
    }
}
