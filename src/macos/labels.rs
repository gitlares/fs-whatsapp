//! The chat list's chip rows (the built-in filters, then the labels) as AppKit
//! views of one type, the chat menu's labels as a native menu. Rust still
//! owns the labels, the selection and every action: `ui::labels` lays the chip
//! row out and scrolls it as before and describes each chip as plain data, one
//! transparent view draws them with CoreGraphics and answers the pointer, the
//! cursor and VoiceOver, and a click comes back as the label's id for the same
//! `Action::SelectLabel` the egui chip pushed. The row's background is the
//! window's own material, so the fade over the right edge is cut out of the
//! chips instead of painted over them.
use crate::model::AccountId;
use egui::{Context, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::c_void,
    hash::{Hash, Hasher},
};

/// The colours the chips paint with.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Style {
    pub text: [u8; 4],
    pub secondary: [u8; 4],
    pub accent: [u8; 4],
    pub selected_fill: [u8; 4],
    pub hover_fill: [u8; 4],
    pub edge: [u8; 4],
}

/// One chip, or the manage button, as the view draws it. Rectangles are in
/// egui points, in the window.
#[derive(Clone, Debug, PartialEq, Hash)]
pub(crate) struct Item {
    /// The label's id; empty for the manage button.
    pub id: String,
    pub manage: bool,
    pub selected: bool,
    /// Keyboard focus: drawn as the pointer's hover is.
    pub focus: bool,
    pub rect: [u32; 4],
    pub dot: Option<[u8; 4]>,
    pub name: String,
    pub count: String,
    pub tooltip: String,
    pub access: String,
    pub icon: &'static [u8],
}

/// Rectangles cross as hundredths of a point, so that equal layouts hash
/// equal and a repaint is asked for only when something moved.
pub(crate) fn pack(rect: Rect) -> [u32; 4] {
    let hundredths = |value: f32| (value * 100.0).round() as i32 as u32;
    [
        hundredths(rect.min.x),
        hundredths(rect.min.y),
        hundredths(rect.width()),
        hundredths(rect.height()),
    ]
}

fn unpack(rect: [u32; 4]) -> [f64; 4] {
    rect.map(|value| f64::from(value as i32) / 100.0)
}

/// Which chip row a frame is for: each has a view of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// The label chips, with the manage button.
    Labels = 0,
    /// The built-in filters: All, Unread, Private and the rest.
    Filters = 1,
}

const ROWS: [Row; 2] = [Row::Labels, Row::Filters];

/// What one frame asks of the view.
pub(crate) struct Frame {
    pub row: Row,
    /// The row's visible part: the view covers exactly this.
    pub rect: Rect,
    /// Laid out but not shown: egui draws the chips this frame.
    pub hidden: bool,
    /// The row scrolls on past its right edge.
    pub fade: Option<f32>,
    /// The row has scrolled away from its start.
    pub fade_left: Option<f32>,
    pub items: Vec<Item>,
    pub style: Style,
}

/// What the view or menu sent back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Click {
    /// A label's chip, by its id.
    Chip(String),
    /// A built-in filter's chip, by its id.
    Filter(String),
    Manage,
}

/// A choice in the chat menu's labels.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum LabelMenuChoice {
    Toggle { label: String },
    New,
    Manage,
}

/// One label in the chat menu.
#[derive(uniffi::Record)]
pub struct LabelMenuItem {
    pub id: String,
    pub name: String,
    pub rgba: u32,
    pub worn: bool,
}

// AppKit returns an opaque request number. Only Rust knows which account
// and chat the menu belongs to, even if the window changes while tracking.
struct MenuRequest {
    token: u64,
    account: AccountId,
    chat: String,
}

#[derive(Default)]
struct State {
    ctx: Option<Context>,
    clicks: Vec<Click>,
    menu: Option<MenuRequest>,
    choice: Option<(MenuRequest, LabelMenuChoice)>,
    pending: [Option<Frame>; 2],
    exists: [bool; 2],
    filter_frames: [Option<(usize, u64)>; 2],
    host: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn bridge() -> egui::Id {
    egui::Id::unique("native-labels-bridge")
}

/// Only live windows can host AppKit. Headless fixtures keep the egui chips.
pub fn begin(ctx: &Context) {
    ctx.data_mut(|data| data.insert_temp(bridge(), true));
    with(|state| {
        if state.ctx.is_none() {
            state.ctx = Some(ctx.clone());
        }
    });
}

/// Whether this window can host the chips and menu at all.
pub(crate) fn hosted(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(bridge()).unwrap_or(false))
}

