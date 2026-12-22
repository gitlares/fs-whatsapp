//! Native call presentation. The worker owns call state. Only a control still
//! offered by the same account and call generation can dispatch an action.
use super::widgets::{Placeholder, placeholder};
use crate::{
    app::{App, CallPerson},
    calls::{CallOutcome, CallPhase, CallUpdate, DeviceKind, PeerAudio, SilenceReason},
    i18n::{Locale, gettext},
    macos::call_controls as native,
    model::{AccountId, Action, RgbaImage},
    theme::{self, Color32, Icon, Palette},
};
use serde::Serialize;
use std::{path::Path, sync::Arc, time::Instant};
type Box4 = [f32; 4];
const CONTROL: f32 = 56.;
const GAP: f32 = 16.;
const PAD: f32 = 24.;
const MAX_TILES: usize = 12;
const TILE_GAP: f32 = 10.;
const TILE_ASPECT_MIN: f32 = 3. / 4.;
const TILE_ASPECT_MAX: f32 = 16. / 9.;

fn rgba(color: Color32) -> u32 {
    u32::from_be_bytes(color.to_srgba_unmultiplied())
}
fn svg(icon: Icon) -> &'static str {
    std::str::from_utf8(icon.bytes()).expect("embedded SVG")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Kind {
    Mute = 1,
    Camera,
    Speaker,
    HangUp,
    MicrophoneMenu,
    CameraMenu,
    SpeakerMenu,
    Back,
    Fullscreen,
    Decline,
    Accept,
    Return,
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(*self as i32)
    }
}

#[derive(PartialEq, Serialize)]
struct Menu {
    title: String,
    items: Vec<String>,
    checked: usize,
    // The id corresponding to each menu row remains on the Rust side.
    #[serde(skip)]
    ids: Vec<String>,
}

#[derive(PartialEq, Serialize)]
pub(crate) struct Control {
    pub(crate) kind: Kind,
    pub(crate) rect: Box4,
    svg: &'static str,
    size: f32,
    ink: u32,
    tint: Option<u32>,
    label: String,
    enabled: bool,
    menu: Option<Menu>,
}

impl Control {
    fn action(&self, call: &CallUpdate, index: i32) -> Option<Action> {
        if !self.enabled {
            return None;
        }
        let device = match &self.menu {
            Some(menu) => match usize::try_from(index).ok()? {
                0 => None,
                i => Some(menu.ids.get(i - 1)?.clone()),
            },
            None if index == -1 => None,
            None => return None,
        };
        Some(match self.kind {
            Kind::Mute => Action::SetCallMuted(!call.muted),
            Kind::Camera => Action::SetCallCamera(!call.camera_on),
            Kind::Speaker => Action::SetCallSpeakerMuted(!call.speaker_muted),
            Kind::HangUp => Action::HangupCall,
            Kind::MicrophoneMenu => Action::SetCallMicrophone(device),
            Kind::CameraMenu => Action::SetCallCameraDevice(device),
            Kind::SpeakerMenu => Action::SetCallSpeaker(device),
            Kind::Back => Action::LeaveCallSurface,
            Kind::Fullscreen => Action::ToggleCallFullscreen,
            Kind::Decline => Action::DeclineCall,
            Kind::Accept => Action::AnswerCall,
            Kind::Return => Action::ReturnToCall,
        })
    }
}

#[derive(Serialize, PartialEq)]
struct Face {
    name: String,
    path: Option<String>,
    fill: u32,
    initials: String,
    icon: Option<&'static str>,
}

fn face(p: &Palette, id: &str, name: &str, picture: Option<&Path>) -> Face {
    let (initials, icon) = match placeholder(name, id) {
        Placeholder::Initials(value) => (value, None),
        Placeholder::Icon(icon) => (String::new(), Some(svg(icon))),
    };
    Face {
        name: name.to_owned(),
        path: picture.and_then(Path::to_str).map(str::to_owned),
        fill: rgba(p.avatar(crate::util::hue(id))),
        initials,
        icon,
    }
}

#[derive(Serialize, PartialEq)]
struct Tile {
    rect: Box4,
    face: Option<Face>,
    invited: bool,
    muted: bool,
    extra: usize,
    video: bool,
}

