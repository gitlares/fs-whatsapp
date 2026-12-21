//! Chat cursor navigation shared by the native transcript and window shortcuts.
//! Swift reports directions. Rust resolves pages and the visible album boundaries.

pub use crate::model::ListStep as Step;

/// Semantic input, before consulting the current viewport for page size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Previous,
    Next,
    First,
    Last,
    PageUp,
    PageDown,
}

impl Direction {
    /// HistoryText.navigation sends these values for event 42. Zero is a
    /// request to focus the list, not an instruction to move the cursor.
    pub(crate) fn from_native(value: i64) -> Option<Self> {
        Some(match value {
            1 => Self::Previous,
            2 => Self::Next,
            3 => Self::First,
            4 => Self::Last,
            5 => Self::PageUp,
            6 => Self::PageDown,
            _ => return None,
        })
    }

    pub(crate) fn resolve(self, page: impl FnOnce() -> usize) -> Step {
        match self {
            Self::Previous => Step::Previous,
            Self::Next => Step::Next,
            Self::First => Step::First,
            Self::Last => Step::Last,
            Self::PageUp => Step::PageUp(page()),
            Self::PageDown => Step::PageDown(page()),
        }
    }
}

/// New index for `step` in a list of `len` items from `current`; None for an
/// empty list. Without a cursor the list starts on its last (newest) item.
pub fn step(current: Option<usize>, len: usize, step: Step) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    // A cursor left past the end by removed items counts from the end.
    let Some(current) = current.map(|index| index.min(last)) else {
        return Some(last);
    };
    Some(match step {
        Step::Previous => current.saturating_sub(1),
        Step::Next => (current + 1).min(last),
        Step::First => 0,
        Step::Last => last,
        Step::PageUp(rows) => current.saturating_sub(rows.max(1)),
        Step::PageDown(rows) => current.saturating_add(rows.max(1)).min(last),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_message_navigation_only_requests_page_sizes_for_page_keys() {
        for (value, step) in [
            (1, Step::Previous),
            (2, Step::Next),
            (3, Step::First),
            (4, Step::Last),
            (5, Step::PageUp(7)),
            (6, Step::PageDown(7)),
        ] {
            let actual = Direction::from_native(value).unwrap().resolve(|| {
                assert!(value >= 5);
                7
            });
            assert_eq!(actual, step);
        }
        for value in [-1, 0, 7, i64::MAX] {
            assert_eq!(Direction::from_native(value), None);
        }
    }

    #[test]
    fn steps_clamp_and_handle_empty_lists() {
        assert_eq!(step(None, 0, Step::Next), None);
        assert_eq!(
            step(None, 5, Step::Next),
            Some(4),
            "no cursor starts at the newest"
        );
        assert_eq!(step(Some(0), 5, Step::Previous), Some(0));
        assert_eq!(step(Some(4), 5, Step::Next), Some(4));
        assert_eq!(step(Some(2), 5, Step::First), Some(0));
        assert_eq!(step(Some(2), 5, Step::Last), Some(4));
        assert_eq!(step(Some(4), 5, Step::PageUp(3)), Some(1));
        assert_eq!(step(Some(1), 5, Step::PageDown(10)), Some(4));
        assert_eq!(step(Some(1), 5, Step::PageDown(usize::MAX)), Some(4));
        assert_eq!(
            step(Some(9), 5, Step::Previous),
            Some(3),
            "a stale index is clamped first"
        );
    }
}
