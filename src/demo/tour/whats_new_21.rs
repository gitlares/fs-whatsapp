//! Link previews, attachments, uploads, group drafts and account controls.
use super::{Cue, open, session};
use crate::{
    app::App,
    backend::Event,
    model::Action,
    model::{Content, UploadGate},
};
use std::time::Duration;

/// Length of the tour, excluding its optional start delay.
pub const DURATION: Duration = Duration::from_secs(49);

/// The photos dropped on the chat, and the caption sent with them.
const PHOTOS: [super::super::stock::Photo; 2] =
    [super::super::stock::LAUNCH, super::super::stock::VENUE];
const DROPPED: &[&str] = &["launch.jpg", "venue.jpg"];
pub(super) const CAPTION: &str = "From launch night";
/// The uploads' ids, one per photo.
const UPLOADS: [u64; 2] = [9001, 9002];

/// Sets up the opening shot: Ada's chat in the dark theme, in English, with a
/// second account, photos to drop, a GIF search with more to load, and the
/// block list read.
pub fn prepare(app: &mut App) {
    super::common_setup(app);
    super::show_photos(app, super::super::stock::LAUNCH, super::PHOTO_CAPTION);
    for chat in &mut app.chats {
        chat.unread_mention = None;
    }
    app.settings.interface_language = Some(crate::i18n::Locale::English);
    app.locale = crate::i18n::Locale::English;
    let dir = super::media::dir(app);
    for (photo, name) in PHOTOS.into_iter().zip(DROPPED) {
        super::super::stock::save(&dir, name, photo.bytes);
    }
    // Each GIF result moves on its own picture.
    super::media::animate_gifs(app);
    // A work account beside this one, for the switcher.
    super::super::apply_flags(app, Some("accounts-closed"));
    app.blocklist.ids = Some(Default::default());
    if let Some(chat) = app.chat_mut(super::super::SAMPLES[3].id) {
        chat.ephemeral_expiration = None;
    }
    app.gif_next_offset = Some(app.gif_results.len());
    app.uploads.clear();
    app.pending.clear();
    // The tour makes no sound.
    app.video.silence();
}

/// The two photos start going out.
fn start_uploads(app: &mut App) {
    for (id, name) in UPLOADS.into_iter().zip(DROPPED) {
        upload(app, id, name, 0, None);
    }
}

fn upload(app: &App, id: u64, name: &str, percent: u8, seconds_left: Option<u32>) {
    app.backend.deliver_demo_event(Event::UploadProgress {
        id,
        gate: UploadGate::default(),
        chat: super::super::SAMPLES[0].id.to_owned(),
        name: name.to_owned(),
        percent,
        seconds_left,
    });
}

fn progress_early(app: &mut App) {
    upload(app, UPLOADS[0], DROPPED[0], 34, Some(6));
    upload(app, UPLOADS[1], DROPPED[1], 22, Some(11));
}

fn progress_late(app: &mut App) {
    upload(app, UPLOADS[0], DROPPED[0], 71, Some(2));
    upload(app, UPLOADS[1], DROPPED[1], 46, Some(7));
}

fn progress_done(app: &mut App) {
    upload(app, UPLOADS[0], DROPPED[0], 100, Some(0));
}

/// The first photo arrived: its strip goes and its message shows.
fn uploaded(app: &mut App) {
    app.backend
        .deliver_demo_event(Event::UploadEnded { id: UPLOADS[0] });
    let photo = PHOTOS[0];
    let mut media = super::super::media(
        "image/jpeg",
        photo.bytes.len() as u64,
        Some(photo.width),
        Some(photo.height),
    );
    media.path = Some(super::media::dir(app).join(DROPPED[0]));
    let chat = super::super::SAMPLES[0].id;
    let mut row = super::super::message(
        chat,
        "tour-photo",
        true,
        crate::util::now(),
        Content::Image {
            motion: None,
            caption: Some(CAPTION.to_owned()),
            media,
        },
    );
    row.thumbnail = Some(super::super::stock::thumbnail(photo));
    session::append(app, row);
}

pub(super) fn script() -> Vec<Cue> {
    use super::super::SAMPLES;
    use crate::model::{Dialog, PickerTab};
    vec![
        (1.0, "Link", |app| {
            app.composer = "https://spotifast.rocks/".into()
        }),
        (3.0, "Send link", super::send),
        (5.0, "Attach photos", |app| {
            let dir = super::media::dir(app);
            for &name in DROPPED {
                app.stage(crate::app::Pending::File(dir.join(name)));
            }
        }),
        (7.0, "Caption", |app| app.composer = CAPTION.into()),
        (8.5, "Send photos", |app| {
            let account = app.account().id.clone();
            app.actions.push(Action::SendPending {
                account,
                chat: SAMPLES[0].id.into(),
                caption: CAPTION.into(),
                mentions: Vec::new(),
            });
        }),
        (9.0, "Uploading", start_uploads),
        (10.0, "Progress", progress_early),
        (11.0, "Cancel one", |app| {
            app.actions.push(Action::CancelUpload(UPLOADS[1]))
        }),
        (12.0, "Almost done", progress_late),
        (13.0, "Complete", progress_done),
        (13.5, "Photo", uploaded),
        (15.0, "Rust Berlin", |app| open(app, 1)),
        (16.0, "Formatting", |app| {
            app.composer = "*Launch day* _tonight_ ~tomorrow~".into()
        }),
        (18.5, "Send", super::send),
        (20.0, "GIFs", |app| {
            app.actions.push(Action::TogglePicker(PickerTab::Gifs))
        }),
        (22.0, "Load more", |app| app.actions.push(Action::MoreGifs)),
        (26.0, "Close GIFs", |app| {
            app.actions.push(Action::ClosePicker)
        }),
        (27.0, "Section 8", |app| open(app, 3)),
        (29.0, "Info", |app| {
            app.actions.push(Action::OpenInfo(SAMPLES[3].id.into()))
        }),
        (31.0, "One week", |app| {
            app.actions.push(Action::SetDisappearingTimer {
                chat: SAMPLES[3].id.into(),
                seconds: 604800,
            })
        }),
        (34.0, "Close info", |app| {
            app.actions.push(Action::CloseInfo)
        }),
        (36.0, "Block", |app| {
            app.actions.push(Action::ShowDialog(Dialog::ConfirmBlock {
                chat: SAMPLES[3].id.into(),
                blocked: true,
                from_list: false,
            }))
        }),
        (38.0, "Confirm block", |app| {
            app.actions.push(Action::SetBlocked {
                chat: SAMPLES[3].id.into(),
                blocked: true,
            })
        }),
        (39.0, "Close dialog", |app| {
            app.actions.push(Action::CloseDialog)
        }),
        (40.6, "Export", |app| {
            app.actions.push(Action::ShowDialog(Dialog::ExportChat {
                chat: SAMPLES[3].id.into(),
                include_media: true,
            }))
        }),
        (44.0, "Cancel", |app| app.actions.push(Action::CloseDialog)),
        (45.0, "Accounts", |app| app.account_menu = true),
        (46.0, "Mute second account", |app| {
            if let Some(account) = app.accounts.get(1) {
                app.actions
                    .push(Action::SetAccountNotifications(account.id.clone(), false))
            }
        }),
        (48.0, "Close accounts", |app| app.account_menu = false),
    ]
}