#[derive(Serialize, PartialEq)]
struct Picture {
    rect: Box4,
    // Normalized crop bounds, reversed horizontally only for self preview.
    uv: Box4,
    radius: f32,
}

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Surface {
    #[serde(skip)]
    owner: Option<AccountId>,
    #[serde(skip)]
    generation: u64,
    #[serde(skip)]
    chat: String,
    pub(crate) strip: bool,
    pub(crate) rect: Box4,
    colors: [u32; 11],
    peer: Face,
    status: String,
    status_ink: u32,
    notes: Vec<String>,
    hint: String,
    fullscreen: bool,
    ringing: bool,
    video: bool,
    link: bool,
    remote: bool,
    faces: Vec<Face>,
    extra: usize,
    tiles: Vec<Tile>,
    invited: String,
    images: Vec<Picture>,
    pub(crate) controls: Vec<Control>,
    open_menu: Option<Kind>,
}

impl Surface {
    pub(crate) fn matches(&self, app: &App) -> bool {
        self.owner == app.call_account
            && self.strip == app.call_surface_hidden
            && app
                .call
                .as_ref()
                .is_some_and(|call| call.generation == self.generation && call.chat == self.chat)
    }

    pub(crate) fn action(&self, previous: &Self, app: &App, id: i32, index: i32) -> Option<Action> {
        if !previous.matches(app) || !self.matches(app) {
            return None;
        }
        let current = self
            .controls
            .iter()
            .find(|button| button.kind as i32 == id)?;
        if !previous.controls.contains(current) {
            return None;
        }
        current.action(app.call.as_ref()?, index)
    }
}

pub fn show(app: &mut App, rect: Box4) {
    present(app, rect, false)
}
pub fn strip(app: &mut App, rect: Box4) {
    present(app, rect, true)
}

fn present(app: &mut App, rect: Box4, strip: bool) {
    if app.call_surface_hidden != strip
        || app.call.is_none()
        || app.app_lock.is_locked()
        || app.dialog.is_some()
    {
        return;
    }
    let (screen, pixels) = surface(app, rect);
    native::submit(app, screen, pixels);
}

