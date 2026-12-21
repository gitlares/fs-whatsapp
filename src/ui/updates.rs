//! The Updates page: the account's status ("story") updates, newest first,
//! and the viewer and composer beside them.
//!
//! Statuses live for 24 hours. The worker files them in the archive and the
//! page reads one list per poster: a ring marks a poster with something new,
//! and opening one marks their posts viewed here and on WhatsApp.

use super::{calls::Empty, native_pages::Page};
use crate::app::App;
use crate::backend::Waker;
use crate::i18n::{Locale, gettext};
use crate::macos::{WindowHost, chat_list::ListEvent, movie};
use crate::model::{Action, ChatId, Content, STATUS_LIFE_SECS, StatusUpdate};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    hash::{Hash, Hasher},
    time::Duration,
};

/// The backgrounds a text status can be posted on, as 0xAARRGGBB.
pub const BACKGROUNDS: [u32; 6] = [
    0xFF1E6E4F, 0xFF1F3A5F, 0xFF5B2A6E, 0xFF7A2E1D, 0xFF2E4A2E, 0xFF3A3A3A,
];

/// The name of a background, in the reader's language, for the swatches'
/// accessible names. Each name is its own literal, so extraction finds it.
fn background_name(locale: Locale, background: u32) -> std::borrow::Cow<'static, str> {
    match BACKGROUNDS.iter().position(|known| *known == background) {
        Some(0) => gettext(locale, "Green"),
        Some(1) => gettext(locale, "Blue"),
        Some(2) => gettext(locale, "Purple"),
        Some(3) => gettext(locale, "Red"),
        Some(4) => gettext(locale, "Olive"),
        Some(5) => gettext(locale, "Gray"),
        _ => gettext(locale, "Color"),
    }
}

/// Asks for a repaint when the next status reaches its 24 hours, so an open
/// Updates page drops it without waiting for another event.
fn schedule_expiry(wake: impl Fn(Duration), statuses: &[StatusUpdate]) {
    let now = crate::util::now();
    if let Some(next) = statuses
        .iter()
        .filter(|status| status.is_live(now))
        .map(|status| status.timestamp + STATUS_LIFE_SECS)
        .min()
    {
        wake(std::time::Duration::from_secs((next - now).max(1) as u64));
    }
}

/// One poster's run of statuses, oldest first, with their newest time.
#[derive(Clone, Debug)]
pub struct Group {
    pub sender: ChatId,
    pub name: String,
    pub statuses: Vec<StatusUpdate>,
}

impl Group {
    /// The newest time in the run.
    pub fn latest(&self) -> i64 {
        self.statuses
            .last()
            .map(|status| status.timestamp)
            .unwrap_or(0)
    }

    /// Whether these are our own posts.
    pub fn ours(&self) -> bool {
        self.statuses.iter().any(|status| status.from_me)
    }

    /// The name the list and the viewer give the poster: ours are "My
    /// status", as on the phone.
    pub fn title(&self, locale: Locale) -> String {
        if self.ours() {
            gettext(locale, "My status").into_owned()
        } else {
            self.name.clone()
        }
    }

    /// How many posts this device has not shown yet.
    pub fn unseen(&self) -> usize {
        self.statuses.iter().filter(|status| !status.viewed).count()
    }
}

/// Groups the statuses still inside their 24 hours by poster: ours first,
/// then the rest by their newest post, each run oldest first so the viewer
/// plays them in order.
pub fn grouped(statuses: &[StatusUpdate]) -> Vec<Group> {
    let now = crate::util::now();
    let mut groups: Vec<Group> = Vec::new();
    for status in statuses.iter().filter(|status| status.is_live(now)) {
        match groups
            .iter_mut()
            .find(|group| group.sender == status.sender)
        {
            Some(group) => group.statuses.push(status.clone()),
            None => groups.push(Group {
                sender: status.sender.clone(),
                name: status.display_name(),
                statuses: vec![status.clone()],
            }),
        }
    }
    for group in &mut groups {
        group.statuses.sort_by_key(|status| status.timestamp);
    }
    groups.sort_by(|left, right| {
        right
            .ours()
            .cmp(&left.ours())
            .then_with(|| right.latest().cmp(&left.latest()))
    });
    groups
}

