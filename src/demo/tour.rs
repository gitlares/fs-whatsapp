//! Offline tours use the same action queue the native window drains.

mod calls;
mod feeds;
pub(super) mod media;
mod session;
mod whats_new;
mod whats_new_21;

pub use session::respond;

use crate::{
    app::App,
    model::{Action, Content, Dialog, Page, PickerTab},
    settings::ThemeChoice,
};
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};

const PHOTO_CAPTION: &str = "Launch day ⚡";
/// Length of the launch tour, excluding its optional start delay.
pub const DURATION: Duration = Duration::from_secs(41);

/// Which scripted tour to play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Script {
    /// The 41-second launch tour: search, replies, GIFs, stickers, themes.
    #[default]
    Launch,
    /// What FS Whats 0.16 added, about 90 seconds.
    WhatsNew,
    /// A one-to-one video call, a voice call answered, and a group's video
    /// call, about 40 seconds.
    Calls,
    /// What FS Whats 0.21 added, about 45 seconds.
    WhatsNew21,
}

impl Script {
    /// Names accepted by `--demo-tour-script`.
    pub const NAMES: [&str; 4] = ["launch", "whats-new", "calls", "whats-new-21"];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "launch" => Some(Self::Launch),
            "whats-new" => Some(Self::WhatsNew),
            "calls" => Some(Self::Calls),
            "whats-new-21" => Some(Self::WhatsNew21),
            _ => None,
        }
    }

    /// Length of the tour, excluding its optional start delay.
    pub fn duration(self) -> Duration {
        match self {
            Self::Launch => DURATION,
            Self::WhatsNew => whats_new::DURATION,
            Self::Calls => calls::DURATION,
            Self::WhatsNew21 => whats_new_21::DURATION,
        }
    }

    /// Sets up the opening shot. Call only on an app populated with demo data.
    pub fn prepare(self, app: &mut App) {
        match self {
            Self::Launch => prepare(app),
            Self::WhatsNew => whats_new::prepare(app),
            Self::Calls => calls::prepare(app),
            Self::WhatsNew21 => whats_new_21::prepare(app),
        }
    }

    fn cues(self) -> Vec<Cue> {
        match self {
            Self::Launch => script(),
            Self::WhatsNew => whats_new::script(),
            Self::Calls => calls::script(),
            Self::WhatsNew21 => whats_new_21::script(),
        }
    }
}

/// Sets up the launch tour's opening shot. Call only on an app populated
/// with demo data.
pub fn prepare(app: &mut App) {
    common_setup(app);
    super::apply_flags(app, Some("voice"));
    show_photos(app, super::stock::LAUNCH, PHOTO_CAPTION);
    if let Some(quote) = app
        .conversations
        .get_mut(super::SAMPLES[0].id)
        .and_then(|chat| chat.message_mut("ada-reply"))
        .and_then(|row| row.quoted.as_mut())
    {
        quote.summary = "Voice message (0:06)".into();
    }
    // Keep the launch footage focused on this app.
    if let Some(row) = app
        .conversations
        .get_mut(super::SAMPLES[0].id)
        .and_then(|chat| chat.message_mut("ada-link"))
    {
        row.content =
            Content::text("The desktop app is ready! https://github.com/gitlares/fs-whatsapp");
        row.thumbnail = None;
        let summary = row.summary();
        if let Some(last) = app.chats.first_mut().and_then(|chat| chat.last.as_mut()) {
            last.full = summary.clone();
            last.summary = summary;
        }
    }
}

/// The state every tour opens from: offline, dark, the first chat open, and
/// local stickers and GIFs in place of downloads.
fn common_setup(app: &mut App) {
    assert!(app.backend.is_offline(), "a tour requires an offline app");
    // `FS_WHATS_DEMO_FONT=inter` draws the tour in the bundled Inter, the same
    // on every machine, instead of the platform's font.
    if std::env::var("FS_WHATS_DEMO_FONT").is_ok_and(|font| font.eq_ignore_ascii_case("inter")) {
        app.settings.font = crate::settings::FontChoice::Inter;
    }
    app.settings.theme = ThemeChoice::Dark;
    app.settings.keep_running_in_background = false;
    app.page = Page::Chats;
    app.dialog = None;
    app.picker = None;
    app.search.clear();
    app.search_hits.clear();
    app.composer.clear();
    app.drafts.clear();
    app.reply_to = None;
    app.typing.clear();
    app.actions.clear();
    app.open_chat = Some(super::SAMPLES[0].id.to_owned());
    app.scroll_to_bottom = true;
    app.scroll_anchor = None;
    app.focus_composer = false;
    app.show_archived = false;
    app.backend.record_demo_commands();
    media::populate(app).expect("bundled demo media");
    let saved_sticker = app.stickers_saved.first().cloned();
    if let Some(row) = app
        .conversations
        .get_mut(super::SAMPLES[0].id)
        .and_then(|chat| chat.message_mut("ada-sticker"))
        && let Content::Sticker {
            media, animated, ..
        } = &mut row.content
    {
        media.path = saved_sticker;
        *animated = false;
    }
}