fn surface(app: &mut App, rect: Box4) -> (Surface, Vec<Arc<RgbaImage>>) {
    let peer = app.call_name();
    let private = app.call_is_private();
    let photo = (!app.call_surface_hidden)
        .then(|| app.call_avatar())
        .flatten();
    let caller = app.call_caller_name();
    let strip = app.call_surface_hidden;
    let people = if strip { Vec::new() } else { app.call_people() };
    let me = if people.is_empty() {
        None
    } else {
        app.call_self()
    };
    let call = app.call.as_ref().expect("call presentation");
    let p = &app.palette;
    let locale = app.locale;
    let tr = |s: &'static str| gettext(locale, s).into_owned();
    let ringing = call.phase == CallPhase::Incoming;
    let group = !people.is_empty() && !ringing;
    let mut frames = Vec::new();
    let mut screen = Surface {
        owner: app.call_account.clone(),
        generation: call.generation,
        chat: call.chat.clone(),
        strip,
        rect,
        colors: [
            p.window,
            p.text,
            p.secondary,
            p.dim,
            p.accent,
            p.on_accent,
            p.danger,
            p.warning,
            theme::blend(p.window, p.text, if p.dark { 0.08 } else { 0.06 }),
            p.surface_active,
            p.outline,
        ]
        .map(rgba),
        peer: face(
            p,
            if private { "" } else { &call.chat },
            &peer,
            photo.as_deref(),
        ),
        status: if ringing {
            incoming_text(locale, call, caller.as_deref())
        } else {
            status(locale, call)
        },
        status_ink: rgba(match call.phase {
            CallPhase::Failed => p.danger,
            CallPhase::Ended | CallPhase::Incoming => p.secondary,
            _ => p.accent,
        }),
        notes: notes(locale, call),
        hint: String::new(),
        fullscreen: app.call_fullscreen,
        ringing,
        video: call.video,
        link: call.group.as_ref().is_some_and(|g| g.link),
        remote: false,
        faces: vec![],
        extra: 0,
        tiles: vec![],
        invited: tr("Invited"),
        images: vec![],
        controls: controls(app, call, rect),
        #[cfg(any(test, feature = "demo"))]
        open_menu: app.open_call_device_menu.map(menu_kind),
        #[cfg(not(any(test, feature = "demo")))]
        open_menu: None,
    };
    if strip {
        return (screen, frames);
    }
    let [_, _, w, h] = rect;
    let camera = app
        .call_local_frame
        .as_ref()
        .filter(|_| call.video && call.camera_on && !private);
    let mut video = |image: &Arc<RgbaImage>, rect: Box4, radius: f32, mirror: bool| {
        let mut uv = cover_uv(image.size, [rect[2], rect[3]]);
        if mirror {
            uv.swap(0, 2);
        }
        screen.images.push(Picture { rect, uv, radius });
        frames.push(Arc::clone(image));
    };
    if ringing {
        let joined = people.iter().filter(|person| person.joined);
        screen.extra = joined.clone().count().saturating_sub(5);
        screen.faces = joined
            .take(5)
            .map(|person| face(p, &person.id, &person.name, person.picture.as_deref()))
            .collect();
    } else if group {
        let mut tiles: Vec<(&CallPerson, bool)> = people
            .iter()
            .filter(|p| p.joined)
            .map(|p| (p, false))
            .chain(me.as_ref().map(|p| (p, true)))
            .chain(people.iter().filter(|p| !p.joined).map(|p| (p, false)))
            .collect();
        let n = tiles.len().min(MAX_TILES);
        let extra = if tiles.len() > MAX_TILES {
            tiles.len() - MAX_TILES + 1
        } else {
            0
        };
        tiles.truncate(n - usize::from(extra > 0));
        let notes_height = if screen.notes.is_empty() {
            0.
        } else {
            22. * screen.notes.len() as f32 + 8.
        };
        let bounds = [
            PAD,
            PAD + 64.,
            w - 2. * PAD,
            (h - 2. * PAD - 64. - CONTROL - 20. - notes_height).max(48.),
        ];
        for (i, rect) in tile_grid(n, bounds, TILE_GAP).into_iter().enumerate() {
            let Some(&(person, mine)) = tiles.get(i) else {
                screen.tiles.push(Tile {
                    rect,
                    face: None,
                    invited: false,
                    muted: false,
                    extra,
                    video: false,
                });
                continue;
            };
            let image = if mine {
                camera
            } else {
                app.call_member_frames
                    .get(&person.id)
                    .filter(|_| person.video)
            };
            if let Some(image) = image {
                video(image, rect, 14., mine);
            }
            screen.tiles.push(Tile {
                rect,
                face: Some(face(p, &person.id, &person.name, person.picture.as_deref())),
                invited: !person.joined,
                muted: mine && call.muted,
                extra: 0,
                video: image.is_some(),
            });
        }
    } else {
        if let Some(image) = app
            .call_remote_frame
            .as_ref()
            .filter(|_| call.video && call.remote_video && !private)
        {
            screen.remote = true;
            video(image, fit(w, h, image.size), 0., false);
        }
        if let Some(image) = camera {
            let [_, _, width, height] =
                fit((w - 2. * PAD) * 0.24, (h - 2. * PAD) * 0.24, image.size);
            video(
                image,
                [w - PAD - width, PAD + 48., width, height],
                12.,
                true,
            );
        }
        if call.video_requested {
            screen.hint = tr("Wants to switch to video: turn on your camera to answer");
        }
        if call.video && call.phase == CallPhase::Active && !call.remote_video {
            screen.notes.insert(0, tr("Their camera is off"));
        }
    }
    (screen, frames)
}

