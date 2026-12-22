//! Incoming and outgoing calls in the offline app. Worker updates at
//! scheduled times provide the remote side of the call.
use super::{Cue, open, session};
use crate::{
    app::App,
    calls::{CallPhase, CallUpdate, GroupCall, Participant},
    model::Action,
    model::{CallDirection, CallStatus, Content, Delivery},
};
use std::time::{Duration, Instant};

/// Length of the tour, excluding its optional start delay.
pub const DURATION: Duration = Duration::from_secs(39);

/// The start of the id of every call entry the tour files.
pub(super) const ENTRY: &str = "fs-whats-call-tour-";

/// When each call came up and when it was hung up, for the entries' lengths.
const VIDEO_UP: f32 = 4.7;
const VIDEO_DOWN: f32 = 12.0;
const VOICE_UP: f32 = 16.4;
const VOICE_DOWN: f32 = 21.4;
const GROUP_UP: f32 = 25.4;
const GROUP_DOWN: f32 = 33.0;

/// Who calls in the middle of the tour.
fn caller() -> &'static str {
    super::super::SAMPLES[2].id
}

/// Rust Berlin's call: the members, in roster order.
const ROSTER: [&str; 4] = [
    "491701111111@s.whatsapp.net",
    "491702222222@s.whatsapp.net",
    super::super::SAMPLES[0].id,
    "491703333333@s.whatsapp.net",
];

/// Sets up the opening shot: Ada's chat in the dark theme, in English, with
/// devices for the pickers and no desktop notification for the ringing call.
pub fn prepare(app: &mut App) {
    super::common_setup(app);
    super::show_photos(app, super::super::stock::LAUNCH, super::PHOTO_CAPTION);
    for chat in &mut app.chats {
        chat.unread_mention = None;
    }
    app.settings.interface_language = Some(crate::i18n::Locale::English);
    app.locale = crate::i18n::Locale::English;
    // The call rings in the window only: a demo never notifies the desktop.
    app.account_mut().settings.notifications = false;
    app.call = None;
    app.call_account = None;
    app.call_log.clear();
    app.call_log_loaded = false;
    app.call_device_menu_open = false;
    app.call_devices = crate::calls::DeviceList {
        microphones: vec![crate::calls::AudioDevice {
            id: "studio-mic".into(),
            label: "Studio Microphone".into(),
        }],
        speakers: vec![crate::calls::AudioDevice {
            id: "desk-speakers".into(),
            label: "Desk Speakers".into(),
        }],
        cameras: vec![crate::calls::CameraDevice {
            id: "0".into(),
            label: "Integrated Camera".into(),
        }],
    };
    // The tour makes no sound.
    app.video.silence();
}

/// Our offer went out: the screen says Calling, with our camera running.
fn dial(app: &mut App) {
    session::update_call(app, |call| {
        call.phase = CallPhase::Dialing;
        call.camera_on = call.video;
    });
}

/// The peer's phone rings.
fn ring(app: &mut App) {
    session::update_call(app, |call| call.phase = CallPhase::Ringing);
}

/// The peer picked up and the media is coming up.
fn accepted(app: &mut App) {
    session::update_call(app, |call| call.phase = CallPhase::Connecting);
}

/// The media is up, with the peer's picture on a video call.
fn up(app: &mut App) {
    session::update_call(app, |call| {
        call.phase = CallPhase::Active;
        call.started = Some(Instant::now());
        call.remote_video = call.video;
    });
}

/// Grace Hopper calls: a voice call rings.
fn ring_voice(app: &mut App) {
    let mut call = CallUpdate::placing(crate::calls::next_generation(), caller().to_owned(), false);
    call.direction = CallDirection::Incoming;
    call.phase = CallPhase::Incoming;
    app.backend
        .deliver_demo_event(crate::backend::Event::Call(Box::new(call)));
}

/// The group rings: everyone on it is asked and nobody has joined.
fn ring_group(app: &mut App) {
    session::update_call(app, |call| {
        call.phase = CallPhase::Dialing;
        call.camera_on = call.video;
        call.group = Some(GroupCall {
            caller: None,
            link: false,
            participants: ROSTER
                .iter()
                .map(|id| Participant {
                    id: (*id).to_owned(),
                    joined: false,
                    video: false,
                })
                .collect(),
        });
    });
}

