//! Search, shared media, stickers, message info, filters and settings.
use super::{Cue, open};
use crate::{
    app::App,
    model::Action,
    model::{Content, StickerShelf},
};
use std::time::Duration;

/// Length of the tour, excluding its optional start delay.
pub const DURATION: Duration = Duration::from_secs(86);

/// Messages the script points at, filed in Grace Hopper's chat.
pub(super) const VIDEO: &str = "tour-video";
pub(super) const NOTE: &str = "tour-note";

/// Sets up the opening shot: Ada's chat in the dark theme, in English, with
/// labels, stickers, and two videos in Grace Hopper's chat.
pub fn prepare(app: &mut App) {
    super::common_setup(app);
    // The tour opens Rust Berlin at its newest messages, not at the sample's
    // unread mention.
    for chat in &mut app.chats {
        chat.unread_mention = None;
    }
    app.settings.interface_language = Some(crate::i18n::Locale::English);
    app.locale = crate::i18n::Locale::English;
    super::show_photos(
        app,
        super::super::stock::ENGINE,
        "The difference engine, finally assembled",
    );
    super::super::labels_sample(app);
    // The chat open while the Work chip is clicked does not wear it: its
    // header would paint a second "Work" for the cursor to find.
    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.name == "Rust Berlin") {
        chat.labels.clear();
    }
    app.label_filter = None;
    app.chat_filter = crate::model::ChatFilter::All;
    for (name, unread) in [("Section 8 Berlin", 3), ("Family", 5)] {
        if let Some(chat) = app.chats.iter_mut().find(|chat| chat.name == name) {
            chat.unread = unread;
        }
    }
    super::super::sticker_sample(app, StickerShelf::Recent, "");
    app.picker = None;
    app.message_receipts = None;
    app.receipts_watch = None;
    app.recording = None;
    app.selection = None;
    app.chat_search_open = false;
    app.chat_search.clear();
    app.chat_search_hits.clear();
    app.chat_search_day = None;
    app.chat_search_calendar = false;
    videos(app);
    // The tour makes no sound.
    app.video.silence();
}

/// A video from Grace and a round video message of our own, both downloaded.
fn videos(app: &mut App) {
    let grace = super::super::SAMPLES[2].id;
    let dir = app.dirs.media_cache_dir();
    let stock = super::super::stock::save(&dir, "tour-video.mp4", super::super::stock::VIDEO);
    let round = super::super::stock::save(&dir, "tour-note.mp4", super::super::stock::NOTE);
    let clip = |note: bool| {
        let (bytes, side, file) = if note {
            (super::super::stock::NOTE, (360, 360), &round)
        } else {
            (super::super::stock::VIDEO, (640, 360), &stock)
        };
        let mut media =
            super::super::media("video/mp4", bytes.len() as u64, Some(side.0), Some(side.1));
        media.path = Some(file.clone());
        Content::Video {
            caption: (!note).then(|| "Liftoff, from the press site".to_owned()),
            media,
            seconds: Some(super::super::stock::CLIP_SECONDS),
            gif: false,
            note,
        }
    };
    // The clip's own picture as the poster, not a blurry placeholder.
    let poster = |path: &std::path::Path| {
        crate::animation::video_frame(path, 12).and_then(|frame| {
            let [width, height] = frame.size;
            let rgb: Vec<u8> = frame
                .pixels()
                .iter()
                .flat_map(|&[r, g, b, _]| [r, g, b])
                .collect();
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
                .encode(
                    &rgb,
                    width as u32,
                    height as u32,
                    image::ExtendedColorType::Rgb8,
                )
                .ok()?;
            Some(jpeg)
        })
    };
    let Some(conversation) = app.conversations.get_mut(grace) else {
        return;
    };
    let last = conversation
        .messages
        .last()
        .map_or_else(crate::util::now, |row| row.timestamp);
    for (index, (id, from_me, note)) in [(VIDEO, false, false), (NOTE, true, true)]
        .into_iter()
        .enumerate()
    {
        let mut row = super::super::message(
            grace,
            id,
            from_me,
            last + 60 * (index as i64 + 1),
            clip(note),
        );
        row.thumbnail = Some(
            poster(if note { &round } else { &stock })
                .unwrap_or_else(|| super::super::stock::thumbnail(super::super::stock::LAUNCH)),
        );
        conversation.messages.push(row);
    }
    if let Some(row) = conversation.messages.last().cloned()
        && let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == grace)
    {
        chat.last_activity = row.timestamp;
        chat.last = Some(crate::model::LastMessage {
            labelled: row.content.labelled(),
            from_me: row.from_me,
            sender: row.sender.clone(),
            sender_name: row.sender_name.clone(),
            summary: row.summary(),
            full: row.content.full_summary(),
            status: row.status,
        });
    }
}

