//! Native viewer titles and sticker playback.
use crate::app::App;
use crate::image_preview::PreviewState;
use crate::model::{Action, MediaItem};
use std::path::Path;
fn viewer_title(chat_title: String, sender: Option<&str>, group: bool) -> String {
    match sender.filter(|name| !name.is_empty()) {
        Some(name) if group => format!("{name} · {chat_title}"),
        _ => chat_title,
    }
}

pub(crate) fn photo_title(app: &App, preview: &PreviewState, item: Option<&MediaItem>) -> String {
    let chat = preview.chat();
    // The chat's name is the useful title once the viewer browses an album;
    // the file name is all there is for a picture opened on its own.
    let title = app
        .chat(chat)
        .map(|known| app.chat_title(known))
        .unwrap_or_else(|| {
            preview
                .path()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .map_or_else(
                    || crate::i18n::gettext(app.locale, "Image").into_owned(),
                    str::to_owned,
                )
        });
    // Prefer the sender carried by the album item, which is available even
    // when the message is no longer loaded in memory; fall back to the live
    // conversation row, then to nothing. Our own id resolves to the localized
    // "You" label instead of relying on display_name_or's hardcoded one.
    let sender = item
        .map(|item| {
            if app.me.as_deref() == Some(item.sender.as_str()) {
                crate::i18n::gettext(app.locale, "You").into_owned()
            } else {
                app.display_name_or(&item.sender, item.sender_name.as_deref())
            }
        })
        .or_else(|| {
            app.conversations
                .get(chat)
                .and_then(|conversation| conversation.message(preview.message()))
                .map(|row| {
                    if app.me.as_deref() == Some(row.sender.as_str()) {
                        crate::i18n::gettext(app.locale, "You").into_owned()
                    } else {
                        app.display_name_or(&row.sender, row.sender_name.as_deref())
                    }
                })
        });
    viewer_title(
        title,
        sender.as_deref(),
        app.chat(chat).is_some_and(|known| known.is_group()),
    )
}

pub(super) fn sticker_action(app: &mut App, kind: i32) {
    let Some(p) = app.sticker_view.as_ref() else {
        return;
    };
    let action = match kind {
        30 => Action::CloseStickerPreview,
        31 if p.path().extension().is_none_or(|x| x != "was") => {
            match p.favorite(&app.stickers_saved) {
                Some(saved) => Action::ForgetSticker(saved.clone()),
                None => Action::SaveSticker(p.path().to_owned()),
            }
        }
        32 => {
            let Some((chat, message)) = app.open_chat.as_deref().zip(p.sound.as_deref()) else {
                return;
            };
            let Some(audio) = app
                .conversations
                .get(chat)
                .and_then(|c| c.message(message))
                .and_then(|m| m.content.sticker_audio())
            else {
                return;
            };
            super::conversation::sound_action(
                chat,
                message,
                audio,
                app.player.status(message).state,
            )
        }
        _ => return,
    };
    app.actions.push(action);
}

use fs_whats_core::animation::Decoded;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// One open sticker only. Borrow the current frame across the synchronous
/// call to AppKit and drop the entire sequence as soon as the card closes.
pub(super) struct Playback {
    frames: Arc<OnceLock<Option<Decoded>>>,
    start: Instant,
    playing: bool,
}

impl Playback {
    pub(super) fn load(path: &Path, animated: bool, waker: crate::backend::Waker) -> Self {
        let frames = Arc::new(OnceLock::new());
        let result = frames.clone();
        let path = path.to_owned();
        let _ = std::thread::Builder::new()
            .name("preview-sticker".into())
            .spawn(move || {
                if Arc::strong_count(&result) == 1 {
                    return;
                }
                let _ = result.set(fs_whats_core::animation::decode(
                    &path,
                    if animated { 150 } else { 1 },
                ));
                waker.wake();
            });
        Self {
            frames,
            start: Instant::now(),
            playing: false,
        }
    }
    pub(super) fn current(
        &mut self,
        playing: bool,
        waker: &crate::backend::Waker,
    ) -> Option<(&crate::model::RgbaImage, usize)> {
        if playing && !self.playing {
            self.start = Instant::now()
        }
        self.playing = playing;
        let frames = &self.frames.get()?.as_ref()?.frames;
        if frames.len() > 1 {
            let total: Duration = frames.iter().map(|(_, duration)| *duration).sum();
            if !total.is_zero() {
                let mut time = Duration::from_nanos(
                    (self.start.elapsed().as_nanos() % total.as_nanos()) as u64,
                );
                for (i, (image, duration)) in frames.iter().enumerate() {
                    if time < *duration {
                        waker.wake_after(*duration - time);
                        return Some((image, i));
                    }
                    time -= *duration;
                }
            }
        }
        frames.first().map(|(image, _)| (image, 0))
    }
}