pub(super) fn list(app: &mut App) -> Result<Page, Empty> {
    let groups = grouped(&app.statuses);
    if groups.is_empty() {
        let (title, body) = if app.statuses_loaded {
            (
                gettext(app.locale, "No updates"),
                gettext(
                    app.locale,
                    "Status updates from your contacts, and the ones you post, appear here for 24 hours.",
                ),
            )
        } else {
            (
                gettext(app.locale, "Loading…"),
                gettext(app.locale, "Reading this account's status updates."),
            )
        };

        return Err(Empty {
            icon: crate::theme::Icon::CircleDashed,
            title: title.into_owned(),
            body: body.into_owned(),
        });
    }
    let rows: Vec<_> = groups.iter().map(|group| native_row(app, group)).collect();
    let selected = match &app.status_viewer {
        Some(sender) if !app.status_composing => sender.clone(),
        _ => String::new(),
    };
    let label = gettext(app.locale, "Updates").into_owned();

    Ok(Page {
        kind: super::native_pages::UPDATES,
        rows,
        selected,
        label,
    })
}
pub(super) fn activate(page: &Page, event: ListEvent, actions: &mut Vec<Action>) {
    if let ListEvent::Open(sender) = event
        && page.rows.iter().any(|r| r.id == sender)
    {
        actions.push(Action::OpenStatusSender(sender));
    }
}
/// One poster's row for AppKit: what `row` draws, as data.
fn native_row(app: &mut App, group: &Group) -> crate::macos::chat_list::Row {
    use crate::macos::chat_list::{Run, extra, flag};
    use crate::ui::native_pages::avatar_row;

    let palette = app.palette;
    let locale = app.locale;
    let unseen = group.unseen() > 0;
    let stamp = crate::util::chat_stamp(locale, group.latest());
    let summary = row_summary(locale, group);
    let name = group.title(locale);
    let picture = app.avatar(&group.sender);
    let mut row = avatar_row(
        &palette,
        group.sender.clone(),
        &group.name,
        &group.sender,
        picture,
    );
    row.title = name.clone();
    row.access = format!("{name}, {summary}, {stamp}");
    row.stamp = stamp;
    let (stamp_color, line_color) = if unseen {
        (palette.accent, palette.secondary)
    } else {
        (palette.dim, palette.dim)
    };
    row.stamp_rgba = stamp_color.to_srgba_unmultiplied();
    row.extra = extra::RING | if unseen { 0 } else { extra::NAME_MEDIUM };
    if unseen {
        row.flags |= flag::NAME_BOLD;
    }
    // The ring stands clear of the picture, in the accent while something is unseen.
    row.ring = (if unseen {
        palette.accent
    } else {
        palette.outline
    })
    .to_srgba_unmultiplied();
    row.runs.push(Run {
        text: summary,
        weight: 0,
        rgba: line_color.to_srgba_unmultiplied(),
    });
    row
}

/// What a poster's row says under their name: how many posts, and how many
/// of them are new.
fn row_summary(locale: Locale, group: &Group) -> String {
    let count = group.statuses.len();
    let summary = if count == 1 {
        gettext(locale, "1 update").into_owned()
    } else {
        gettext(locale, "{count} updates").replace("{count}", &count.to_string())
    };
    match group.unseen() {
        0 => summary,
        unseen => format!(
            "{summary} · {}",
            gettext(locale, "{count} new").replace("{count}", &unseen.to_string())
        ),
    }
}