/// Whether the row's view exists, so that a frame may leave the chips to it.
pub(crate) fn ready(row: Row) -> bool {
    with(|state| state.exists[row as usize])
}

/// Hands the view this frame's chips.
pub(crate) fn submit(frame: Frame) {
    with(|state| {
        let row = frame.row as usize;
        state.pending[row] = Some(frame);
    });
}

pub(crate) fn take_clicks() -> Vec<Click> {
    with(|state| std::mem::take(&mut state.clicks))
}

pub(crate) fn begin_menu(account: &AccountId, chat: &str) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    with(|state| {
        state.menu = Some(MenuRequest {
            token,
            account: account.clone(),
            chat: chat.to_owned(),
        })
    });
    token
}

pub(crate) fn finish_menu(token: u64, choice: Option<LabelMenuChoice>) {
    with(|state| {
        if state.menu.as_ref().is_none_or(|menu| menu.token != token) {
            return;
        }
        if let (Some(menu), Some(choice)) = (state.menu.take(), choice) {
            state.choice = Some((menu, choice));
            if let Some(ctx) = &state.ctx {
                ctx.request_repaint();
            }
        }
    });
}

pub(crate) fn take_choice(account: &AccountId) -> Option<(String, LabelMenuChoice)> {
    with(|state| state.choice.take())
        .filter(|(menu, _)| menu.account == *account)
        .map(|(menu, choice)| (menu.chat, choice))
}

/// Swift sends a filter or label id, or the manage action. Like other native
/// controls, these clicks are processed on the next frame.
pub(crate) fn push_click(click: Click) {
    with(|state| {
        state.clicks.push(click);
        if let Some(ctx) = &state.ctx {
            ctx.request_repaint();
        }
    });
}

fn signature(frame: &Frame) -> u64 {
    let mut hasher = DefaultHasher::new();
    frame.items.hash(&mut hasher);
    frame.style.hash(&mut hasher);
    hasher.finish()
}

fn host(frame: &eframe::Frame) -> Option<*mut c_void> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Called after layout: shows, moves or hides the views to match this frame.
pub fn sync(ctx: &Context, frame: &eframe::Frame, covered: bool) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let Some(view) = host(frame) else {
        return;
    };
    with(|state| state.host = view as usize);
    if covered {
        with(|state| state.pending.fill_with(|| None));
    }
    for row in ROWS {
        sync_row(ctx, view, row);
    }
}

fn mark_ready(ctx: &Context, slot: usize, ok: bool) {
    let created = with(|state| {
        let created = ok && !state.exists[slot];
        state.exists[slot] = ok;
        created
    });
    if created {
        // The first frame had to draw the chips itself; the next leaves them.
        ctx.request_repaint();
    }
}

fn filter_key(frame: &Frame, ppp: f32) -> u64 {
    let mut hash = DefaultHasher::new();
    signature(frame).hash(&mut hash);
    [
        frame.rect.min.x,
        frame.rect.min.y,
        frame.rect.max.x,
        frame.rect.max.y,
        frame.fade.unwrap_or_default(),
        frame.fade_left.unwrap_or_default(),
        ppp,
    ]
    .map(f32::to_bits)
    .hash(&mut hash);
    frame.hidden.hash(&mut hash);
    hash.finish()
}

