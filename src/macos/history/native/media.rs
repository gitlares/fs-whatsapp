//! The window borrows compressed previews only for fs_history. Playback and
//! download decisions stay with the current account's Rust model.
use super::{App, FfiStr, Row, history_rows};
use crate::model::{Action, Content, MediaState, Message};
use crate::util::{bytes, duration};

#[repr(C)]
pub(super) struct FfiMedia {
    kind: u8,
    state: u8,
    width: u32,
    height: u32,
    title: FfiStr,
    detail: FfiStr,
    path: FfiStr,
    domain: FfiStr,
    data: *const u8,
    len: usize,
    auxiliary: u8,
    clip: FfiStr,
}

fn download_state(media: Option<&crate::model::Media>) -> u8 {
    match media {
        None => 0,
        Some(m) if m.path.is_some() => 0,
        Some(m) => match m.state {
            MediaState::Idle => 1,
            MediaState::Downloading => 2,
            MediaState::Failed(_) => 3,
        },
    }
}

impl FfiMedia {
    pub(super) fn slide(card: &crate::model::InteractiveCard) -> Self {
        let media = card.image.as_ref();
        let path = media.and_then(|m| m.path.as_deref());
        let data = card
            .thumbnail
            .as_deref()
            .filter(|v| path.is_none() && v.len() <= 64 * 1024)
            .unwrap_or_default();
        Self {
            kind: u8::from(media.is_some()),
            state: download_state(media),
            width: 0,
            height: 0,
            title: FfiStr::EMPTY,
            detail: FfiStr::EMPTY,
            domain: FfiStr::EMPTY,
            clip: FfiStr::EMPTY,
            path: path
                .and_then(|p| p.to_str())
                .map_or(FfiStr::EMPTY, FfiStr::of),
            data: data.as_ptr(),
            len: data.len(),
            auxiliary: 0,
        }
    }
}

pub(super) struct Card<'a> {
    message: &'a Message,
    kind: u8,
    title: &'a str,
    detail: String,
}

impl<'a> Card<'a> {
    pub(super) fn new(message: &'a Message) -> Option<Self> {
        let (kind, title, detail) = match &message.content {
            Content::Location { .. } | Content::LiveLocation { .. } => (9, "", String::new()),
            Content::Image { media, .. } => (1, "", bytes(media.size)),
            Content::Interactive {
                card: Some(card), ..
            } => (1, "", bytes(card.image.as_ref()?.size)),
            Content::Sticker { media, .. } => (6, "", bytes(media.size)),
            Content::Video {
                note: true,
                seconds,
                media,
                ..
            } => (8, "", seconds.map_or_else(|| bytes(media.size), duration)),
            Content::Video {
                gif: true, media, ..
            } => (
                7,
                "",
                if media.path.is_some() {
                    "GIF".into()
                } else {
                    bytes(media.size)
                },
            ),
            Content::Video { seconds, media, .. } => {
                (2, "", seconds.map_or_else(|| bytes(media.size), duration))
            }
            Content::Document {
                file_name,
                pages,
                media,
                ..
            } => {
                let size = bytes(media.size);
                (
                    3,
                    file_name.as_str(),
                    match pages {
                        Some(n) => format!("{n} · {size}"),
                        None => size,
                    },
                )
            }
            Content::Audio { seconds, .. } => (4, "", seconds.map(duration).unwrap_or_default()),
            Content::Text {
                preview: Some(p), ..
            } => (
                5,
                p.title.as_deref().unwrap_or(&p.url),
                p.description.clone().unwrap_or_default(),
            ),
            _ => return None,
        };
        Some(Self {
            message,
            kind,
            title,
            detail,
        })
    }