#[derive(Default)]
struct Pane {
    owner: Option<Waker>,
    token: u64,
    pending: Option<Value>,
    events: Vec<(i32, f64, String)>,
    video: Option<String>,
}
thread_local! { static PANE:RefCell<Pane>=RefCell::default(); }

extern "C" fn notify(token: u64, kind: i32, value: f64, bytes: *const u8, len: usize) {
    let owner = PANE.with_borrow_mut(|state| {
        if token != state.token {
            return None;
        }
        let text = if len == 0 || bytes.is_null() {
            String::new()
        } else {
            // SAFETY: Swift lends a UTF-8 buffer for this callback.
            String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) }).into_owned()
        };
        if matches!(kind, 4 | 11) && state.events.last().is_some_and(|e| e.0 == kind) {
            state.events.pop();
        }
        state.events.push((kind, value, text));
        state.owner.clone()
    });
    if let Some(owner) = owner {
        owner.wake();
    }
}

fn controls_width(width: f32, room: f32) -> f32 {
    width.max(240.).min(room)
}

/// Borrow just this poster's live statuses. The active player runs at video
/// cadence, so do not clone the whole list again on each validate and draw.
fn selection(app: &App) -> Option<(Vec<&StatusUpdate>, usize)> {
    if app.status_composing {
        return None;
    }
    let sender = app.status_viewer.as_ref()?;
    let now = crate::util::now();
    let mut run: Vec<_> = app
        .statuses
        .iter()
        .filter(|p| &p.sender == sender && p.is_live(now))
        .collect();
    let index = app.status_index.min(run.len().checked_sub(1)?);
    run.sort_by_key(|p| p.timestamp);
    Some((run, index))
}

fn identity(app: &App, post: Option<&StatusUpdate>) -> u64 {
    let mut key = std::collections::hash_map::DefaultHasher::new();
    (
        &app.core.id,
        app.status_composing,
        app.status_pick_token,
        &app.status_image,
        &app.status_viewer,
        app.status_index,
        post.map(|p| &p.id),
    )
        .hash(&mut key);
    key.finish()
}

fn apply(app: &mut App, post: Option<&StatusUpdate>, events: Vec<(i32, f64, String)>) {
    for (kind, value, text) in events {
        if app.status_composing {
            match kind {
                1 => {
                    app.actions.push(Action::ComposeStatus);
                    break;
                }
                4 if app.status_image.is_some() => app.status_caption = text,
                4 => app.status_text = text,
                5 if BACKGROUNDS.contains(&(value as u32)) => app.status_background = value as u32,
                6 => app.actions.push(Action::PickStatusImage),
                7 => {
                    app.status_image = None;
                    break;
                }
                8 if app.status_posting.is_none() => {
                    let text = text.trim().to_owned();
                    if let Some(path) = app.status_image.clone() {
                        app.actions.push(Action::PostStatusImage {
                            path,
                            caption: (!text.is_empty()).then_some(text),
                        });
                    } else if !text.is_empty() {
                        let background = app.status_background;
                        app.actions
                            .push(Action::PostStatusText { text, background });
                    }
                    break;
                }
                _ => {}
            }
        } else if let Some(status) = post {
            let id = status.id.clone();
            let action = match kind {
                1 => Action::CloseStatusViewer,
                2 => Action::PreviousStatus,
                3 => Action::NextStatus,
                9 => Action::RetryStatusMedia { id },
                10 => {
                    let Content::Video { media, .. } = &status.content else {
                        continue;
                    };
                    let Some(path) = media.path.clone() else {
                        continue;
                    };
                    Action::PlayVideo { message: id, path }
                }
                11 if app.video.message() == Some(&id) => Action::SeekVideo {
                    message: id,
                    fraction: value.clamp(0., 1.) as f32,
                },
                12 if app.video.message() == Some(&id) => Action::CycleVideoSpeed,
                13 if app.video.message() == Some(&id) => Action::ToggleVideoSound,
                _ => continue,
            };
            app.actions.push(action);
        }
    }
}

