//! The pages in the list column (Calls, Updates, Communities, and the locked
//! folder) drawn by the same AppKit table as the chat list. Each page builds
//! plain rows exactly as its egui rows laid them out, hands them to
//! `macos::chat_list`, and turns the clicks that come back into the actions the
//! egui rows pushed. Headless fixtures never host the table, so the egui rows
//! remain the reference. In the demo, `FS_WHATS_EGUI_PAGES=1` draws them.
use std::path::PathBuf;

use egui::{Color32, Rect, Sense};

use crate::app::App;
use crate::macos::chat_list::{self as native, ListEvent, Row};
use crate::theme::{Icon, Palette};
use crate::ui::focus::{Stop, TabStop};
use crate::ui::widgets;

/// The table's lists, each with a scroll position of its own.
pub(crate) const CALLS: u8 = 1;
pub(crate) const UPDATES: u8 = 2;
pub(crate) const COMMUNITIES: u8 = 3;

/// Indexes into the icons the table is handed, as `FSIconCount` in `chat_list.h`.
pub(crate) mod icon {
    pub const PHONE_MISSED: u8 = 5;
    pub const PHONE_OUTGOING: u8 = 6;
    pub const PHONE_INCOMING: u8 = 7;
    pub const PHONE: u8 = 8;
    pub const VIDEO: u8 = 9;
}

/// The icons every list of the table is handed, in the order `chat_list.h` names.
pub(crate) fn icons() -> [&'static [u8]; native::ICONS] {
    [
        Icon::Users.bytes(),
        Icon::User.bytes(),
        Icon::Timer.bytes(),
        Icon::VolumeX.bytes(),
        Icon::Pin.bytes(),
        Icon::PhoneMissed.bytes(),
        Icon::PhoneOutgoing.bytes(),
        Icon::PhoneIncoming.bytes(),
        Icon::Phone.bytes(),
        Icon::Video.bytes(),
        Icon::ChevronRight.bytes(),
        Icon::Bell.bytes(),
        Icon::Link.bytes(),
    ]
}

/// The icon index the table's rows name `icon` by, plus one (0 is none).
pub(crate) fn glyph_of(icon: Icon) -> u8 {
    match icon {
        Icon::PhoneMissed => icon::PHONE_MISSED + 1,
        Icon::PhoneOutgoing => icon::PHONE_OUTGOING + 1,
        Icon::PhoneIncoming => icon::PHONE_INCOMING + 1,
        Icon::Video => icon::VIDEO + 1,
        Icon::Phone => icon::PHONE + 1,
        _ => 0,
    }
}

pub(crate) fn rgba(color: Color32) -> [u8; 4] {
    color.to_srgba_unmultiplied()
}

/// What a page asked of the table this frame: where it goes and what came back.
pub(crate) struct Host {
    rect: Rect,
    pub events: Vec<ListEvent>,
}

/// Whether this frame can hand the page to the table, with the clicks that
/// reached it since the last frame. `None` leaves the page to egui's rows.
pub(crate) fn begin(app: &App, ui: &egui::Ui) -> Option<Host> {
    #[cfg(feature = "demo")]
    if std::env::var_os("FS_WHATS_EGUI_PAGES").is_some() {
        return None;
    }
    let ctx = ui.ctx().clone();
    if !native::hosted(&ctx) {
        return None;
    }
    let rect = ui.available_rect_before_wrap();
    let usable = ui.is_enabled()
        && rect.width() > 1.0
        && rect.height() > 1.0
        && ui.clip_rect().contains_rect(rect)
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.app_lock.is_locked();
    if !usable {
        return None;
    }
    let list_id = native::focus_id();
    let mut events = Vec::new();
    for event in native::take_events() {
        match event {
            ListEvent::Focus(true) => ctx.memory_mut(|memory| memory.request_focus(list_id)),
            ListEvent::Focus(false) => ctx.memory_mut(|memory| {
                if memory.has_focus(list_id) {
                    memory.surrender_focus(list_id);
                }
            }),
            event @ (ListEvent::Open(_) | ListEvent::Button(_)) => events.push(event),
            // The pages have no menus, no arrow navigation and no typing.
            _ => {}
        }
    }
    Some(Host { rect, events })
}

/// Hands the table this page's rows. Returns whether the table took the page:
/// when it is not up yet, or a popup must draw over it, egui draws this frame.
pub(crate) fn finish(
    app: &App,
    ui: &mut egui::Ui,
    host: &Host,
    page: u8,
    rows: Vec<Row>,
    selected: String,
    label: String,
) -> bool {
    let ctx = ui.ctx().clone();
    if egui::Popup::is_any_open(&ctx) {
        return false;
    }
    let live = native::ready();
    let list_id = native::focus_id();
    let focus = ctx.memory(|memory| memory.has_focus(list_id));
    let total = rows.len();
    native::submit(native::Frame {
        rect: host.rect,
        hidden: !live,
        focus,
        offset: None,
        rows,
        start: 0,
        total,
        selected,
        style: super::chats::native_style(&app.palette),
        icons: icons(),
        label,
        page,
    });
    if !live {
        return false;
    }
    native::mark_native();
    let response = ui.interact(host.rect, list_id, Sense::focusable_noninteractive());
    ui.advance_cursor_after_rect(host.rect);
    response.tab_stop(Stop::ChatList);
    true
}

/// A row with the avatar of `chat` filled in as `paint_avatar` draws it: the
/// picture, else initials or the group or person icon.
pub(crate) fn avatar_row(
    palette: &Palette,
    id: String,
    title: &str,
    chat: &str,
    picture: Option<PathBuf>,
) -> Row {
    let mut row = Row {
        id,
        picture: picture
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        avatar_fill: rgba(palette.avatar(crate::util::hue(chat))),
        name_rgba: rgba(palette.text),
        title: title.to_owned(),
        ..Default::default()
    };
    match widgets::placeholder(title, chat) {
        widgets::Placeholder::Icon(Icon::Users) => row.placeholder = 1,
        widgets::Placeholder::Icon(_) => row.placeholder = 2,
        widgets::Placeholder::Initials(initials) => row.initials = initials,
    }
    row
}

/// The text of a row's unread count as the chat rows write it.
pub(crate) fn badge_text(count: u32) -> String {
    if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_table_matches_the_native_one() {
        let icons = icons();
        assert_eq!(icons.len(), native::ICONS);
        assert!(icons.iter().all(|bytes| !bytes.is_empty()));
        // The call glyphs are the indexes the table draws them by.
        assert_eq!(glyph_of(Icon::PhoneMissed), icon::PHONE_MISSED + 1);
        assert_eq!(glyph_of(Icon::Video), icon::VIDEO + 1);
        assert_eq!(glyph_of(Icon::Link), 0);
        assert_eq!(
            icons[usize::from(icon::PHONE_OUTGOING)],
            Icon::PhoneOutgoing.bytes()
        );
        assert_eq!(icons[usize::from(icon::PHONE)], Icon::Phone.bytes());
    }

    #[test]
    fn counts_over_ninety_nine_are_capped() {
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(99), "99");
        assert_eq!(badge_text(100), "99+");
    }
}