    pub(super) fn ffi(&self) -> FfiMedia {
        let media = self.message.content.media();
        let path = media.and_then(|m| m.path.as_deref());
        let state = download_state(media);
        let data: &[u8] = match &self.message.content {
            Content::Audio { waveform, .. } => waveform,
            Content::Image { .. } | Content::Interactive { .. } | Content::Sticker { .. }
                if path.is_some() =>
            {
                &[]
            }
            _ => match &self.message.content {
                Content::Interactive {
                    card: Some(card), ..
                } => card
                    .thumbnail
                    .as_deref()
                    .or(self.message.thumbnail.as_deref()),
                _ => self.message.thumbnail.as_deref(),
            }
            .filter(|v| v.len() <= 64 * 1024)
            .unwrap_or_default(),
        };
        let extra = match &self.message.content {
            Content::Image { motion, .. } => motion.as_ref(),
            Content::Sticker { audio, .. } => audio.as_ref(),
            _ => None,
        };
        FfiMedia {
            auxiliary: extra.map_or(0, |m| match m.state {
                _ if m.path.is_some() => 4,
                MediaState::Idle => 1,
                MediaState::Downloading => 2,
                MediaState::Failed(_) => 3,
            }),
            clip: extra
                .filter(|_| self.kind == 1)
                .and_then(|m| m.path.as_deref()?.to_str())
                .map_or(FfiStr::EMPTY, FfiStr::of),
            kind: self.kind,
            state,
            width: media.and_then(|m| m.width).unwrap_or_default(),
            height: media.and_then(|m| m.height).unwrap_or_default(),
            domain: match &self.message.content {
                Content::Text {
                    preview: Some(p), ..
                } => {
                    let host = p
                        .url
                        .split_once("://")
                        .map_or(p.url.as_str(), |(_, rest)| rest)
                        .split(['/', '?', '#'])
                        .next()
                        .unwrap_or_default();
                    FfiStr::of(host.rsplit('@').next().unwrap_or_default())
                }
                _ => FfiStr::EMPTY,
            },
            title: FfiStr::of(self.title),
            detail: FfiStr::of(&self.detail),
            path: path
                .filter(|_| matches!(self.kind, 1 | 6 | 7))
                .and_then(|p| p.to_str())
                .map_or(FfiStr::EMPTY, FfiStr::of),
            data: data.as_ptr(),
            len: data.len(),
        }
    }
}

pub(super) fn menu(
    entries: &mut super::MenuEntries,
    message: &Message,
    chat: &str,
    locale: crate::i18n::Locale,
) {
    let Some(media) = message.content.media() else {
        return;
    };
    let mut add = |label, action| {
        entries.push((
            crate::i18n::gettext(locale, label).into_owned(),
            Some(action),
        ))
    };
    if !matches!(message.content, Content::Interactive { .. }) {
        add(
            match message.content {
                Content::Image { .. } => "Copy image",
                Content::Video { .. } => "Copy video",
                _ => "Copy file",
            },
            Action::CopyAttachment {
                chat: chat.into(),
                message: message.id.clone(),
            },
        );
    }
    let Some(path) = &media.path else {
        if !matches!(media.state, MediaState::Downloading) {
            add(
                "Download",
                Action::Download {
                    manual: true,
                    card: None,
                    chat: chat.into(),
                    message: message.id.clone(),
                },
            );
        }
        return;
    };
    if let Some(file) = crate::ui::conversation::viewer_file(message) {
        add(
            "Open in the viewer",
            Action::PreviewImage {
                chat: chat.into(),
                message: message.id.clone(),
                path: file.to_owned(),
                card: None,
            },
        );
    }
    let open = if matches!(message.content, Content::Video { .. }) {
        "Open in system player"
    } else {
        "Open file"
    };
    add(open, Action::OpenFile(path.clone()));
    if matches!(message.content, Content::Interactive { .. }) {
        add("Copy image", Action::CopyImage(path.clone()));
    }
    add(
        "Save as…",
        Action::SaveAttachmentAs {
            path: path.clone(),
            name: crate::ui::conversation::attachment_name(&message.content, path),
        },
    );
    add(
        "Show in folder",
        Action::ShowFileInFolder {
            chat: chat.into(),
            message: message.id.clone(),
            path: path.clone(),
        },
    );
}

