//! The contract between the Rust core and the views written in Swift
//! (`swift/`), generated for Swift by UniFFI from these proc-macros.
//!
//! Plain data only: a snapshot goes to the view, events come back, and nothing
//! crosses that is not a string, a number, a list or a record of those. Swift
//! registers one host per view at start (`fs_swift_install`), Rust calls it
//! with the snapshot, and the view calls `label_manager_emit` for what the
//! person did. Both sides run on the main thread. Regenerate the committed
//! bindings with `scripts/swift-bindings` after changing anything here.
use crate::macos::label_manager;
use std::sync::{Arc, Mutex};

/// One label as the manager lists it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LabelRow {
    pub id: String,
    pub name: String,
    /// "3 chats", already worded for the language.
    pub count: String,
    /// `rrggbb`, no hash.
    pub hex: String,
}

/// Every word the sheet shows, already translated.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LabelManagerTexts {
    pub title: String,
    pub note: String,
    pub full: String,
    pub placeholder: String,
    pub create: String,
    pub empty: String,
    pub rename: String,
    pub delete: String,
    pub custom: String,
    pub close: String,
    /// The seven preset colours' spoken names, in the order the sheet draws them.
    pub colours: Vec<String>,
}

/// What the sheet draws. It is redrawn only when `signature` changes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LabelManagerSnapshot {
    pub full: bool,
    pub new_hex: String,
    pub name_limit: u32,
    pub labels: Vec<LabelRow>,
    pub signature: u64,
    pub texts: LabelManagerTexts,
}

/// What the person did in the sheet.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LabelManagerEvent {
    Create {
        name: String,
        hex: String,
    },
    Update {
        id: String,
        name: String,
        hex: String,
    },
    Delete {
        id: String,
    },
    Close,
}

impl From<LabelManagerEvent> for label_manager::Event {
    fn from(event: LabelManagerEvent) -> Self {
        match event {
            LabelManagerEvent::Create { name, hex } => Self::Create { name, hex },
            LabelManagerEvent::Update { id, name, hex } => Self::Update { id, name, hex },
            LabelManagerEvent::Delete { id } => Self::Delete(id),
            LabelManagerEvent::Close => Self::Close,
        }
    }
}

/// The Swift label manager, implemented on the other side.
#[uniffi::export(with_foreign)]
pub trait LabelManagerHost: Send + Sync {
    /// Shows or updates the sheet on the window of the `NSView` at `window`.
    /// Says whether it is up.
    fn present(&self, window: u64, snapshot: LabelManagerSnapshot) -> bool;
    /// Takes the sheet down, if it is up.
    fn dismiss(&self);
}

static LABEL_MANAGER: Mutex<Option<Arc<dyn LabelManagerHost>>> = Mutex::new(None);

#[uniffi::export]
pub fn register_label_manager(host: Arc<dyn LabelManagerHost>) {
    *LABEL_MANAGER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(host);
}

/// Reports what the person did in the Swift sheet; the app applies it next frame.
#[uniffi::export]
pub fn label_manager_emit(event: LabelManagerEvent) {
    label_manager::push(event.into());
}

/// A filter is already positioned by the scrolling chat list. The view
/// receives no chats, only the text and state of the six buttons.
#[derive(uniffi::Record)]
pub struct FilterChip {
    pub id: String,
    pub name: String,
    pub count: String,
    pub access: String,
    pub selected: bool,
    pub focused: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Positions are logical points relative to the row. Colours are 0xRRGGBBAA.
#[derive(uniffi::Record)]
pub struct FilterRowSnapshot {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub pixels_per_point: f64,
    pub hidden: bool,
    pub fade_left: f64,
    pub fade_right: f64,
    pub secondary: u32,
    pub accent: u32,
    pub selected_fill: u32,
    pub hover_fill: u32,
    pub edge: u32,
    pub chips: Vec<FilterChip>,
}

/// The filter row alone, for the existing offline demo screenshot compositor.
#[derive(uniffi::Record)]
pub struct FilterBitmap {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[uniffi::export(with_foreign)]
pub trait FilterRowHost: Send + Sync {
    fn present(&self, window: u64, snapshot: FilterRowSnapshot) -> bool;
    fn hide(&self);
    fn remove(&self);
    fn capture(&self) -> Option<FilterBitmap>;
}

static FILTER_ROW: std::sync::OnceLock<Arc<dyn FilterRowHost>> = std::sync::OnceLock::new();

#[uniffi::export]
pub fn register_filter_row(host: Arc<dyn FilterRowHost>) {
    let _ = FILTER_ROW.set(host);
}

#[uniffi::export]
pub fn filter_row_select(id: String) {
    crate::macos::labels::select_filter(id);
}

pub(crate) fn filter_row_host() -> &'static dyn FilterRowHost {
    install();
    FILTER_ROW
        .get()
        .expect("Swift registers the filter row")
        .as_ref()
}

unsafe extern "C" {
    /// Defined in `swift/LabelManager.swift`: registers the Swift hosts.
    fn fs_swift_install();
}

fn install() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    // SAFETY: both hosts are installed together on AppKit's main thread.
    INSTALL.call_once(|| unsafe { fs_swift_install() });
}

pub(crate) fn label_manager_host() -> Arc<dyn LabelManagerHost> {
    install();
    LABEL_MANAGER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .expect("Swift registers the label manager")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_swift_sheet_reports_becomes_the_apps_event() {
        let cases = [
            (
                LabelManagerEvent::Create {
                    name: "Work".into(),
                    hex: "22c55e".into(),
                },
                label_manager::Event::Create {
                    name: "Work".into(),
                    hex: "22c55e".into(),
                },
            ),
            (
                LabelManagerEvent::Update {
                    id: "label-1".into(),
                    name: "Home".into(),
                    hex: "ff3b30".into(),
                },
                label_manager::Event::Update {
                    id: "label-1".into(),
                    name: "Home".into(),
                    hex: "ff3b30".into(),
                },
            ),
            (
                LabelManagerEvent::Delete {
                    id: "label-2".into(),
                },
                label_manager::Event::Delete("label-2".into()),
            ),
            (LabelManagerEvent::Close, label_manager::Event::Close),
        ];
        for (from, to) in cases {
            assert_eq!(label_manager::Event::from(from), to);
        }
    }
}
