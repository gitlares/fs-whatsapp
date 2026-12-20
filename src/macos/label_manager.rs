//! The label manager as a sheet over the window (`label_manager.m`), with the
//! system's own Liquid Glass behind it. Rust keeps the labels and applies every
//! change through the same account-scoped actions as the egui dialog. The
//! sheet owns the fields, colour choice and focus. Swift receives a snapshot
//! only on open or when the content changes. Headless fixtures and the demo
//! with FS_WHATS_EGUI_LABELS keep the egui reference.
use crate::{
    app::App,
    i18n::{gettext, ngettext},
    model::{AccountId, Dialog},
};
use egui::Context;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

#[repr(C)]
#[derive(Clone, Copy)]
struct FfiStr {
    ptr: *const u8,
    len: usize,
}

impl FfiStr {
    fn of(text: &str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }
}

#[repr(C)]
struct FfiLabel {
    id: FfiStr,
    name: FfiStr,
    count: FfiStr,
    rgb: [u8; 3],
}

/// Titles and notes the sheet shows, in the order `label_manager.m` reads them.
const TEXTS: usize = 17;

#[repr(C)]
struct FfiState {
    full: u8,
    new_rgb: [u8; 3],
    name_limit: u32,
    labels: *const FfiLabel,
    count: usize,
    signature: u64,
    text: [FfiStr; TEXTS],
}

type Notify = extern "C" fn(i32, *const u8, usize, *const u8, usize, *const u8, usize);