pub(super) fn handle(app: &mut App, chat: &str, row: &Row, kind: i32) {
    let Some(message) = app.conversations.get(chat).and_then(|c| c.message(&row.id)) else {
        return;
    };
    if row.media.is_none() || row.media != history_rows::media_revision(message) {
        return;
    }
    let id = row.id.clone();
    let content = &message.content;
    if let Content::Text {
        preview: Some(p), ..
    } = content
    {
        if kind == 17 {
            let url = p.url.clone();
            app.actions.push(Action::OpenUrl(url));
        }
        return;
    }
    if kind == 27 {
        let action = match content {
            Content::Image {
                motion: Some(_), ..
            } => Action::ToggleMotion {
                chat: chat.into(),
                message: id,
            },
            Content::Sticker {
                audio: Some(audio), ..
            } if !matches!(audio.state, MediaState::Downloading) => {
                crate::ui::conversation::sound_action(
                    chat,
                    &id,
                    audio,
                    app.player.status(&id).state,
                )
            }
            _ => return,
        };
        app.actions.push(action);
        return;
    }
    let Some(media) = content.media() else { return };
    let Some(path) = media.path.clone() else {
        let auto = kind == 18
            && app.account().settings.auto_download
            && media.is_within_download_limit()
            && matches!(media.state, MediaState::Idle);
        let document = matches!(content, Content::Document { .. });
        let play = kind == 17 && matches!(content, Content::Video { gif: false, .. });
        if (kind == 17 || auto) && !matches!(media.state, MediaState::Downloading) {
            app.actions.push(Action::Download {
                chat: chat.into(),
                message: id.clone(),
                manual: !auto,
                card: None,
            });
        }
        if kind == 17 && document {
            app.actions
                .push(Action::PreviewFileWhenDownloaded(id.clone()));
        }
        if play {
            app.actions.push(Action::PlayVideoWhenDownloaded(id));
        }
        return;
    };
    let action = match (kind, content) {
        (17, Content::Image { .. } | Content::Interactive { .. }) => {
            match crate::image_preview::open_target(&path, true) {
                crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                    path,
                    chat: chat.into(),
                    message: id,
                    card: None,
                },
                crate::image_preview::OpenTarget::External => Action::PreviewFile {
                    chat: chat.into(),
                    path,
                },
            }
        }
        (17, Content::Document { .. } | Content::Video { gif: true, .. }) => Action::PreviewFile {
            chat: chat.into(),
            path,
        },
        (17, Content::Sticker { .. }) => Action::PreviewSticker(path),
        (17, Content::Video { .. }) => Action::PlayVideo { message: id, path },
        (
            24,
            Content::Video {
                gif: false,
                note: false,
                ..
            },
        ) => Action::ExpandVideo { message: id, path },
        (
            25 | 26 | 3000..=4000,
            Content::Video {
                gif: false,
                note: false,
                ..
            },
        ) if app.video.message() == Some(id.as_str()) && app.video.path() == Some(&path) => {
            match kind {
                25 => Action::ToggleVideoSound,
                26 => Action::CycleVideoSpeed,
                _ => Action::SeekVideo {
                    message: id,
                    fraction: (kind - 3000) as f32 / 1000.0,
                },
            }
        }
        (17, Content::Audio { .. }) => Action::PlayVoice { message: id, path },
        (19, Content::Audio { .. }) => {
            let Some(current) = app.current_chat() else {
                return;
            };
            crate::ui::conversation::speed_action(
                current,
                crate::audio::next_cycled_speed(app.voice_speed_in(Some(chat))),
            )
        }
        (1000..=2000, Content::Audio { .. }) => Action::SeekVoice {
            message: id,
            path,
            fraction: (kind - 1000) as f32 / 1000.0,
        },
        _ => return,
    };
    app.actions.push(action);
}

pub(super) fn playback(app: &App) -> (u64, f32, u8) {
    let Some(id) = app.player.current() else {
        return (0, 0., 0);
    };
    let status = app.player.status(id);
    let playing = matches!(status.state, crate::audio::State::Playing);
    if playing {
        app.process_waker()
            .wake_after(std::time::Duration::from_millis(100));
    }
    (
        history_rows::key_of(id),
        (status.position.as_secs_f32() / status.total.as_secs_f32().max(0.001)).min(1.),
        u8::from(playing),
    )
}

// Re-resolve the whole visible group before saving/downloading anything.
// The UI never supplies paths or an arbitrary set of message IDs.
pub(super) fn album_action(app: &mut App, chat: &str, rows: &[Row], key: u64, kind: i32) {
    let Some(index) = rows.iter().position(|r| r.key == key && r.album_len > 1) else {
        return;
    };
    let count = usize::from(rows[index].album_len);
    let Some(group) = rows.get(index..index + count) else {
        return;
    };
    let Some(conv) = app.conversations.get(chat) else {
        return;
    };
    let Some(start) = conv.messages.iter().position(|m| m.id == group[0].id) else {
        return;
    };
    let Some(run) = crate::ui::conversation::album_run(&conv.messages, start)
        .and_then(|messages| messages.get(..count))
    else {
        return;
    };
    let mut files = Vec::new();
    let mut actions = Vec::new();
    for (message, row) in run.iter().zip(group) {
        if row.id != message.id
            || row.media.is_none()
            || row.media != history_rows::media_revision(message)
        {
            return;
        }
        let Some(media) = message.content.media() else {
            return;
        };
        if let Some(path) = &media.path {
            if kind == 22 {
                files.push((
                    path.clone(),
                    crate::ui::conversation::attachment_name(&message.content, path),
                ));
            }
        } else if kind == 23 && !matches!(media.state, MediaState::Downloading) {
            actions.push(Action::Download {
                manual: true,
                chat: chat.into(),
                message: message.id.clone(),
                card: None,
            });
        }
    }
    if !files.is_empty() {
        actions.push(Action::SaveAttachments { files });
    }
    app.actions.extend(actions);
}
