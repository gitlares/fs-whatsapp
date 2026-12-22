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