fn filter_data(frame: Frame, ppp: f32) -> crate::swift_bridge::FilterRowSnapshot {
    use crate::swift_bridge::{FilterChip, FilterRowSnapshot};
    let x = f64::from(frame.rect.left());
    let y = f64::from(frame.rect.top());
    let style = frame.style;
    FilterRowSnapshot {
        x,
        y,
        width: frame.rect.width().into(),
        height: frame.rect.height().into(),
        pixels_per_point: ppp.into(),
        hidden: frame.hidden,
        fade_left: frame.fade_left.unwrap_or_default().into(),
        fade_right: frame.fade.unwrap_or_default().into(),
        text: u32::from_be_bytes(style.text),
        secondary: u32::from_be_bytes(style.secondary),
        accent: u32::from_be_bytes(style.accent),
        selected_fill: u32::from_be_bytes(style.selected_fill),
        hover_fill: u32::from_be_bytes(style.hover_fill),
        edge: u32::from_be_bytes(style.edge),
        chips: frame
            .items
            .into_iter()
            .map(|item| {
                let [left, top, width, height] = unpack(item.rect);
                FilterChip {
                    id: item.id,
                    name: item.name,
                    count: item.count,
                    access: item.access,
                    selected: item.selected,
                    focused: item.focus,
                    dot: item.dot.map(u32::from_be_bytes),
                    manage: item.manage,
                    tooltip: item.tooltip,
                    icon: item.icon.to_vec(),
                    x: left - x,
                    y: top - y,
                    width,
                    height,
                }
            })
            .collect(),
    }
}

fn sync_row(ctx: &Context, view: *mut c_void, row: Row) {
    let slot = row as usize;
    let pending = with(|state| state.pending[slot].take());
    let Some(frame) = pending else {
        if with(|state| state.filter_frames[slot].take().is_some()) {
            crate::swift_bridge::filter_row_host(row).hide();
        }
        return;
    };
    let ppp = ctx.pixels_per_point();
    let key = (view as usize, filter_key(&frame, ppp));
    // No new strings, records or cross-language calls on an unchanged frame.
    if with(|state| state.filter_frames[slot] == Some(key)) {
        return;
    }
    let ok =
        crate::swift_bridge::filter_row_host(row).present(view as u64, filter_data(frame, ppp));
    with(|state| state.filter_frames[slot] = ok.then_some(key));
    mark_ready(ctx, slot, ok);
}

/// Release the old window's repaint handle and the view before the shell reopens.
pub fn close() {
    let host = with(|state| std::mem::take(&mut state.host));
    if host != 0 && objc2::MainThreadMarker::new().is_some() {
        for row in ROWS {
            if with(|state| state.exists[row as usize]) {
                crate::swift_bridge::filter_row_host(row).remove();
            }
        }
    }
    STATE.take();
}

/// Pops the chat's labels as a native menu at the pointer, once this frame
/// returns. The choice comes back through [`take_choice`].
pub(crate) fn open_menu(
    account: &AccountId,
    chat: &str,
    labels: Vec<LabelMenuItem>,
    new: String,
    manage: String,
) {
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let token = begin_menu(account, chat);
    crate::swift_bridge::label_menu_host().present(token, labels, new, manage);
}

/// The chips as drawn, premultiplied RGBA at the window's pixel scale, with
/// their origin in the window's pixels. For the demo's screenshots only.
#[cfg(feature = "demo")]
pub fn snapshot() -> Vec<(image::RgbaImage, i64, i64)> {
    ROWS.into_iter().filter_map(snapshot_row).collect()
}

#[cfg(feature = "demo")]
fn snapshot_row(row: Row) -> Option<(image::RgbaImage, i64, i64)> {
    if !with(|state| state.exists[row as usize]) {
        return None;
    }
    let image = crate::swift_bridge::filter_row_host(row).capture()?;
    screenshot(image.rgba, image.width, image.height, image.x, image.y)
}