/// Shows fully loaded photos, `photo` with `caption` as Ada's, instead of
/// the deliberately blurry download previews used by the screenshot fixtures.
fn show_photos(app: &mut App, photo: super::stock::Photo, caption: &str) {
    let dir = app.dirs.media_cache_dir();
    for (chat, id, photo, caption) in [
        (super::SAMPLES[0].id, "ada-photo", photo, caption),
        (
            super::SAMPLES[1].id,
            "group-photo",
            super::stock::VENUE,
            "Tonight's meetup, doors at 18:30",
        ),
    ] {
        if let Some(row) = app
            .conversations
            .get_mut(chat)
            .and_then(|chat| chat.message_mut(id))
            && let Content::Image {
                media,
                caption: text,
                ..
            } = &mut row.content
        {
            media.path = Some(super::stock::save_photo(&dir, photo));
            media.width = Some(photo.width);
            media.height = Some(photo.height);
            row.thumbnail = Some(super::stock::thumbnail(photo));
            *text = Some(caption.to_owned());
        }
    }
}

type Cue = (f32, &'static str, fn(&mut App));

fn open(app: &mut App, index: usize) {
    app.actions
        .push(Action::OpenChat(super::SAMPLES[index].id.into()));
}

fn send(app: &mut App) {
    let Some(chat) = app.open_chat.clone() else {
        return;
    };
    let text = std::mem::take(&mut app.composer);
    let quoting = app.reply_to.take();
    app.actions.push(Action::SendText {
        chat,
        text,
        quoting,
    });
}

fn script() -> Vec<Cue> {
    vec![
        (1.0, "Search chats", |app| {
            app.actions.push(Action::FocusSearch)
        }),
        (1.6, "Search Rust", |app| {
            app.actions.push(Action::Search("Rust".into()))
        }),
        (2.8, "Open group", |app| open(app, 1)),
        (3.6, "Earlier messages", |app| {
            app.actions.push(Action::ScrollTo("group-photo".into()))
        }),
        (5.0, "Open Ada", |app| open(app, 0)),
        (6.0, "Quote", |app| {
            app.actions.push(Action::Reply("ada-voice".into()))
        }),
        (7.1, "Draft", |app| {
            app.composer = "See you tonight! :smile".into();
            app.emoji_start = app.composer.find(':');
        }),
        (8.1, "Complete emoji", |app| {
            if let Some(start) = app.emoji_start {
                app.actions.push(Action::InsertEmojiCompletion {
                    emoji: "😄".into(),
                    start,
                    end: app.composer.len(),
                });
            }
        }),
        (8.7, "Send reply", send),
        (9.8, "Emoji picker", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Emoji))
        }),
        (10.9, "GIFs", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Gifs))
        }),
        (12.1, "Find a GIF", |app| {
            app.picker_search = "party".into();
            app.actions.push(Action::SearchGifs("party".into()));
        }),
        (13.8, "Close picker", |app| {
            app.actions.push(Action::ClosePicker)
        }),
        (16.3, "Open picker", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Emoji))
        }),
        (17.4, "Stickers", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Stickers))
        }),
        (18.5, "Send sticker", |app| {
            if let Some(path) = app.stickers_saved.first().cloned() {
                app.actions.push(Action::SendSticker(path));
            }
        }),
        (19.4, "Close picker", |app| {
            app.actions.push(Action::ClosePicker)
        }),
        (20.2, "Open Rust Berlin", |app| open(app, 1)),
        (20.8, "Mention", |app| {
            app.composer = "@mi".into();
            app.mention_start = Some(0);
        }),
        (21.6, "Complete mention", |app| {
            app.actions.push(Action::InsertMention {
                id: "491702222222@s.whatsapp.net".into(),
                name: "Mira".into(),
                start: 0,
                end: 3,
            })
        }),
        (22.0, "Group draft", |app| {
            app.composer.push_str("see you in the front row!")
        }),
        (23.0, "Send", send),
        (24.5, "Group info", |app| {
            app.actions
                .push(Action::OpenInfo(super::SAMPLES[1].id.into()))
        }),
        (27.0, "Close group info", |app| {
            app.actions.push(Action::CloseInfo)
        }),
        (28.0, "Shortcuts", |app| {
            app.actions.push(Action::ShowDialog(Dialog::Shortcuts))
        }),
        (30.5, "Close shortcuts", |app| {
            app.actions.push(Action::CloseDialog)
        }),
        (31.5, "Settings", |app| {
            app.actions.push(Action::Open(Page::Settings))
        }),
        (33.0, "Light", |app| {
            app.actions.push(Action::SetTheme(ThemeChoice::Light))
        }),
        (35.0, "Chats", |app| {
            app.actions.push(Action::Open(Page::Chats))
        }),
        (36.0, "Ada", |app| open(app, 0)),
        (37.5, "Settings", |app| {
            app.actions.push(Action::Open(Page::Settings))
        }),
        (38.85, "Dark", |app| {
            app.actions.push(Action::SetTheme(ThemeChoice::Dark))
        }),
        (39.2, "Chats", |app| {
            app.actions.push(Action::Open(Page::Chats))
        }),
    ]
}