unsafe extern "C" {
    fn fs_label_manager(host: *mut c_void, state: *const FfiState, notify: Notify) -> bool;
    fn fs_label_manager_hide();
    #[cfg(feature = "demo")]
    fn fs_label_manager_probe(step: i32, out: *mut u8, cap: usize) -> bool;
    #[cfg(feature = "demo")]
    fn fs_label_manager_snapshot(
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
    #[cfg(feature = "demo")]
    fn fs_label_manager_free(rgba: *mut u8);
}

/// What the person did in the sheet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    Create {
        name: String,
        hex: String,
    },
    Update {
        id: String,
        name: String,
        hex: String,
    },
    Delete(String),
    Close,
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    events: Vec<Event>,
    live: bool,
    owner: Option<AccountId>,
    presented: Option<(usize, u64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// Whether the sheet is up, so the egui dialog stays out of its way.
pub(crate) fn live() -> bool {
    with(|state| state.live)
}

/// Queues an event as the sheet would, for tests of what the app does with it.
#[cfg(test)]
pub(crate) fn inject(event: Event) {
    with(|state| state.events.push(event));
}

/// Queues an event from the Swift sheet (`swift_bridge`), on the main thread.
#[cfg(feature = "swift")]
pub(crate) fn push(event: Event) {
    with(|state| {
        state.events.push(event);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

/// Whether the sheet is the one written in Swift: built with the `swift`
/// feature and asked for with `FS_WHATS_SWIFT_LABELS=1`. Otherwise `label_manager.m`.
#[cfg(feature = "swift")]
fn swift_sheet() -> bool {
    static SWIFT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SWIFT.get_or_init(|| std::env::var_os("FS_WHATS_SWIFT_LABELS").is_some())
}

/// Takes the sheet down, whichever one is up.
fn hide() {
    #[cfg(feature = "swift")]
    if swift_sheet() {
        crate::swift_bridge::label_manager_host().dismiss();
        return;
    }
    // SAFETY: closes the sheet this module opened, on the main thread.
    unsafe { fs_label_manager_hide() };
}

pub(crate) fn take_events(account: &AccountId) -> Vec<Event> {
    with(|state| {
        if state.owner.as_ref().is_some_and(|owner| owner != account) {
            state.events.clear();
        }
        std::mem::take(&mut state.events)
    })
}

fn text(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: AppKit keeps the UTF-8 string alive for this call only.
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
}

extern "C" fn notify(
    kind: i32,
    a: *const u8,
    alen: usize,
    b: *const u8,
    blen: usize,
    c: *const u8,
    clen: usize,
) {
    let (a, b, c) = (text(a, alen), text(b, blen), text(c, clen));
    with(|state| {
        match kind {
            1 => state.events.push(Event::Create { name: a, hex: b }),
            2 => state.events.push(Event::Update {
                id: a,
                name: b,
                hex: c,
            }),
            3 => state.events.push(Event::Delete(a)),
            4 => state.events.push(Event::Close),
            _ => return,
        }
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

fn rgb_of(hex: &str) -> [u8; 3] {
    let digits = hex.trim_start_matches('#');
    let channel = |at: usize| {
        digits
            .get(at..at + 2)
            .and_then(|d| u8::from_str_radix(d, 16).ok())
    };
    match (channel(0), channel(2), channel(4)) {
        (Some(r), Some(g), Some(b)) if digits.len() == 6 => [r, g, b],
        _ => [0x00, 0x7a, 0xff],
    }
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// The colours the manager offers, with their spoken names.
fn colour_names(locale: crate::i18n::Locale) -> [String; 7] {
    crate::ui::labels::PRESET_COLORS
        .map(|hex| crate::ui::labels::color_name(locale, hex).into_owned())
}

/// Called after layout: shows, updates or removes the sheet to match the
/// dialog. The first frame of the dialog still draws egui's, the next leaves
/// it to the sheet.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
    let wanted = matches!(app.dialog, Some(Dialog::Labels)) && crate::macos::labels::hosted(ctx);
    let Some(view) = host(frame) else {
        return;
    };
    let changed_account = with(|state| state.owner.as_ref().is_some_and(|id| id != &app.core.id));
    if !wanted || changed_account {
        if live() {
            hide();
        }
        with(|state| {
            state.live = false;
            state.owner = None;
            state.events.clear();
        });
        if !wanted {
            return;
        }
    }
    with(|state| {
        state.owner.get_or_insert_with(|| app.core.id.clone());
    });
    let locale = app.locale;
    let snapshot = fs_whats_core::labels::snapshot(&app.core);
    let mut hasher = DefaultHasher::new();
    snapshot.hash(&mut hasher);
    std::mem::discriminant(&locale).hash(&mut hasher);
    app.label_color.hash(&mut hasher);
    let signature = hasher.finish();
    let key = (view as usize, signature);
    if with(|state| state.live && state.presented == Some(key)) {
        return;
    }
    let colours = colour_names(locale);
    let texts = [
        gettext(locale, "Labels").into_owned(),
        gettext(
            locale,
            "Labels stay on this computer. They do not reach your phone or anyone you chat with.",
        )
        .into_owned(),
        gettext(locale, "You have {limit} labels, the most FS Whats keeps.")
            .replace("{limit}", &crate::archive::LABEL_LIMIT.to_string()),
        gettext(locale, "New label").into_owned(),
        gettext(locale, "Create").into_owned(),
        gettext(
            locale,
            "No labels yet. Create one above, then add chats to it from their right-click menu.",
        )
        .into_owned(),
        gettext(locale, "Rename or recolour").into_owned(),
        gettext(locale, "Delete this label. Its chats keep their messages.").into_owned(),
        gettext(locale, "Custom colour…").into_owned(),
        gettext(locale, "Close").into_owned(),
    ];
    debug_assert_eq!(texts.len() + colours.len(), TEXTS);
    #[cfg(feature = "swift")]
    if swift_sheet() {
        let data = swift_snapshot(
            &snapshot,
            locale,
            &app.label_color,
            texts,
            colours,
            signature,
        );
        let up = crate::swift_bridge::label_manager_host().present(view as u64, data);
        finish_sync(up, key, ctx);
        return;
    }
    // The C adapter borrows these strings for the duration of fs_label_manager.
    let counts: Vec<_> = snapshot
        .rows
        .iter()
        .map(|row| chat_count(locale, row.chats))
        .collect();
    let labels: Vec<FfiLabel> = snapshot
        .rows
        .iter()
        .zip(&counts)
        .map(|(row, count)| FfiLabel {
            id: FfiStr::of(row.id),
            name: FfiStr::of(row.name),
            count: FfiStr::of(count),
            rgb: rgb_of(row.color_hex),
        })
        .collect();
    let mut strings = [FfiStr::of(""); TEXTS];
    for (slot, string) in strings.iter_mut().zip(texts.iter().chain(&colours)) {
        *slot = FfiStr::of(string);
    }
    let state = FfiState {
        full: u8::from(snapshot.full),
        new_rgb: rgb_of(&app.label_color),
        name_limit: crate::archive::NAME_LIMIT as u32,
        labels: labels.as_ptr(),
        count: labels.len(),
        signature,
        text: strings,
    };
    // SAFETY: eframe owns the main-thread NSView. AppKit copies every string
    // during the call and retains only the static callback.
    let up = unsafe { fs_label_manager(view, &raw const state, notify) };
    finish_sync(up, key, ctx);
}

fn finish_sync(up: bool, key: (usize, u64), ctx: &Context) {
    let created = with(|state| {
        let created = up && !state.live;
        state.live = up;
        state.presented = up.then_some(key);
        created
    });
    if created {
        // The first frame drew egui's dialog; the next leaves it to the sheet.
        ctx.request_repaint();
    }
}

fn chat_count(locale: crate::i18n::Locale, count: usize) -> String {
    ngettext(locale, "{} chat", "{} chats", count as u32).replace("{}", &count.to_string())
}

/// Only the flat snapshot and display strings reach Swift. No window or App
/// reference is needed to format the rows.
#[cfg(feature = "swift")]
fn swift_snapshot(
    data: &fs_whats_core::labels::Snapshot<'_>,
    locale: crate::i18n::Locale,
    new_color: &str,
    texts: [String; 10],
    colours: [String; 7],
    signature: u64,
) -> crate::swift_bridge::LabelManagerSnapshot {
    use crate::swift_bridge::{LabelManagerSnapshot, LabelManagerTexts, LabelRow};
    let hex = |color: &str| {
        let [r, g, b] = rgb_of(color);
        format!("{r:02x}{g:02x}{b:02x}")
    };
    let [
        title,
        note,
        full,
        placeholder,
        create,
        empty,
        rename,
        delete,
        custom,
        close,
    ] = texts;
    LabelManagerSnapshot {
        full: data.full,
        new_hex: hex(new_color),
        name_limit: crate::archive::NAME_LIMIT as u32,
        labels: data
            .rows
            .iter()
            .map(|row| LabelRow {
                id: row.id.to_owned(),
                name: row.name.to_owned(),
                count: chat_count(locale, row.chats),
                hex: hex(row.color_hex),
            })
            .collect(),
        signature,
        texts: LabelManagerTexts {
            title,
            note,
            full,
            placeholder,
            create,
            empty,
            rename,
            delete,
            custom,
            close,
            colours: colours.into(),
        },
    }
}

/// Removes the sheet before the window goes.
pub fn close() {
    if live() && objc2::MainThreadMarker::new().is_some() {
        hide();
    }
    STATE.take();
}

/// Drives the sheet's own controls for the demo's checks and says what it
/// found. Never used by default.
#[cfg(feature = "demo")]
pub fn probe(step: i32) -> String {
    let mut out = [0u8; 160];
    // SAFETY: the buffer is as long as the capacity says.
    unsafe { fs_label_manager_probe(step, out.as_mut_ptr(), out.len()) };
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
        fs_label_manager_snapshot(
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
    unsafe { fs_label_manager_free(pixels) };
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
        notify(
            1,
            b"Work".as_ptr(),
            4,
            b"22c55e".as_ptr(),
            6,
            std::ptr::null(),
            0,
        );
        notify(
            2,
            b"label-1".as_ptr(),
            7,
            b"Home".as_ptr(),
            4,
            b"ff3b30".as_ptr(),
            6,
        );
        notify(
            3,
            b"label-2".as_ptr(),
            7,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
        notify(
            4,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
        );
        assert_eq!(
            take_events(&AccountId::first()),
            vec![
                Event::Create {
                    name: "Work".into(),
                    hex: "22c55e".into()
                },
                Event::Update {
                    id: "label-1".into(),
                    name: "Home".into(),
                    hex: "ff3b30".into()
                },
                Event::Delete("label-2".into()),
                Event::Close
            ]
        );
        assert!(take_events(&AccountId::first()).is_empty());
        close();
    }

    #[test]
    fn a_colour_reads_with_or_without_the_hash() {
        assert_eq!(rgb_of("#ff3b30"), [0xff, 0x3b, 0x30]);
        assert_eq!(rgb_of("34c759"), [0x34, 0xc7, 0x59]);
        assert_eq!(rgb_of("nope"), [0x00, 0x7a, 0xff]);
    }

    #[test]
    fn there_is_a_name_for_every_colour_the_sheet_offers() {
        let names = colour_names(crate::i18n::Locale::English);
        assert!(names.iter().all(|name| name != "Colour"), "{names:?}");
        assert_eq!(names.len(), 7);
    }

    #[test]
    fn pending_sheet_edits_do_not_follow_an_account_switch() {
        let owner = AccountId::first();
        with(|state| state.owner = Some(owner.clone()));
        inject(Event::Delete("label-1".into()));
        assert!(take_events(&AccountId("second".into())).is_empty());
        assert!(take_events(&owner).is_empty());
        STATE.take();
    }
}