/// The page owns all state and action targets. Swift receives only the current card.
pub fn show(app: &mut App, rect: [f32; 4], scale: f32, wake: impl Fn(Duration)) {
    schedule_expiry(wake, &app.statuses);
    let selected = selection(app).map(|(run, index)| {
        let title = if run.iter().any(|s| s.from_me) {
            gettext(app.locale, "My status").into_owned()
        } else {
            run[0].display_name()
        };
        (run[index].clone(), index, run.len(), title)
    });
    let post = selected.as_ref().map(|(status, ..)| status);
    let token = identity(app, post);
    let owner = app.process_waker();
    let events = PANE.with_borrow_mut(|s| {
        if s.token != token || !s.owner.as_ref().is_some_and(|w| w.same_target(&owner)) {
            s.events.clear();
        }
        s.owner = Some(owner);
        std::mem::take(&mut s.events)
    });
    apply(app, post, events);
    let token = identity(app, post);
    let locale = app.locale;
    let [_, _, width, height] = rect;
    let top = super::conversation::HEADER_ROW + 16.;
    let y = top + if app.status_composing { 20. } else { 35. };
    let room = (width - 40.).max(0.);
    let h = (height - y - if app.status_composing { 68. } else { 20. }).max(0.);
    let mut data = json!({
        "rect": rect,
        "scale": scale,
        "header": [0.,0.,width,top],
        "card": [20.,y,room,h],
        "close": gettext(locale,"Close"),
        "accent": app.palette.accent.to_srgba_unmultiplied(),
        "surface": app.palette.surface.to_srgba_unmultiplied(),
        "panel": app.palette.panel.to_srgba_unmultiplied(),
        "ink": app.palette.text.to_srgba_unmultiplied(),
        "secondary": app.palette.secondary.to_srgba_unmultiplied(),
    });
    let mut video = None;
    if app.status_composing {
        data["mode"] = json!("compose");
        data["title"] = json!(gettext(locale, "New status"));
        data["posting"] = json!(app.status_posting.is_some());
        data["post"] = json!(gettext(locale, "Post"));
        if let Some(path) = &app.status_image {
            data["path"] = json!(path.to_string_lossy());
            data["text"] = json!(app.status_caption);
            data["placeholder"] = json!(gettext(locale, "Caption"));
            data["remove"] = json!(gettext(locale, "Remove the picture"));
        } else {
            data["text"] = json!(app.status_text);
            data["placeholder"] = json!(gettext(locale, "Type a status"));
            data["colors"] = json!(BACKGROUNDS);
            data["names"] = json!(BACKGROUNDS.map(|c| background_name(locale, c)));
            data["color"] = json!(app.status_background);
            data["add"] = json!(gettext(locale, "Add a picture"));
        }
    } else if let Some((status, index, count, title)) = selected.as_ref() {
        if !status.viewed {
            app.actions.push(Action::MarkStatusViewed {
                id: status.id.clone(),
                sender: status.sender.clone(),
            });
        }
        data["title"] = json!(title);
        data["avatarColor"] = json!(
            app.palette
                .avatar(crate::util::hue(&status.sender))
                .to_srgba_unmultiplied()
        );
        data["avatar"] = json!(
            app.avatar(&status.sender)
                .map(|p| p.to_string_lossy().into_owned())
        );
        data["stamp"] = json!(crate::util::chat_stamp(locale, status.timestamp));
        data["count"] = json!(count);
        data["index"] = json!(index);
        data["previous"] = json!(gettext(locale, "Previous"));
        data["next"] = json!(gettext(locale, "Next"));
        match &status.content {
            Content::Text { text, .. } => {
                data["mode"] = json!("text");
                data["text"] = json!(text);
                data["color"] = json!(status.background.unwrap_or(BACKGROUNDS[0]));
            }
            Content::Image { media, caption, .. } | Content::Video { media, caption, .. } => {
                let clip = matches!(status.content, Content::Video { .. });
                data["mode"] = json!(if clip { "video" } else { "image" });
                data["text"] = json!(caption);
                if let Some(path) = media.path.as_ref().filter(|p| p.is_file()) {
                    data["path"] = json!(path.to_string_lossy());
                    if clip {
                        if app.video_status.as_deref() != Some(status.id.as_str()) {
                            app.actions.push(Action::PlayVideo {
                                message: status.id.clone(),
                                path: path.clone(),
                            });
                        }
                        app.video.saw(&status.id);
                        video = Some(status.id.clone());
                        data["play"] = json!(gettext(locale, "Play or pause the video"));
                        data["sound"] = json!(if app.video.muted() {
                            gettext(locale, "Unmute")
                        } else {
                            gettext(locale, "Mute")
                        });
                        data["speed"] = json!(crate::audio::speed_label(app.video.speed()));
                        let mut width = room;
                        if let Some(playing) = app.video.status(&status.id) {
                            data["time"] = json!(format!(
                                "{} / {}",
                                crate::util::duration(playing.position.as_secs() as u32),
                                crate::util::duration(playing.total.as_secs() as u32)
                            ));
                            if let Some([w, hp]) = playing.frame {
                                width = (h - 40.).max(0.) * w as f32 / hp.max(1) as f32;
                            }
                        }
                        data["controls"] = json!(controls_width(width, (room - 40.).max(0.)));
                    }
                } else {
                    let failed = media.path.is_some() || status.download_failed;
                    if !failed && clip {
                        app.actions.push(Action::FetchStatusVideo {
                            id: status.id.clone(),
                        });
                    }
                    data["message"] = json!(match (clip, failed) {
                        (true, true) => gettext(locale, "Could not download the video"),
                        (true, false) => gettext(locale, "Downloading the video…"),
                        (false, true) => gettext(locale, "Could not download the picture"),
                        (false, false) => gettext(locale, "Downloading the picture…"),
                    });
                    if failed {
                        data["retry"] = json!(gettext(locale, "Try again"));
                    }
                }
            }
            other => {
                data["mode"] = json!("summary");
                data["message"] = json!(other.summary_in(locale));
            }
        }
    } else {
        if app.status_viewer.is_some() {
            app.actions.push(Action::CloseStatusViewer);
        }
        data["mode"] = json!("empty");
        data["title"] = json!(gettext(locale, "Updates"));
        data["message"] = json!(gettext(
            locale,
            "Click a person to see their status. Updates disappear after 24 hours."
        ));
    }
    PANE.with_borrow_mut(|s| {
        s.token = token;
        s.pending = Some(data);
        s.video = video;
    });
}