#[cfg(feature = "demo")]
fn screenshot(
    mut bytes: Vec<u8>,
    width: u32,
    height: u32,
    x: i32,
    y: i32,
) -> Option<(image::RgbaImage, i64, i64)> {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    let image = image::RgbaImage::from_raw(width, height, bytes)?;
    Some((image, i64::from(x), i64::from(y)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn item(selected: bool) -> Item {
        Item {
            id: "label-1".into(),
            manage: false,
            selected,
            focus: false,
            rect: pack(Rect::from_min_size(pos2(8.0, 8.0), vec2(80.0, 28.0))),
            dot: Some([1, 2, 3, 255]),
            name: "Work".into(),
            count: String::new(),
            tooltip: String::new(),
            access: "Work".into(),
            icon: &[],
        }
    }

    #[test]
    fn swift_filter_layout_tracks_clipping_visibility_style_and_scale() {
        let mut chip = item(true);
        chip.rect = pack(Rect::from_min_size(pos2(-4.5, 20.0), vec2(80.0, 28.0)));
        chip.count = "12".into();
        chip.focus = true;
        let mut row = Frame {
            row: Row::Filters,
            rect: Rect::from_min_size(pos2(8.0, 19.0), vec2(200.0, 30.0)),
            hidden: false,
            fade: Some(8.0),
            fade_left: None,
            items: vec![chip],
            style: Style::default(),
        };
        let before = filter_key(&row, 2.0);
        assert_ne!(before, filter_key(&row, 1.0));
        row.hidden = true;
        assert_ne!(before, filter_key(&row, 2.0));
        row.hidden = false;
        row.fade_left = Some(12.0);
        assert_ne!(before, filter_key(&row, 2.0));
        row.style.selected_fill = [22, 70, 10, 48];
        let data = filter_data(row, 2.0);
        assert_eq!(data.selected_fill, 0x16460a30);
        assert_eq!((data.fade_left, data.fade_right), (12.0, 8.0));
        let chip = &data.chips[0];
        assert_eq!(
            (chip.x, chip.y, chip.width, chip.height),
            (-12.5, 1.0, 80.0, 28.0)
        );
        assert!(chip.selected && chip.focused);
        assert_eq!(chip.count, "12");
    }

    #[test]
    fn swift_label_row_preserves_the_dot_and_manage_button() {
        let mut manage = item(false);
        manage.id.clear();
        manage.manage = true;
        manage.dot = None;
        manage.tooltip = "Manage labels".into();
        manage.icon = crate::theme::Icon::Plus.bytes();
        let data = filter_data(
            Frame {
                row: Row::Labels,
                rect: Rect::from_min_size(pos2(8.0, 8.0), vec2(160.0, 34.0)),
                hidden: false,
                fade: None,
                fade_left: None,
                items: vec![item(true), manage],
                style: Style::default(),
            },
            2.0,
        );
        assert_eq!(data.chips[0].dot, Some(0x010203ff));
        assert!(!data.chips[0].manage);
        let plus = &data.chips[1];
        assert!(plus.manage && plus.dot.is_none());
        assert_eq!(plus.tooltip, "Manage labels");
        assert_eq!(plus.icon, crate::theme::Icon::Plus.bytes());
    }

    #[test]
    fn a_changed_chip_changes_the_signature() {
        let frame = |items: Vec<Item>| Frame {
            row: Row::Labels,
            rect: Rect::NOTHING,
            hidden: false,
            fade: None,
            fade_left: None,
            items,
            style: Style::default(),
        };
        let a = signature(&frame(vec![item(false)]));
        assert_eq!(a, signature(&frame(vec![item(false)])));
        assert_ne!(a, signature(&frame(vec![item(true)])));
    }

    #[test]
    fn label_menu_responses_are_single_use_and_bound_to_the_original_account() {
        let a = AccountId("a".into());
        let b = AccountId("b".into());
        let old = begin_menu(&a, "chat");
        let current = begin_menu(&b, "chat");
        finish_menu(old, Some(LabelMenuChoice::Manage));
        assert_eq!(take_choice(&b), None);
        finish_menu(current, Some(LabelMenuChoice::New));
        assert_eq!(take_choice(&a), None);
        assert_eq!(take_choice(&b), None);

        let cancelled = begin_menu(&a, "chat");
        finish_menu(cancelled, None);
        finish_menu(cancelled, Some(LabelMenuChoice::New));
        assert_eq!(take_choice(&a), None);
        let token = begin_menu(&a, "chat");
        let toggle = LabelMenuChoice::Toggle {
            label: "label-2".into(),
        };
        crate::swift_bridge::label_menu_emit(token, Some(toggle.clone()));
        finish_menu(token, Some(LabelMenuChoice::New));
        assert_eq!(take_choice(&a), Some(("chat".into(), toggle)));
        assert_eq!(take_choice(&a), None);
    }

    #[test]
    fn what_the_view_sends_waits_for_the_next_frame() {
        close();
        push_click(Click::Chip("label-2".into()));
        push_click(Click::Manage);
        push_click(Click::Filter("1".into()));
        assert_eq!(
            take_clicks(),
            vec![
                Click::Chip("label-2".into()),
                Click::Manage,
                Click::Filter("1".into())
            ]
        );
        assert!(take_clicks().is_empty());
        close();
    }
}