/// The line under the peer's name, from the backend's phase and nothing else.
pub(crate) fn status(locale: Locale, call: &CallUpdate) -> String {
    match call.phase {
        // The button was pressed and the offer is still on its way out.
        CallPhase::Placing => gettext(locale, "Connecting…").into_owned(),
        // The offer is out; no device of the peer's has said it rings yet.
        CallPhase::Dialing => gettext(locale, "Calling…").into_owned(),
        // The peer's phone rings: its preaccept arrived.
        CallPhase::Ringing => gettext(locale, "Ringing…").into_owned(),
        // Answered, and the media is still coming up.
        CallPhase::Connecting | CallPhase::Accepted => gettext(locale, "Connecting…").into_owned(),
        // The length runs from when the media came up, not from the button.
        CallPhase::Active => call
            .started
            .map(elapsed)
            .unwrap_or_else(|| gettext(locale, "Connecting…").into_owned()),
        CallPhase::Ended | CallPhase::Failed => call
            .outcome
            .map(|outcome| outcome_text(locale, outcome, call.phase))
            .unwrap_or_else(|| gettext(locale, "Call ended").into_owned()),
        CallPhase::Incoming => incoming_text(locale, call, None),
    }
}

/// How a call that is over reads.
fn outcome_text(locale: Locale, outcome: CallOutcome, phase: CallPhase) -> String {
    match outcome {
        CallOutcome::Answered => gettext(locale, "Call ended").into_owned(),
        CallOutcome::Missed => gettext(locale, "Missed call").into_owned(),
        CallOutcome::Declined => gettext(locale, "Declined").into_owned(),
        CallOutcome::Busy => gettext(locale, "Busy").into_owned(),
        CallOutcome::Failed => gettext(locale, "Could not connect").into_owned(),
        CallOutcome::NoAnswer => gettext(locale, "No answer").into_owned(),
        CallOutcome::ConnectionLost if phase == CallPhase::Ended => {
            gettext(locale, "Connection lost").into_owned()
        }
        CallOutcome::ConnectionLost => gettext(locale, "Could not connect").into_owned(),
        CallOutcome::AnsweredElsewhere => {
            gettext(locale, "Answered on another device").into_owned()
        }
        CallOutcome::DeclinedElsewhere => {
            gettext(locale, "Declined on another device").into_owned()
        }
    }
}

/// What the engine says about the peer's audio, in the reader's language.
fn peer_audio_text(locale: Locale, audio: PeerAudio) -> String {
    match audio {
        PeerAudio::Stalled => gettext(locale, "No audio is arriving from this call").into_owned(),
        PeerAudio::Silent(SilenceReason::NoDecoder) => {
            gettext(locale, "This call's audio cannot be decoded").into_owned()
        }
        PeerAudio::Silent(
            SilenceReason::AuthenticationFailing
            | SilenceReason::UnexpectedPayloadType
            | SilenceReason::CodecRejectingFrames
            | SilenceReason::CodecFlapping
            | SilenceReason::Unknown,
        ) => gettext(locale, "The other side's audio is not getting through").into_owned(),
    }
}

/// `m:ss`, or `h:mm:ss` past an hour.
fn elapsed(started: Instant) -> String {
    crate::util::call_duration(started.elapsed().as_secs())
}

/// What a ringing call says it is: a one-to-one call its kind, a group call
/// also who is calling, as WhatsApp's own prompt does. The desktop
/// notification says the same.
pub(crate) fn incoming_text(locale: Locale, call: &CallUpdate, caller: Option<&str>) -> String {
    match (call.group.is_some(), caller, call.video) {
        (false, _, false) => gettext(locale, "Incoming voice call").into_owned(),
        (false, _, true) => gettext(locale, "Incoming video call").into_owned(),
        (true, Some(name), false) => {
            gettext(locale, "Group voice call from {name}").replace("{name}", name)
        }
        (true, Some(name), true) => {
            gettext(locale, "Group video call from {name}").replace("{name}", name)
        }
        (true, None, false) => gettext(locale, "Incoming group voice call").into_owned(),
        (true, None, true) => gettext(locale, "Incoming group video call").into_owned(),
    }
}

fn notes(locale: Locale, call: &CallUpdate) -> Vec<String> {
    let mut notes = Vec::new();
    for lost in &call.lost_devices {
        let template = match lost.kind {
            crate::calls::DeviceKind::Microphone => gettext(
                locale,
                "Microphone “{name}” is not available; using the system default",
            ),
            crate::calls::DeviceKind::Speaker => gettext(
                locale,
                "Speaker “{name}” is not available; using the system default",
            ),
            crate::calls::DeviceKind::Camera => gettext(locale, "Camera “{name}” is not available"),
        };

        notes.push(template.replace("{name}", &lost.name));
    }
    if let Some(audio) = call.peer_audio {
        notes.push(peer_audio_text(locale, audio));
    }
    notes
}