pub fn sync(app: &App, host: WindowHost<'_>, popup: bool) {
    unsafe extern "C" {
        fn fs_status(
            view: *mut std::ffi::c_void,
            token: u64,
            data: *const u8,
            len: usize,
            frame: *const movie::Movie,
            notify: extern "C" fn(u64, i32, f64, *const u8, usize),
        );
    }
    let Some(view) = host.view() else { return };
    let (token, bytes, clip) = PANE.with_borrow_mut(|s| {
        if let Some(snapshot) = s.pending.take()
            && app.accounts.get(app.active).is_some()
            && app.page == crate::model::Page::Updates
            && !popup
            && !app.window_hidden
            && !app.media_overlay_up()
            && !app.dropping
            && !app.app_lock.is_locked()
            && app.dialog.is_none()
            && !app.call_screen_up()
            && s.owner
                .as_ref()
                .is_some_and(|w| w.same_target(&app.process_waker()))
            && s.token == identity(app, selection(app).map(|(run, i)| run[i]))
        {
            let clip = s.video.is_some() && s.video.as_deref() == app.video.message();
            (
                s.token,
                serde_json::to_vec(&snapshot).unwrap_or_default(),
                clip,
            )
        } else {
            *s = Pane::default();
            (0, Vec::new(), false)
        }
    });
    let frame = clip.then(|| movie::frame(app));
    // SAFETY: AppKit consumes these borrowed bytes and movie pointers before returning.
    unsafe {
        fs_status(
            view,
            token,
            bytes.as_ptr(),
            bytes.len(),
            frame.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
            notify,
        )
    }
}

