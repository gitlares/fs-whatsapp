//! The window's dialogs as system sheets (`sheet.m`). `ui::native_dialogs`
//! describes the open dialog as a [`Spec`]; this module sends it to AppKit as
//! JSON, once per change, and queues what the person does as [`Event`]s that
//! `ui::native_dialogs::apply` turns into the same `Action`s the egui dialog
//! pushed. The sheet is an `NSAlert`, so the system gives it Liquid Glass and
//! decides the transparency. Headless fixtures, the demo with
//! `FS_WHATS_EGUI_DIALOGS` and any window that cannot host AppKit keep the egui
//! dialogs, which stay the reference.
use egui::Context;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::HashMap, ffi::c_void};

/// How a button looks and answers the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Return presses it.
    Primary,
    /// Red; Return presses Cancel instead.
    Destructive,
    Normal,
    /// Escape presses it.
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Button {
    pub title: String,
    pub role: Role,
    pub enabled: bool,
}

impl Button {
    pub fn new(title: impl Into<String>, role: Role) -> Self {
        Self {
            title: title.into(),
            role,
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Field {
    pub id: String,
    pub placeholder: String,
    pub initial: String,
    pub secure: bool,
    /// Text before the field, such as the plus of a phone number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    /// Moving it sets the field back to `initial`, as after a refused code.
    pub generation: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub value: bool,
    pub enabled: bool,
}

/// One row of a picker's list.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// A picture on disk, when there is one.
    pub avatar: String,
    /// What the colour of the initial's circle comes from.
    pub seed: String,
    pub checked: bool,
    /// A full list leaves the unchecked rows out of reach.
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Picker {
    pub placeholder: String,
    /// The search text the field starts with.
    pub search: String,
    pub rows: Vec<Row>,
    pub empty: String,
}

/// Everything one sheet shows. The same `key` keeps the sheet up and updates
/// what can change (buttons, error and status lines, the list); another key
/// replaces it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Spec {
    pub key: String,
    pub title: String,
    pub paragraphs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A status line with a spinner, such as "Checking the number…".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<String>,
    /// A quiet note under the controls.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub fields: Vec<Field>,
    pub checks: Vec<Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picker: Option<Picker>,
    pub buttons: Vec<Button>,
}

/// What the sheet reported: the person pressed a button (by its index in
/// `Spec::buttons`), changed a field, searched, toggled a row, or dismissed it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Event {
    pub kind: String,
    /// The `Spec::key` of the sheet that sent it.
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub row: String,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub fields: HashMap<String, String>,
    #[serde(default)]
    pub checks: HashMap<String, bool>,
}

type Notify = extern "C" fn(*const u8, usize);

unsafe extern "C" {
    fn fs_sheet(host: *mut c_void, json: *const u8, len: usize, notify: Notify) -> bool;
    fn fs_sheet_hide();
    #[cfg(feature = "demo")]
    fn fs_sheet_probe(step: i32, arg: i32, out: *mut u8, cap: usize) -> bool;
    #[cfg(feature = "demo")]
    fn fs_sheet_snapshot(
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_sheet_free(rgba: *mut u8);
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    events: Vec<Event>,
    live: bool,
    /// Whether this window can host a sheet, set by `begin` on every frame.
    hosted: bool,
    /// Bumped to empty the fields that carry it.
    generation: u32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn bridge() -> egui::Id {
    egui::Id::unique("native-sheet-bridge")
}

/// Marks the live window as able to host sheets. Headless fixtures never call
/// it, so their dialogs stay egui's.
pub fn begin(ctx: &Context) {
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_DIALOGS").is_some() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        state.hosted = true;
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether sheets can be hosted, so the egui dialog stays out of the way from
/// its first frame.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

/// The generation fields carry; `reset_fields` moves it.
pub(crate) fn generation() -> u32 {
    with(|state| state.generation)
}

/// Empties the fields that carry the generation, on the sheet's next update.
pub(crate) fn reset_fields() {
    with(|state| state.generation = state.generation.wrapping_add(1));
}

pub(crate) fn live() -> bool {
    with(|state| state.live)
}

pub(crate) fn take_events() -> Vec<Event> {
    with(|state| std::mem::take(&mut state.events))
}

/// Queues an event as the sheet would, for tests of what the app does with it.
#[cfg(test)]
pub(crate) fn inject(event: Event) {
    with(|state| state.events.push(event));
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Reads one event from the bytes AppKit sent, and queues it.
fn receive(bytes: &[u8]) {
    let Ok(event) = serde_json::from_slice::<Event>(bytes) else {
        return;
    };
    with(|state| {
        state.events.push(event);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

extern "C" fn notify(json: *const u8, len: usize) {
    if json.is_null() {
        return;
    }
    // SAFETY: AppKit keeps the buffer alive for this call only.
    receive(unsafe { std::slice::from_raw_parts(json, len) });
}

/// Called after layout: shows, updates or removes the sheet to match the open
/// dialog (`spec`, `None` when the dialog is not one the sheet draws).
pub fn sync(spec: Option<&Spec>, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    let hosted = with(|state| state.hosted);
    let Some(spec) = spec.filter(|_| hosted) else {
        if live() {
            // SAFETY: closes the sheet this module opened, on the main thread.
            unsafe { fs_sheet_hide() };
            with(|state| state.live = false);
        }
        return;
    };
    let Ok(json) = serde_json::to_vec(spec) else {
        return;
    };
    // SAFETY: eframe owns the main-thread NSView. AppKit copies the bytes
    // during the call and retains only the static callback.
    let up = unsafe { fs_sheet(view, json.as_ptr(), json.len(), notify) };
    let created = with(|state| {
        let created = up && !state.live;
        state.live = up;
        created
    });
    if created {
        ctx.request_repaint();
    }
}

/// Removes the sheet before the window goes.
pub fn close() {
    if live() && objc2::MainThreadMarker::new().is_some() {
        // SAFETY: closes the sheet this module opened, on the main thread.
        unsafe { fs_sheet_hide() };
    }
    STATE.take();
}

/// Drives the sheet's own controls for the demo's checks and says what it
/// found. Never used by default.
#[cfg(feature = "demo")]
pub fn probe(step: i32, arg: i32) -> String {
    let mut out = [0u8; 400];
    // SAFETY: the buffer is as long as the capacity says.
    unsafe { fs_sheet_probe(step, arg, out.as_mut_ptr(), out.len()) };
    let end = out.iter().position(|&byte| byte == 0).unwrap_or(out.len());
    String::from_utf8_lossy(&out[..end]).into_owned()
}

/// The sheet's own pixels with their origin in the window's pixels. For the
/// demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Option<(image::RgbaImage, i64, i64)> {
    let (mut pixels, mut width, mut height, mut x, mut y) = (std::ptr::null_mut(), 0, 0, 0, 0);
    // SAFETY: the pointers name locals; the buffer is freed below.
    let drawn = unsafe {
        fs_sheet_snapshot(
            &raw mut pixels,
            &raw mut width,
            &raw mut height,
            &raw mut x,
            &raw mut y,
        )
    };
    if !drawn || pixels.is_null() {
        return None;
    }
    // SAFETY: AppKit allocated width * height * 4 bytes.
    let mut bytes =
        unsafe { std::slice::from_raw_parts(pixels, width as usize * height as usize * 4) }
            .to_vec();
    // SAFETY: the buffer came from the call above.
    unsafe { fs_sheet_free(pixels) };
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let image = image::RgbaImage::from_raw(width as u32, height as u32, bytes)?;
    Some((image, i64::from(x), i64::from(y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_sheet_sends_waits_for_the_next_frame() {
        close();
        let json = br#"{"kind":"button","index":1,"fields":{"phone":"1555"},"checks":{"phone":true},"search":"ma"}"#;
        notify(json.as_ptr(), json.len());
        let toggled = br#"{"kind":"toggle","row":"a@s.whatsapp.net"}"#;
        notify(toggled.as_ptr(), toggled.len());
        notify(b"not json".as_ptr(), 8);
        notify(std::ptr::null(), 0);
        let events = take_events();
        assert_eq!(events.len(), 2, "bad payloads are dropped");
        assert_eq!(events[0].kind, "button");
        assert_eq!(events[0].index, 1);
        assert_eq!(events[0].fields["phone"], "1555");
        assert!(events[0].checks["phone"]);
        assert_eq!(events[0].search, "ma");
        assert_eq!(events[1].row, "a@s.whatsapp.net");
        assert!(take_events().is_empty());
        close();
    }

    #[test]
    fn a_spec_serialises_for_appkit() {
        let spec = Spec {
            key: "unlink".into(),
            title: "Unlink?".into(),
            buttons: vec![
                Button::new("Unlink", Role::Destructive),
                Button::new("Cancel", Role::Cancel).enabled(false),
            ],
            ..Default::default()
        };
        let json = serde_json::to_value(&spec).unwrap();
        assert_eq!(json["buttons"][0]["role"], "destructive");
        assert_eq!(json["buttons"][1]["enabled"], false);
        assert!(json.get("error").is_none() && json.get("picker").is_none());
    }

    #[test]
    fn the_egui_dialog_stays_without_a_window_to_host_the_sheet() {
        assert!(!live());
        assert!(!hosted(&Context::default()));
    }
}
