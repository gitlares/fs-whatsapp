//! Shared presentation values for the native chat and rail views.

use crate::theme::Icon;

pub const AUTHOR_URL: &str = "https://github.com/gitlares";
/// Height of the rail's count badge, without its ring.
pub const ICON_BADGE_HEIGHT: f32 = 14.0;
/// The ring around the rail's count badge, in the colour behind it.
pub const ICON_BADGE_RING: f32 = 1.5;
/// The size of a message's text in FS Whats, every theme alike.
pub const MESSAGE_TEXT_SIZE: f32 = 13.5;
/// What an avatar without a picture shows on its coloured circle.
#[derive(Debug, PartialEq)]
pub(crate) enum Placeholder {
    Icon(Icon),
    Initials(String),
}

/// A group gets the people icon. A person known only by their number gets
/// the person icon: a number's first and last digits would read as a country
/// code they are not (#1209). Everyone else gets their initials.
pub(crate) fn placeholder(name: &str, id: &str) -> Placeholder {
    if crate::model::ChatKind::from_id(id) == crate::model::ChatKind::Group {
        Placeholder::Icon(Icon::Users)
    } else if crate::model::is_number_only(name) {
        Placeholder::Icon(Icon::User)
    } else {
        Placeholder::Initials(crate::util::initials(name))
    }
}
/// What a screen reader reads for a chip that counts unread chats: its name,
/// then how many chats under it are unread, in this language's own plural
/// form. The number is of chats, not of the messages inside them.
pub(crate) fn unread_chats_label(locale: crate::i18n::Locale, label: &str, count: usize) -> String {
    if count == 0 {
        return label.to_owned();
    }
    let unread = crate::i18n::ngettext(locale, "{} unread chat", "{} unread chats", count as u32)
        .replace("{}", &count.to_string());
    format!("{label}, {unread}")
}
/// How long a scrolling line rests at each end before it moves.
const SCROLL_REST: f64 = 3.0;
/// The average speed of a scrolling line crossing, in points a second.
const SCROLL_SPEED: f64 = 40.0;
/// Where a line `overflow` points wider than its room is `elapsed` seconds
/// after it appeared: how far it has moved left, and how long until it next
/// needs repainting. It rests at its start, eases across to its end, rests
/// there, and eases back, over and over.
pub fn scroll_offset(elapsed: f64, overflow: f32) -> (f32, Option<std::time::Duration>) {
    if overflow <= 0.0 {
        return (0.0, None);
    }
    let travel = f64::from(overflow) / SCROLL_SPEED;
    let cycle = 2.0 * (SCROLL_REST + travel);
    let phase = elapsed.max(0.0) % cycle;
    let crossing = |at: f64| {
        let t = (at / travel).clamp(0.0, 1.0);
        // Smoothstep: starts and stops gently, as fast as SCROLL_SPEED on average.
        (t * t * (3.0 - 2.0 * t)) as f32 * overflow
    };
    let rest = |left: f64| Some(std::time::Duration::from_secs_f64(left));
    if phase < SCROLL_REST {
        (0.0, rest(SCROLL_REST - phase))
    } else if phase < SCROLL_REST + travel {
        (
            crossing(phase - SCROLL_REST),
            Some(std::time::Duration::ZERO),
        )
    } else if phase < 2.0 * SCROLL_REST + travel {
        (overflow, rest(2.0 * SCROLL_REST + travel - phase))
    } else {
        let back = phase - 2.0 * SCROLL_REST - travel;
        (overflow - crossing(back), Some(std::time::Duration::ZERO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A person known only by their number gets the person icon, never two
    /// of its digits (#1209); names keep their initials and groups their icon.
    #[test]
    fn a_number_only_avatar_shows_the_person_icon() {
        let person = "4915123456789@s.whatsapp.net";
        for number in ["+49 151 23456789", "+1 (555) 010-4477", "+55∙∙∙∙∙∙∙∙12"] {
            assert_eq!(
                placeholder(number, person),
                Placeholder::Icon(Icon::User),
                "{number}"
            );
        }
        assert_eq!(
            placeholder("Ada Lovelace", person),
            Placeholder::Initials("AL".into())
        );
        assert_eq!(
            placeholder("Agent 47", person),
            Placeholder::Initials("A4".into()),
            "a name with digits is still a name"
        );
        assert_eq!(
            placeholder("+49 151 23456789", "120363000000000000@g.us"),
            Placeholder::Icon(Icon::Users)
        );
    }

    #[test]
    fn scrolling_text_rests_at_each_end_and_crosses_in_between() {
        use std::time::Duration;
        assert_eq!(scroll_offset(10.0, 0.0), (0.0, None));
        // 80 points over: two seconds each way, a ten-second round trip.
        let at = |seconds| scroll_offset(seconds, 80.0);
        assert_eq!(at(0.0), (0.0, Some(Duration::from_secs(3))));
        assert_eq!(at(2.0).0, 0.0);
        assert_eq!(
            at(4.0),
            (40.0, Some(Duration::ZERO)),
            "halfway at the midpoint"
        );
        assert!(at(3.2).0 < 80.0 * 0.1 / 2.0, "starts gently");
        assert_eq!(at(5.0), (80.0, Some(Duration::from_secs(3))));
        assert_eq!(at(7.5).0, 80.0);
        assert_eq!(at(9.0).0, 40.0, "halfway back");
        assert_eq!(at(10.0).0, 0.0, "a new round trip begins at the start");
        assert_eq!(at(14.0).0, 40.0);
    }
    /// A chip's count is of chats, and a screen reader hears it as such, in
    /// this language's own plural form. No catalog translates these yet, so
    /// the lookup answers English.
    #[test]
    fn a_chip_count_is_read_as_unread_chats_in_the_interface_language() {
        use crate::i18n::Locale;
        assert_eq!(unread_chats_label(Locale::Dutch, "All", 0), "All");
        for count in [1usize, 3] {
            let unread = crate::i18n::ngettext(
                Locale::Dutch,
                "{} unread chat",
                "{} unread chats",
                count as u32,
            )
            .replace("{}", &count.to_string());
            assert_eq!(
                unread_chats_label(Locale::Dutch, "Unread", count),
                format!("Unread, {unread}")
            );
        }
    }
}