#[cfg(test)]
pub(crate) fn snapshot() -> Value {
    PANE.with_borrow(|s| s.pending.clone().expect("Updates snapshot"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tall_clip_keeps_room_for_its_controls() {
        assert_eq!(controls_width(135., 360.), 240.);
        assert_eq!(controls_width(60., 180.), 180.);
        assert_eq!(controls_width(320., 360.), 320.);
    }
    use super::*;

    #[test]
    fn native_composer_tracks_the_current_draft_and_posts_only_once() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.status_composing = true;
        let draw = |app: &mut App| show(app, [0., 0., 680., 540.], 1., |_| {});
        draw(&mut app);
        let token = identity(&app, None);
        let text = "  Launch day 🚀  ";
        notify(token, 4, 0., text.as_ptr(), text.len());
        notify(token, 5, BACKGROUNDS[3] as f64, std::ptr::null(), 0);
        notify(token, 8, 0., text.as_ptr(), text.len());
        notify(token, 8, 0., text.as_ptr(), text.len());
        draw(&mut app);
        assert_eq!(app.status_text, text);
        assert_eq!(app.status_background, BACKGROUNDS[3]);
        assert_eq!(app.actions.iter().filter(|a| matches!(a, Action::PostStatusText{text:body,background} if body == text.trim() && *background == BACKGROUNDS[3])).count(),1);
        app.actions.clear();
        notify(token, 8, 0., text.as_ptr(), text.len());
        app.status_pick_token += 1;
        draw(&mut app);
        assert!(
            app.actions.is_empty(),
            "an old callback must not post a new draft"
        );
    }

    fn status(id: &str, sender: &str, timestamp: i64, viewed: bool) -> StatusUpdate {
        StatusUpdate {
            id: id.into(),
            sender: sender.into(),
            sender_name: None,
            timestamp,
            from_me: sender == "me@s.whatsapp.net",
            content: Content::text(format!("post {id}")),
            background: None,
            viewed,
            download_failed: false,
        }
    }

    #[test]
    fn groups_put_ours_first_and_play_oldest_first() {
        let now = crate::util::now();
        let statuses = vec![
            status("a-new", "ada@s.whatsapp.net", now - 100, false),
            status("mine", "me@s.whatsapp.net", now - 300, true),
            status("a-old", "ada@s.whatsapp.net", now - 200, true),
            status("b", "bob@s.whatsapp.net", now - 50, false),
        ];
        let groups = grouped(&statuses);
        assert_eq!(
            groups
                .iter()
                .map(|group| group.sender.as_str())
                .collect::<Vec<_>>(),
            [
                "me@s.whatsapp.net",
                "bob@s.whatsapp.net",
                "ada@s.whatsapp.net"
            ]
        );
        let ada = groups.last().unwrap();
        assert_eq!(
            ada.statuses
                .iter()
                .map(|status| status.id.as_str())
                .collect::<Vec<_>>(),
            ["a-old", "a-new"]
        );
        assert_eq!(ada.unseen(), 1);
        assert_eq!(ada.latest(), now - 100);
    }

    #[test]
    fn groups_drop_posts_past_their_24_hours() {
        let now = crate::util::now();
        let statuses = vec![
            status("fresh", "ada@s.whatsapp.net", now - 60, false),
            status(
                "expired",
                "bob@s.whatsapp.net",
                now - STATUS_LIFE_SECS - 1,
                false,
            ),
        ];
        let groups = grouped(&statuses);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].statuses[0].id, "fresh");
    }
}
