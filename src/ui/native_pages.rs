//! Shared AppKit list snapshots for Calls, Updates and Communities.
//! The layout host supplies window points and focus. Rows and activation
//! policy are independent of the layout engine, including in tests.
use std::path::PathBuf;

use crate::app::App;
use crate::macos::chat_list::{self as native, Row};
use crate::theme::{Icon, Palette};
use crate::ui::widgets;

/// The table's lists, each with a scroll position of its own.
pub(crate) const CALLS: u8 = 1;
pub(crate) const NEW_CALL: u8 = 4;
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

pub(super) struct Page {
    pub kind: u8,
    pub rows: Vec<Row>,
    pub selected: String,
    pub label: String,
}

impl Page {
    /// Submit an empty frame, hidden, on the first pass to create
    /// the table. The host retains it for a fallback until AppKit is ready.
    pub fn present(&mut self, app: &App, rect: [f32; 4], focus: bool) -> bool {
        let live = native::ready();
        let total = self.rows.len();
        native::submit(native::Frame {
            rect,
            hidden: !live,
            focus,
            offset: None,
            rows: if live {
                std::mem::take(&mut self.rows)
            } else {
                Vec::new()
            },
            start: 0,
            total: if live { total } else { 0 },
            selected: if live {
                std::mem::take(&mut self.selected)
            } else {
                String::new()
            },
            style: super::chats::native_style(&app.palette),
            icons: icons(),
            label: std::mem::take(&mut self.label),
            page: self.kind,
        });
        if live {
            native::mark_native();
        }
        live
    }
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
        avatar_fill: palette
            .avatar(crate::util::hue(chat))
            .to_srgba_unmultiplied(),
        name_rgba: palette.text.to_srgba_unmultiplied(),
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
