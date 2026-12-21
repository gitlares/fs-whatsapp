//! Clock-based animation cadence shared by the visible hosts. No timer
//! belongs to a view. The host coalesces the earliest outstanding wakeup.

use std::time::Duration;

use crate::app::EventHost;

/// Ten steps per second for VoiceOver and other assistive clients.
pub const STEP: Duration = Duration::from_millis(100);

/// Advance a decorative animation from its own clock after restoring the
/// window. Playback and network deadlines are scheduled independently.
pub fn request_frame_after(host: &impl EventHost, delay: Duration) {
    if !host.visible_session() || host.minimized() || delay == Duration::MAX {
        return;
    }
    // A slow animation already meets the limit. Avoid probing the
    // accessibility tree when the result would make no difference.
    let wait = if delay < STEP && host.stepped_motion() {
        STEP
    } else {
        delay
    };
    host.wake_after(wait);
}

pub fn request_frame(host: &impl EventHost) {
    request_frame_after(host, Duration::ZERO);
}

/// Leave an idle text cursor visible instead of repainting it indefinitely.
const CURSOR_BLINK_IDLE: f64 = 5.0;

#[derive(Clone, Default)]
pub(crate) struct CursorActivity {
    focus: Option<u64>,
    last_input: Option<f64>,
}

impl CursorActivity {
    pub(crate) fn blinking(&mut self, now: f64, focus: Option<u64>, input: bool) -> bool {
        if focus.is_none() {
            self.focus = None;
            self.last_input = None;
            return false;
        }
        if input || self.focus != focus || self.last_input.is_none() {
            self.focus = focus;
            self.last_input = Some(now);
        }
        now - self.last_input.unwrap_or(now) < CURSOR_BLINK_IDLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_cursor_stays_visible_and_resumes_on_input_or_focus_change() {
        let first = 1;
        let second = 2;
        let mut activity = CursorActivity::default();
        assert!(!activity.blinking(0.0, None, false));
        assert!(activity.blinking(1.0, Some(first), false));
        assert!(activity.blinking(5.9, Some(first), false));
        assert!(!activity.blinking(6.0, Some(first), false));
        assert!(activity.blinking(7.0, Some(first), true));
        assert!(!activity.blinking(12.0, Some(first), false));
        assert!(activity.blinking(12.0, Some(second), false));
        assert!(!activity.blinking(13.0, None, false));
        assert!(activity.blinking(30.0, Some(second), false));
    }
}
