//! Direction decisions shared by plain text and the window. Layout and
//! glyph coordinates belong to the renderer.
use icu_properties::{CodePointMapData, props::BidiClass};
use unicode_bidi::Direction;

/// First strong character in the first paragraph, as used in text fields.
pub fn base_rtl(text: &str) -> bool {
    unicode_bidi::get_base_direction(text) == Direction::Rtl
}

/// Message alignment can be determined by a later paragraph.
pub fn message_rtl(text: &str) -> bool {
    unicode_bidi::get_base_direction_full(text) == Direction::Rtl
}

pub(crate) fn is_strong_rtl(c: char) -> bool {
    matches!(
        CodePointMapData::<BidiClass>::new().get(c),
        BidiClass::RightToLeft | BidiClass::ArabicLetter
    )
}

/// Characters with Unicode bidi class R or AL.
pub fn is_rtl(c: char) -> bool {
    is_strong_rtl(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_first_line_leaves_the_field_ltr_but_can_align_the_message_rtl() {
        assert!(!base_rtl("123\nשלום"));
        assert!(message_rtl("123\nשלום"));
        assert!(!message_rtl("!?!"));
    }
}