pub struct Capture {
    pub dir: PathBuf,
    pub fps: u32,
}

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static START: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn waiting() -> bool {
    ARMED.get()
}
pub(crate) fn start() {
    if ARMED.take() {
        START.set(true);
    }
}

pub struct Tour {
    script: Script,
    delay: Option<Duration>,
    began: Option<Instant>,
    cues: Vec<Cue>,
    next: usize,
    finished: bool,
    trace_path: Option<PathBuf>,
    capture: Option<Capture>,
    frame: u64,
    capture_ready: bool,
    feeds: feeds::Feeds,
}

impl Drop for Tour {
    fn drop(&mut self) {
        ARMED.set(false);
        START.set(false);
    }
}

impl Tour {
    pub fn scripted(
        script: Script,
        delay: Option<Duration>,
        trace_path: Option<PathBuf>,
        capture: Option<Capture>,
    ) -> Self {
        let mut finished = false;
        let delay = if let Some(capture) = capture.as_ref() {
            if let Err(error) = std::fs::create_dir_all(&capture.dir) {
                log::error!("Could not create tour capture directory: {error}");
                finished = true;
            }
            Some(delay.unwrap_or(Duration::from_millis(500)))
        } else {
            delay
        };
        ARMED.set(capture.is_none());
        START.set(false);
        Self {
            script,
            delay,
            began: None,
            cues: script.cues(),
            next: 0,
            finished,
            trace_path,
            capture,
            frame: 0,
            capture_ready: false,
            feeds: feeds::Feeds::from_env(),
        }
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Before the native frame. An idle tour does not keep the window awake.
    pub fn drive(&mut self, app: &mut App) {
        assert!(app.backend.is_offline(), "a tour requires an offline app");
        let now = Instant::now();
        if START.take() {
            super::populate(app);
            self.script.prepare(app);
            self.began = Some(now);
            self.next = 0;
            self.finished = false;
        }
        if self.finished {
            return;
        }
        if self.began.is_none() {
            self.began = self.delay.take().and_then(|d| now.checked_add(d));
        }
        let Some(began) = self.began else {
            return;
        };
        if now < began {
            app.process_waker().wake_after(began - now);
            return;
        }
        ARMED.set(false);
        let at = if let Some(capture) = &self.capture {
            self.frame as f32 / capture.fps.max(1) as f32
        } else {
            now.duration_since(began).as_secs_f32()
        };
        self.advance(app, at);
        if self.finished {
            return;
        }
        self.capture_ready = self.capturing();
        let delay = if self.capturing() {
            Duration::ZERO
        } else if self.script == Script::Calls
            && app
                .call
                .as_ref()
                .is_some_and(|call| call.video && call.phase.is_live())
        {
            Duration::from_millis(33)
        } else {
            Duration::from_secs_f32(
                (self
                    .cues
                    .get(self.next)
                    .map(|cue| cue.0)
                    .unwrap_or(self.script.duration().as_secs_f32())
                    - at)
                    .max(0.0),
            )
        };
        app.process_waker().wake_after(delay);
    }

    fn advance(&mut self, app: &mut App, at: f32) {
        while let Some(&(when, _, run)) = self.cues.get(self.next) {
            if when > at {
                break;
            }
            run(app);
            self.next += 1;
        }
        if self.script == Script::Calls {
            self.feeds.show(app, at);
        }
        if at >= self.script.duration().as_secs_f32() {
            self.finished = true;
            ARMED.set(!self.capturing());
            if let Some(path) = &self.trace_path {
                let events: Vec<_> = self.cues[..self.next]
                    .iter()
                    .map(
                        |(at, label, _)| serde_json::json!({"at":at,"kind":"action","label":label}),
                    )
                    .collect();
                let trace = serde_json::json!({"duration":self.script.duration().as_secs(),"events":events,"complete":self.next==self.cues.len()});
                if let Err(e) = std::fs::write(path, trace.to_string()) {
                    log::error!("Could not save tour trace: {e}");
                }
            }
        }
    }

    /// After rendering. The window owner saves its actual composed image,
    /// including AppKit subviews, before advancing the recording clock.
    pub fn observe(&mut self, app: &mut App) -> Option<PathBuf> {
        session::respond(app);
        if !std::mem::take(&mut self.capture_ready) {
            return None;
        }
        let path = self
            .capture
            .as_ref()?
            .dir
            .join(format!("frame-{:05}.png", self.frame));
        self.frame += 1;
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_times_are_ordered_and_reachable() {
        for name in Script::NAMES {
            let script = Script::from_name(name).unwrap();
            let cues = script.cues();
            assert!(!cues.is_empty());
            assert!(cues.windows(2).all(|w| w[0].0 < w[1].0), "{name}");
            assert!(
                cues.iter()
                    .all(|(at, _, _)| (0.0..script.duration().as_secs_f32()).contains(at))
            );
        }
    }

    #[test]
    fn a_manual_tour_sleeps_until_space_and_rearms_at_end() {
        let mut app = super::super::tests::app();
        let mut tour = Tour::scripted(Script::Launch, None, None, None);
        tour.drive(&mut app);
        assert!(waiting() && tour.began.is_none());
        start();
        tour.drive(&mut app);
        assert!(!waiting() && tour.began.is_some());
        tour.advance(&mut app, 1.1);
        assert_eq!(tour.next, 1);
        tour.advance(&mut app, DURATION.as_secs_f32());
        assert!(tour.finished() && waiting());
        drop(tour);
        assert!(!waiting());
    }

    #[test]
    fn launch_tour_dispatches_emoji_quotes_stickers_and_mentions_offline() {
        let mut app = super::super::tests::app();
        Script::Launch.prepare(&mut app);
        let host = crate::app::NativeHost::default();
        let mut tour = Tour::scripted(Script::Launch, None, None, None);
        let ada = super::super::SAMPLES[0].id;
        let group = super::super::SAMPLES[1].id;
        let before = app.conversations[ada].messages.len();
        while let Some(&(at, _, _)) = tour.cues.get(tour.next) {
            if at > 23.0 {
                break;
            }
            tour.advance(&mut app, at);
            app.apply_actions(&host);
            respond(&mut app);
        }
        let rows = &app.conversations[ada].messages[before..];
        assert_eq!(rows[0].quoted.as_ref().unwrap().id, "ada-voice");
        assert_eq!(rows[0].summary(), "See you tonight! 😄");
        assert!(matches!(
            rows.last().unwrap().content,
            Content::Sticker { .. }
        ));
        let last = app.conversations[group].messages.last().unwrap();
        assert!(
            last.mentions
                .iter()
                .any(|mention| mention.id == "491702222222@s.whatsapp.net")
        );
    }

    #[test]
    fn capture_only_advances_on_observed_frames() {
        let mut app = super::super::tests::app();
        let root = tempfile::tempdir().unwrap();
        let capture = Capture {
            dir: root.path().to_owned(),
            fps: 30,
        };
        let mut tour = Tour::scripted(Script::Launch, Some(Duration::ZERO), None, Some(capture));
        assert!(!waiting());
        assert!(tour.observe(&mut app).is_none());
        for i in 0..2 {
            tour.drive(&mut app);
            assert_eq!(
                tour.observe(&mut app),
                Some(root.path().join(format!("frame-{i:05}.png")))
            );
            assert!(tour.observe(&mut app).is_none());
        }
    }
}