/// `index` on the roster joins with their camera on; the first to join
/// starts the call.
fn join(app: &mut App, index: usize) {
    session::update_call(app, |call| {
        if let Some(person) = call
            .group
            .as_mut()
            .and_then(|group| group.participants.get_mut(index))
        {
            person.joined = true;
            // Tom keeps his camera off: his tile shows his picture.
            person.video = call.video && index != TOM;
        }
        if call.phase != CallPhase::Active {
            call.phase = CallPhase::Active;
            call.started = Some(Instant::now());
        }
    });
}

/// Tom's place on the roster.
const TOM: usize = 3;

fn join_0(app: &mut App) {
    join(app, 0);
}

fn join_1(app: &mut App) {
    join(app, 1);
}

fn join_2(app: &mut App) {
    join(app, 2);
}

fn join_3(app: &mut App) {
    join(app, 3);
}

/// Files a call in its chat, as the worker does once a call is over.
fn file(app: &mut App, chat: &str, name: &str, from_me: bool, content: Content) {
    let mut row = super::super::message(
        chat,
        &format!("{ENTRY}{name}"),
        from_me,
        crate::util::now(),
        content,
    );
    row.status = Delivery::None;
    session::append(app, row);
}

fn seconds(up: f32, down: f32) -> u64 {
    (down - up).round() as u64
}

fn file_video_call(app: &mut App) {
    let content = Content::Call {
        video: true,
        status: CallStatus::Answered,
        duration: seconds(VIDEO_UP, VIDEO_DOWN),
        group: false,
        participants: None,
    };
    file(app, super::super::SAMPLES[0].id, "ada", true, content);
}

fn file_voice_call(app: &mut App) {
    let content = Content::Call {
        video: false,
        status: CallStatus::Answered,
        duration: seconds(VOICE_UP, VOICE_DOWN),
        group: false,
        participants: None,
    };
    file(app, caller(), "grace", false, content);
}

fn file_group_call(app: &mut App) {
    let content = Content::Call {
        video: true,
        status: CallStatus::Answered,
        duration: seconds(GROUP_UP, GROUP_DOWN),
        group: true,
        participants: Some(ROSTER.len() as u32 + 1),
    };
    file(app, super::super::SAMPLES[1].id, "group", true, content);
}

pub(super) fn script() -> Vec<Cue> {
    vec![
        (1.2, "Call Ada", |app| {
            app.actions
                .push(Action::StartVideoCall(super::super::SAMPLES[0].id.into()))
        }),
        (2.0, "Dial", dial),
        (2.8, "Ring", ring),
        (4.3, "Accepted", accepted),
        (VIDEO_UP, "Connected", up),
        (6.4, "Mute", |app| {
            app.actions.push(Action::SetCallMuted(true))
        }),
        (8.0, "Unmute", |app| {
            app.actions.push(Action::SetCallMuted(false))
        }),
        (9.2, "Devices", |app| app.call_device_menu_open = true),
        (10.8, "Close devices", |app| {
            app.call_device_menu_open = false
        }),
        (VIDEO_DOWN, "Hang up", |app| {
            app.actions.push(Action::HangupCall)
        }),
        (VIDEO_DOWN + 0.1, "File video call", file_video_call),
        (14.0, "Incoming call", ring_voice),
        (VOICE_UP, "Answer", |app| {
            app.actions.push(Action::AnswerCall)
        }),
        (VOICE_DOWN, "Hang up", |app| {
            app.actions.push(Action::HangupCall)
        }),
        (VOICE_DOWN + 0.1, "File voice call", file_voice_call),
        (22.6, "Open Rust Berlin", |app| open(app, 1)),
        (23.8, "Group video call", |app| {
            app.actions
                .push(Action::StartVideoCall(super::super::SAMPLES[1].id.into()))
        }),
        (24.4, "Invite group", ring_group),
        (GROUP_UP, "First member", join_0),
        (25.9, "Second member", join_1),
        (26.4, "Third member", join_2),
        (26.9, "Fourth member", join_3),
        (GROUP_DOWN, "Hang up", |app| {
            app.actions.push(Action::HangupCall)
        }),
        (GROUP_DOWN + 0.1, "File group call", file_group_call),
        (34.2, "History", |app| {
            app.actions.push(Action::Open(crate::model::Page::Calls))
        }),
    ]
}
