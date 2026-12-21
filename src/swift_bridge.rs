//! The contract between the Rust core and the views written in Swift
//! (`swift/`), generated for Swift by UniFFI from these proc-macros.
//!
//! Plain data only: a snapshot goes to the view, events come back, and nothing
//! crosses that is not a string, a number, a list or a record of those. Swift
//! registers one host per view at start (`fs_swift_install`), Rust calls it
//! with the snapshot, and the view calls `label_manager_emit` for what the
//! person did. Both sides run on the main thread. Regenerate the committed
//! bindings with `scripts/swift-bindings` after changing anything here.
use crate::macos::{label_manager, labels};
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

/// A menu is requested only on click. No account or chat identifier crosses
/// the bridge, and closing without a selection returns None.
#[uniffi::export(with_foreign)]
pub trait LabelMenuHost: Send + Sync {
    fn present(
        &self,
        token: u64,
        items: Vec<labels::LabelMenuItem>,
        new_title: String,
        manage_title: String,
    );
}

static LABEL_MENU: std::sync::OnceLock<Arc<dyn LabelMenuHost>> = std::sync::OnceLock::new();

#[uniffi::export]
pub fn register_label_menu(host: Arc<dyn LabelMenuHost>) {
    let _ = LABEL_MENU.set(host);
}

pub(crate) fn label_menu_host() -> &'static dyn LabelMenuHost {
    install();
    LABEL_MENU
        .get()
        .expect("Swift registers the label menu")
        .as_ref()
}

#[uniffi::export]
pub fn label_menu_emit(token: u64, choice: Option<labels::LabelMenuChoice>) {
    labels::finish_menu(token, choice);
}

/// The row's index identifies its action. Children refer to the index of
/// an earlier parent. A blank title is a separator, even inside a submenu.
#[derive(uniffi::Record, Default)]
pub struct ChatMenuItem {
    pub title: String,
    pub symbol: String,
    pub enabled: bool,
    pub checked: bool,
    pub rgba: Option<u32>,
    pub parent: Option<u32>,
}

#[uniffi::export(with_foreign)]
pub trait ChatMenuHost: Send + Sync {
    fn present(&self, token: u64, items: Vec<ChatMenuItem>, x: f64, y: f64);
}

static CHAT_MENU: std::sync::OnceLock<Arc<dyn ChatMenuHost>> = std::sync::OnceLock::new();

#[uniffi::export]
pub fn register_chat_menu(host: Arc<dyn ChatMenuHost>) {
    let _ = CHAT_MENU.set(host);
}

pub(crate) fn chat_menu_host() -> &'static dyn ChatMenuHost {
    install();
    CHAT_MENU
        .get()
        .expect("Swift registers the chat menu")
        .as_ref()
}

#[uniffi::export]
pub fn chat_menu_emit(token: u64, index: Option<u32>) {
    crate::macos::chat_list::finish_menu(token, index);
}

/// The actions, message body and identifiers stay in Rust. An empty title
/// represents a separator and still occupies its slot in the action list.
#[derive(uniffi::Record)]
pub struct HistoryMenuItem {
    pub title: String,
    pub enabled: bool,
}

#[uniffi::export(with_foreign)]
pub trait HistoryMenuHost: Send + Sync {
    fn remember_click(&self);
    fn choose(&self, items: Vec<HistoryMenuItem>, probe: bool) -> Option<u32>;
}

static HISTORY_MENU: std::sync::OnceLock<Arc<dyn HistoryMenuHost>> = std::sync::OnceLock::new();

#[uniffi::export]
pub fn register_history_menu(host: Arc<dyn HistoryMenuHost>) {
    let _ = HISTORY_MENU.set(host);
}

pub(crate) fn history_menu_host() -> &'static dyn HistoryMenuHost {
    install();
    HISTORY_MENU
        .get()
        .expect("Swift registers the history menu")
        .as_ref()
}

/// One built-in filter, custom label or manage button. Only the chip's
/// display data and identifier cross the bridge.
#[derive(uniffi::Record)]
pub struct FilterChip {
    pub id: String,
    pub name: String,
    pub count: String,
    pub access: String,
    pub selected: bool,
    pub focused: bool,
    pub dot: Option<u32>,
    pub manage: bool,
    pub tooltip: String,
    pub icon: Vec<u8>,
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
    pub text: u32,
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

type RowHost = Arc<dyn FilterRowHost>;
static FILTER_ROWS: std::sync::OnceLock<[RowHost; 2]> = std::sync::OnceLock::new();

#[uniffi::export]
pub fn register_filter_rows(filters: Arc<dyn FilterRowHost>, labels: Arc<dyn FilterRowHost>) {
    // Indexed by labels::Row. Each row has independent scroll and hover state.
    let _ = FILTER_ROWS.set([labels, filters]);
}

#[uniffi::export]
pub fn filter_row_select(id: String) {
    labels::push_click(labels::Click::Filter(id));
}

/// A missing identifier is the plus button at the end of the label row.
#[uniffi::export]
pub fn label_row_select(id: Option<String>) {
    labels::push_click(id.map_or(labels::Click::Manage, labels::Click::Chip));
}

pub(crate) fn filter_row_host(row: labels::Row) -> &'static dyn FilterRowHost {
    install();
    FILTER_ROWS.get().expect("Swift registers both chip rows")[row as usize].as_ref()
}

unsafe extern "C" {
    /// Defined in `swift/LabelManager.swift`: registers the Swift hosts.
    fn fs_swift_install();
}

fn install() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    // SAFETY: the hosts are installed together on AppKit's main thread.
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
