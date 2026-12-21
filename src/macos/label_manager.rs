//! The native Swift sheet owns fields, colour choice and focus.
//! Rust supplies snapshots and applies the original account-scoped actions.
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

#[cfg(feature = "demo")]
unsafe extern "C" {
    fn fs_label_manager_probe(step: i32, out: *mut u8, cap: usize) -> bool;
    fn fs_label_manager_snapshot(
        rgba: *mut *mut u8,
        width: *mut i32,
        height: *mut i32,
        x: *mut i32,
        y: *mut i32,
    ) -> bool;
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
pub(crate) fn push(event: Event) {
    with(|state| {
        state.events.push(event);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

fn hide() {
    crate::swift_bridge::label_manager_host().dismiss();
}

pub(crate) fn take_events(account: &AccountId) -> Vec<Event> {
    with(|state| {
        if state.owner.as_ref().is_some_and(|owner| owner != account) {
            state.events.clear();
        }
        std::mem::take(&mut state.events)
    })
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
/// dialog. Swift owns every frame of the sheet.
pub fn sync(app: &App, ctx: &Context, frame: &eframe::Frame) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
    let wanted = !app.app_lock.is_locked()
        && !app.media_overlay_up()
        && matches!(app.dialog, Some(Dialog::Labels))
        && crate::macos::labels::hosted(ctx);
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

        use crate::swift_bridge::{LabelManagerEvent, label_manager_emit};
        label_manager_emit(LabelManagerEvent::Create {
            name: "Work".into(),
            hex: "22c55e".into(),
        });
        label_manager_emit(LabelManagerEvent::Update {
            id: "label-1".into(),
            name: "Home".into(),
            hex: "ff3b30".into(),
        });
        label_manager_emit(LabelManagerEvent::Delete {
            id: "label-2".into(),
        });
        label_manager_emit(LabelManagerEvent::Close);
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