pub(super) fn script() -> Vec<Cue> {
    use super::super::SAMPLES;
    use crate::model::{ChatFilter, Dialog, Page, PickerTab};
    vec![
        (1.0, "Create poll", |app| {
            app.actions
                .push(Action::ShowDialog(Dialog::CreatePoll(SAMPLES[0].id.into())))
        }),
        (3.5, "Close poll", |app| {
            app.actions.push(Action::CloseDialog)
        }),
        (5.0, "Search", |app| {
            app.actions.push(Action::OpenChatSearch)
        }),
        (6.0, "Find engine", |app| {
            app.actions.push(Action::ChatSearch("engine".into()))
        }),
        (8.0, "Calendar", |app| app.chat_search_calendar = true),
        (9.5, "Choose day", |app| {
            app.chat_search_calendar = false;
            let day = app
                .chat_search_hits
                .last()
                .and_then(|hit| crate::util::day_key(hit.timestamp));
            app.actions.push(Action::SetChatSearchDay(day));
        }),
        (11.0, "Open hit", |app| {
            if let Some(hit) = app.chat_search_hits.last() {
                app.actions.push(Action::OpenMessage {
                    chat: SAMPLES[0].id.into(),
                    message: hit.id.clone(),
                });
            }
        }),
        (13.0, "Close search", |app| {
            app.actions.push(Action::CloseChatSearch)
        }),
        (14.5, "Photo", |app| {
            let chat = SAMPLES[0].id;
            if let Some(path) = app
                .media_of(chat, "ada-photo")
                .and_then(|media| media.path.clone())
            {
                app.actions.push(Action::PreviewImage {
                    path,
                    chat: chat.into(),
                    message: "ada-photo".into(),
                    card: None,
                });
            }
        }),
        (16.0, "Zoom in", |app| app.actions.push(Action::ZoomImageIn)),
        (17.5, "Fit", |app| app.actions.push(Action::FitImage)),
        (19.0, "Close", |app| {
            app.actions.push(Action::CloseImagePreview)
        }),
        (20.0, "Grace", |app| open(app, 2)),
        (21.0, "Play video", |app| {
            app.actions.push(Action::PlayVideo {
                message: VIDEO.into(),
                path: app.dirs.media_cache_dir().join("tour-video.mp4"),
            })
        }),
        (24.0, "Video note", |app| {
            app.actions.push(Action::PlayVideo {
                message: NOTE.into(),
                path: app.dirs.media_cache_dir().join("tour-note.mp4"),
            })
        }),
        (27.0, "Stickers", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Stickers))
        }),
        (28.5, "Favorites", |app| {
            app.actions
                .push(Action::SelectStickerShelf(StickerShelf::Favorites))
        }),
        (30.0, "Received", |app| {
            app.actions
                .push(Action::SelectStickerShelf(StickerShelf::Received))
        }),
        (31.5, "Search stickers", |app| {
            app.picker_search = "duck".into()
        }),
        (33.5, "Close stickers", |app| {
            app.actions.push(Action::ClosePicker)
        }),
        (35.0, "Rust Berlin", |app| open(app, 1)),
        (37.0, "Message info", |app| {
            app.actions.push(Action::ShowDialog(Dialog::MessageInfo {
                chat: SAMPLES[1].id.into(),
                message: "group-poll".into(),
            }))
        }),
        (40.0, "Close info", |app| {
            app.actions.push(Action::CloseDialog)
        }),
        (41.0, "Favorites", |app| {
            app.actions
                .push(Action::SetChatFilter(ChatFilter::Favorites))
        }),
        (43.0, "Work", |app| {
            app.actions
                .push(Action::SelectLabel(Some("label-work".into())))
        }),
        (45.0, "All", |app| {
            app.actions.push(Action::SetChatFilter(ChatFilter::All))
        }),
        (47.0, "Record voice note", |app| {
            app.actions.push(Action::StartRecording)
        }),
        (51.0, "Send voice note", |app| {
            app.actions.push(Action::SendRecording)
        }),
        (53.0, "Playback speed", |app| {
            app.actions.push(Action::SetVoiceSpeed(1.75))
        }),
        (56.0, "Select", |app| {
            app.actions
                .push(Action::SelectMessage("group-reply".into()))
        }),
        (58.0, "Select range", |app| {
            app.actions.push(Action::SelectRange("group-poll".into()))
        }),
        (61.0, "Forward", |app| {
            app.actions.push(Action::ShowDialog(Dialog::Forward {
                chat: SAMPLES[1].id.into(),
                messages: vec!["group-reply".into(), "group-poll".into()],
            }))
        }),
        (64.0, "Close forward", |app| {
            app.actions.push(Action::CloseDialog)
        }),
        (65.0, "Cancel selection", |app| {
            app.actions.push(Action::CancelSelection)
        }),
        (67.0, "Settings", |app| {
            app.actions.push(Action::Open(Page::Settings))
        }),
        (69.0, "Focus settings search", |app| {
            app.actions.push(Action::FocusSettingsSearch)
        }),
        (71.0, "Privacy", |app| {
            app.actions.push(Action::SearchSettings("privacy".into()))
        }),
        (75.0, "Clear search", |app| {
            app.actions.push(Action::SearchSettings(String::new()))
        }),
        (78.0, "Light", |app| {
            app.actions
                .push(Action::SetTheme(crate::settings::ThemeChoice::Light))
        }),
        (81.0, "Chats", |app| {
            app.actions.push(Action::Open(Page::Chats))
        }),
        (83.0, "Ada", |app| open(app, 0)),
    ]
}