fn menu_kind(kind: DeviceKind) -> Kind {
    match kind {
        DeviceKind::Camera => Kind::CameraMenu,
        DeviceKind::Microphone => Kind::MicrophoneMenu,
        DeviceKind::Speaker => Kind::SpeakerMenu,
    }
}

fn devices(app: &App, call: &CallUpdate, kind: DeviceKind) -> Menu {
    let list = &app.call_devices;
    let (title, default, current, devices): (_, _, _, Vec<_>) = match kind {
        DeviceKind::Camera => (
            "Camera",
            "First camera",
            call.camera
                .as_ref()
                .or(app.settings.devices.camera.as_ref()),
            list.cameras.iter().map(|d| (&d.id, &d.label)).collect(),
        ),
        DeviceKind::Speaker => (
            "Speaker",
            "System default",
            call.speaker.as_ref(),
            list.speakers.iter().map(|d| (&d.id, &d.label)).collect(),
        ),
        DeviceKind::Microphone => (
            "Microphone",
            "System default",
            call.microphone.as_ref(),
            list.microphones.iter().map(|d| (&d.id, &d.label)).collect(),
        ),
    };
    let mut items = vec![gettext(app.locale, default).into_owned()];
    let mut ids = Vec::new();
    let mut checked = 0;
    for (id, label) in devices {
        if current == Some(id) {
            checked = items.len();
        }
        ids.push(id.clone());
        items.push(label.clone());
    }
    Menu {
        title: gettext(app.locale, title).into_owned(),
        items,
        ids,
        checked,
    }
}

fn controls(app: &App, call: &CallUpdate, [_, _, w, h]: Box4) -> Vec<Control> {
    let p = &app.palette;
    let live = call.phase.is_live();
    let mut buttons = Vec::with_capacity(9);
    let mut add =
        |kind, rect, icon, size, ink, tint: Option<Color32>, label: &'static str, enabled, menu| {
            buttons.push(Control {
                kind,
                rect,
                svg: svg(icon),
                size,
                ink: rgba(ink),
                tint: tint.map(rgba),
                label: gettext(app.locale, label).into_owned(),
                enabled,
                menu,
            });
        };
    if app.call_surface_hidden {
        if live {
            add(
                Kind::Return,
                [w - 224., 0., 172., h],
                Icon::ArrowLeft,
                14.,
                p.on_accent,
                None,
                "Return to the call",
                true,
                None,
            );
            add(
                Kind::HangUp,
                [w - 48., (h - 32.) / 2., 32., 32.],
                Icon::PhoneOff,
                16.,
                p.on_accent,
                None,
                "Hang up",
                true,
                None,
            );
        }
    } else if call.phase == CallPhase::Incoming {
        let y = h - PAD - CONTROL - 26.;
        add(
            Kind::Decline,
            [w / 2. - CONTROL - 36., y, CONTROL, CONTROL],
            Icon::PhoneOff,
            25.76,
            Color32::WHITE,
            Some(p.danger),
            "Decline",
            true,
            None,
        );
        add(
            Kind::Accept,
            [w / 2. + 36., y, CONTROL, CONTROL],
            Icon::Phone,
            25.76,
            p.on_accent,
            Some(p.accent),
            "Accept",
            !app.call_being_answered(),
            None,
        );
    } else {
        let over = call.video
            && call.remote_video
            && app.call_remote_frame.is_some()
            && !app.call_is_private();
        let ink = if over { Color32::WHITE } else { p.secondary };
        if live {
            add(
                Kind::Back,
                [PAD, PAD, 36., 36.],
                Icon::ArrowLeft,
                20.,
                ink,
                None,
                "Hide the call screen",
                true,
                None,
            );
        }
        let (icon, tip) = if app.call_fullscreen {
            (Icon::Minimize, "Exit full screen")
        } else {
            (Icon::Maximize, "Full screen")
        };
        add(
            Kind::Fullscreen,
            [w - PAD - 36., PAD, 36., 36.],
            icon,
            18.,
            ink,
            None,
            tip,
            true,
            None,
        );

        let camera = call.group.is_none() || call.video;
        let n = if camera { 4. } else { 3. };
        let mut x = (w - n * CONTROL - (n - 1.) * GAP) / 2.;
        let y = h - PAD - CONTROL;
        for (device, kind, selected, icon, tip, choose) in [
            (
                DeviceKind::Microphone,
                Kind::Mute,
                call.muted,
                if call.muted { Icon::MicOff } else { Icon::Mic },
                if call.muted { "Unmute" } else { "Mute" },
                "Choose a microphone",
            ),
            (
                DeviceKind::Camera,
                Kind::Camera,
                call.video && !call.camera_on,
                if call.video && !call.camera_on {
                    Icon::VideoOff
                } else {
                    Icon::Video
                },
                if !call.video {
                    "Start video"
                } else if call.camera_on {
                    "Turn the camera off"
                } else {
                    "Turn the camera on"
                },
                "Choose a camera",
            ),
            (
                DeviceKind::Speaker,
                Kind::Speaker,
                call.speaker_muted,
                if call.speaker_muted {
                    Icon::VolumeX
                } else {
                    Icon::Volume2
                },
                if call.speaker_muted {
                    "Turn the speaker on"
                } else {
                    "Turn the speaker off"
                },
                "Choose a speaker",
            ),
        ] {
            if device == DeviceKind::Camera && !camera {
                continue;
            }
            add(
                kind,
                [x, y, CONTROL, CONTROL],
                icon,
                CONTROL * 0.46,
                if selected { p.window } else { p.text },
                selected.then_some(p.text),
                tip,
                call.phase.is_connected(),
                None,
            );
            add(
                menu_kind(device),
                [x + CONTROL - 16.5, y - 5.5, 22., 22.],
                Icon::ChevronUp,
                10.12,
                p.text,
                None,
                choose,
                live,
                Some(devices(app, call, device)),
            );
            x += CONTROL + GAP;
        }
        add(
            Kind::HangUp,
            [x, y, CONTROL, CONTROL],
            Icon::PhoneOff,
            25.76,
            Color32::WHITE,
            Some(p.danger),
            "Hang up",
            live,
            None,
        );
    }
    buttons
}

fn fit(w: f32, h: f32, [iw, ih]: [usize; 2]) -> Box4 {
    let (iw, ih) = (iw.max(1) as f32, ih.max(1) as f32);
    let s = (w / iw).min(h / ih).max(0.);
    [(w - iw * s) / 2., (h - ih * s) / 2., iw * s, ih * s]
}

fn cover_uv([iw, ih]: [usize; 2], [w, h]: [f32; 2]) -> Box4 {
    if iw == 0 || ih == 0 || w <= 0. || h <= 0. {
        return [0., 0., 1., 1.];
    }
    let ratio = (w / h) / (iw as f32 / ih as f32);
    let x = (1. - ratio.min(1.)) / 2.;
    let y = (1. - ratio.recip().min(1.)) / 2.;
    [x, y, 1. - x, 1. - y]
}

/// Maximise the visible area while keeping the last row centred.
fn tile_grid(count: usize, [x, y, width, height]: Box4, gap: f32) -> Vec<Box4> {
    let mut best = None;
    let mut area = 0.;
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let w = (width - gap * (cols - 1) as f32) / cols as f32;
        let h = (height - gap * (rows - 1) as f32) / rows as f32;
        if w <= 0. || h <= 0. {
            continue;
        }
        let (w, h) = (w.min(h * TILE_ASPECT_MAX), h.min(w / TILE_ASPECT_MIN));
        if w * h > area {
            best = Some((cols, rows, w, h));
            area = w * h;
        }
    }
    let Some((cols, rows, w, h)) = best else {
        return vec![];
    };
    let top = y + (height - h * rows as f32 - gap * (rows - 1) as f32) / 2.;
    (0..count)
        .map(|i| {
            let row = i / cols;
            let n = cols.min(count - row * cols);
            let left = x + (width - w * n as f32 - gap * (n - 1) as f32) / 2.;
            [
                left + (i % cols) as f32 * (w + gap),
                top + row as f32 * (h + gap),
                w,
                h,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, paths::AppDirs, settings::Settings};
    const AREA: Box4 = [0., 32., 1180., 748.];

    fn app() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(root.path()), Settings::default());
        demo::populate(&mut app);
        app.locale = Locale::English;
        (root, app)
    }

    #[test]
    fn tiles_fill_the_room_without_overlapping() {
        let area = [0., 0., 1200., 600.];
        for n in 1..=MAX_TILES {
            let tiles = tile_grid(n, area, TILE_GAP);
            assert_eq!(tiles.len(), n);
            for (i, &[x, y, w, h]) in tiles.iter().enumerate() {
                assert!(x >= -0.5 && y >= -0.5 && x + w <= 1200.5 && y + h <= 600.5);
                assert!((TILE_ASPECT_MIN - 0.01..=TILE_ASPECT_MAX + 0.01).contains(&(w / h)));
                for &[l, t, a, b] in &tiles[i + 1..] {
                    assert!(l >= x + w || x >= l + a || t >= y + h || y >= t + b);
                }
            }
        }
        let two = tile_grid(2, area, TILE_GAP);
        assert_eq!(two[0][1], two[1][1]);
        let five = tile_grid(5, area, TILE_GAP);
        assert!((five[3][0] + five[4][0] + five[4][2] - 1200.).abs() < 0.5);
        assert!(tile_grid(0, area, TILE_GAP).is_empty());
        let used: f32 = tile_grid(3, [0., 0., 800., 700.], TILE_GAP)
            .iter()
            .map(|r| r[2] * r[3])
            .sum();
        assert!(used > 800. * 700. * 0.7);
    }

    #[test]
    fn a_members_picture_covers_their_tile_from_its_middle() {
        let [left, top, right, bottom] = cover_uv([1600, 900], [400., 300.]);
        assert_eq!((top, bottom), (0., 1.));
        assert!((left + right - 1.).abs() < 1e-6);
        assert!((right - left - 0.75).abs() < 1e-6);
        let [left, top, right, bottom] = cover_uv([720, 1280], [400., 300.]);
        assert_eq!((left, right), (0., 1.));
        assert!((top + bottom - 1.).abs() < 1e-6 && top > 0.);
    }

    #[test]
    fn visible_cameras_borrow_the_worker_frame_and_only_ours_is_mirrored() {
        let (_dir, mut app) = app();
        demo::call_sample(&mut app, false, true);
        assert_eq!(app.call_remote_frame.as_ref().unwrap().size, [540, 720]);
        for group in [false, true] {
            if group {
                demo::group_call_sample(&mut app, false, true);
            }
            let (view, pixels) = surface(&mut app, AREA);
            assert_eq!(pixels.len(), if group { 4 } else { 2 });
            assert_eq!(view.images.len(), pixels.len());
            let mut local = 0;
            for (placement, image) in view.images.iter().zip(pixels) {
                let [left, top, right, bottom] = placement.uv;
                let ours = Arc::ptr_eq(&image, app.call_local_frame.as_ref().unwrap());
                assert_eq!(left > right, ours);
                assert!(top < bottom);
                if ours {
                    local += 1;
                } else if group {
                    assert!(
                        app.call_member_frames
                            .values()
                            .any(|f| Arc::ptr_eq(f, &image))
                    );
                } else {
                    assert!(Arc::ptr_eq(app.call_remote_frame.as_ref().unwrap(), &image));
                }
            }
            assert_eq!(local, 1);
        }
        app.call_surface_hidden = true;
        assert!(surface(&mut app, AREA).1.is_empty());
    }

    #[test]
    fn native_buttons_keep_their_labels_and_obey_call_phase() {
        let (_dir, mut app) = app();
        demo::call_sample(&mut app, false, false);
        let (view, _) = surface(&mut app, AREA);
        for expected in [
            "Hide the call screen",
            "Full screen",
            "Mute",
            "Start video",
            "Turn the speaker off",
            "Choose a microphone",
            "Choose a camera",
            "Choose a speaker",
            "Hang up",
        ] {
            assert!(
                view.controls
                    .iter()
                    .any(|button| button.enabled && button.label == expected),
                "{expected}"
            );
        }
        let mute = view.controls.iter().find(|b| b.kind == Kind::Mute).unwrap();
        assert_eq!(&mute.rect[2..], &[CONTROL, CONTROL]);
        assert!(matches!(
            view.action(&view, &app, Kind::Mute as i32, -1),
            Some(Action::SetCallMuted(true))
        ));
        app.call_fullscreen = true;
        assert!(
            surface(&mut app, AREA)
                .0
                .controls
                .iter()
                .any(|b| b.label == "Exit full screen")
        );
        app.call_fullscreen = false;
        app.call_surface_hidden = true;
        let (bar, _) = surface(&mut app, AREA);
        assert_eq!(bar.controls[0].label, "Return to the call");
        assert!(matches!(
            bar.action(&bar, &app, Kind::Return as i32, -1),
            Some(Action::ReturnToCall)
        ));
        app.call.as_mut().unwrap().phase = CallPhase::Ended;
        assert!(surface(&mut app, AREA).0.controls.is_empty());
        app.call_surface_hidden = false;
        let (ended, _) = surface(&mut app, AREA);
        for k in [Kind::Mute, Kind::HangUp, Kind::SpeakerMenu] {
            assert!(!ended.controls.iter().find(|b| b.kind == k).unwrap().enabled);
        }
        demo::call_sample(&mut app, true, false);
        let (ringing, _) = surface(&mut app, AREA);
        assert_eq!(
            ringing
                .controls
                .iter()
                .map(|b| b.label.as_str())
                .collect::<Vec<_>>(),
            ["Decline", "Accept"]
        );
        assert!(matches!(
            ringing.action(&ringing, &app, Kind::Accept as i32, -1),
            Some(Action::AnswerCall)
        ));
        demo::group_call_sample(&mut app, true, false);
        let (ringing, _) = surface(&mut app, AREA);
        assert_eq!(ringing.status, "Group voice call from Jonas");
        assert_eq!(ringing.faces.len(), 4);
        demo::group_call_sample(&mut app, false, false);
        let (group, _) = surface(&mut app, AREA);
        assert!(
            !group
                .controls
                .iter()
                .any(|b| matches!(b.kind, Kind::Camera | Kind::CameraMenu))
        );
        assert!(group.tiles.last().unwrap().invited);
    }

    #[test]
    fn stale_device_picks_never_move_the_call_to_another_device_or_account() {
        let (_dir, mut app) = app();
        demo::call_sample(&mut app, false, false);
        app.call_devices.microphones = vec![crate::calls::AudioDevice {
            id: "original".into(),
            label: "Mic".into(),
        }];
        app.call.as_mut().unwrap().microphone = Some("original".into());
        let (first, _) = surface(&mut app, AREA);
        let kind = Kind::MicrophoneMenu as i32;
        let menu = first
            .controls
            .iter()
            .find(|b| b.kind as i32 == kind)
            .unwrap()
            .menu
            .as_ref()
            .unwrap();
        assert_eq!(menu.items, ["System default", "Mic"]);
        assert_eq!(menu.checked, 1);
        assert!(
            matches!(first.action(&first,&app,kind,1),Some(Action::SetCallMicrophone(Some(id))) if id=="original")
        );
        assert!(matches!(
            first.action(&first, &app, kind, 0),
            Some(Action::SetCallMicrophone(None))
        ));
        assert!(first.action(&first, &app, kind, 2).is_none());
        assert!(first.action(&first, &app, kind, -1).is_none());
        app.call_devices.microphones[0].id = "replacement".into();
        assert!(
            surface(&mut app, AREA)
                .0
                .action(&first, &app, kind, 1)
                .is_none()
        );
        app.call.as_mut().unwrap().generation += 1;
        assert!(
            first
                .action(&first, &app, Kind::HangUp as i32, -1)
                .is_none()
        );
        app.call.as_mut().unwrap().generation -= 1;
        app.call_account = AccountId::parse("2");
        assert!(
            first
                .action(&first, &app, Kind::HangUp as i32, -1)
                .is_none()
        );
    }
}
