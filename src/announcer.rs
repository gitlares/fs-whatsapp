//! One native VoiceOver notification per nonempty frame. No view or live
//! region retains the last announcement after it has been posted.
use std::time::{Duration, Instant};

/// How long an announcement waits to be spoken: as long as an info toast
/// stays on screen. Nothing is spoken while the window is hidden.
/// Stale items are dropped on return, except for errors which stay
/// on screen until dismissed.
const FRESH: Duration = crate::app::INFO_TOAST_LIFETIME;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// A new message in the open chat.
    Message,
    /// Someone started typing or recording in the open chat.
    Typing,
    /// One of our messages was sent or could not be.
    Sent,
    /// Connection and history state.
    Status,
    /// A confirmation shown as a toast.
    Toast,
    /// Errors: read before anything else waiting.
    Error,
}

/// Whether a `category` item said at `at` is still worth speaking `now`.
fn fresh(category: Category, at: Instant, now: Instant) -> bool {
    category == Category::Error || now.saturating_duration_since(at) < FRESH
}

impl Category {
    /// Categories hidden while locked: messages and typing reveal who wrote
    /// or what, and toasts, errors included, are not drawn on the lock
    /// screen and can name a contact or an account.
    fn private(self) -> bool {
        matches!(
            self,
            Self::Message | Self::Typing | Self::Toast | Self::Error
        )
    }
}

#[cfg(not(test))]
unsafe extern "C" {
    fn fs_announce(text: *const u8, len: usize, urgent: bool);
}

#[derive(Default)]
pub struct Announcer {
    queue: Vec<(Category, String, Instant)>,
    // Record only the two most recent posts for synthetic fixtures.
    // Production never retains a second copy of private text.
    #[cfg(test)]
    posts: [(String, bool, bool); 2],
    #[cfg(test)]
    post_count: usize,
}

impl Announcer {
    pub fn say(&mut self, category: Category, text: impl Into<String>) {
        let text = text.into();
        if !text.trim().is_empty() {
            let now = Instant::now();
            // While no frame speaks them, stale items must not pile up.
            self.queue
                .retain(|(category, _, at)| fresh(*category, *at, now));
            self.queue.push((category, text, now));
        }
    }

    /// Discard pending private content on a lock or account change.
    pub fn forget_private(&mut self) {
        self.queue.retain(|(category, _, _)| !category.private());
        #[cfg(test)]
        for post in &mut self.posts {
            if post.2 {
                *post = Default::default();
            }
        }
    }

    pub fn show(&mut self, private_allowed: bool) {
        if !private_allowed {
            self.forget_private();
        }
        if self.queue.is_empty() {
            return;
        }
        let now = Instant::now();
        self.queue
            .retain(|(category, _, at)| fresh(*category, *at, now));
        // Stable order puts errors first without reordering peers.
        self.queue
            .sort_by_key(|(category, _, _)| *category != Category::Error);
        #[cfg(test)]
        let private = self.queue.iter().any(|(category, _, _)| category.private());
        let mut items = self.queue.drain(..);
        let Some((category, mut text, _)) = items.next() else {
            return;
        };
        let urgent = category == Category::Error;
        for (_, next, _) in items {
            text.push_str(". ");
            text.push_str(&next);
        }
        #[cfg(not(test))]
        if objc2::MainThreadMarker::new().is_some() {
            // SAFETY: called on the main thread. Swift copies the borrowed
            // UTF-8 slice synchronously, before this String is released.
            unsafe { fs_announce(text.as_ptr(), text.len(), urgent) };
        }
        #[cfg(test)]
        {
            self.posts[self.post_count % 2] = (text, urgent, private);
            self.post_count += 1;
        }
    }

    #[cfg(test)]
    pub fn spoken(&self) -> [&str; 2] {
        [&self.posts[0].0, &self.posts[1].0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Announcer {
        /// Makes everything waiting look `by` older.
        pub(crate) fn age(&mut self, by: Duration) {
            for (_, _, at) in &mut self.queue {
                *at = at.checked_sub(by).unwrap_or(*at);
            }
        }
    }

    #[test]
    fn stale_announcements_are_dropped_but_errors_wait() {
        let mut announcer = Announcer::default();
        announcer.say(Category::Status, "Connection lost");
        announcer.say(Category::Toast, "Copied");
        announcer.say(Category::Error, "Could not send");
        announcer.age(FRESH + Duration::from_millis(1));
        announcer.say(Category::Status, "Back online");
        announcer.show(true);
        assert_eq!(announcer.spoken()[0], "Could not send. Back online");
    }

    #[test]
    fn stale_items_do_not_pile_up_while_no_frame_speaks() {
        let mut announcer = Announcer::default();
        for _ in 0..100 {
            announcer.say(Category::Toast, "Copied");
            announcer.age(FRESH);
        }
        announcer.say(Category::Toast, "Copied");
        assert_eq!(announcer.queue.len(), 1);
    }

    #[test]
    fn repeated_notices_are_separate_native_posts() {
        let mut announcer = Announcer::default();
        for count in 1..=3 {
            announcer.say(Category::Status, "Copied");
            announcer.show(true);
            assert_eq!(announcer.post_count, count);
            assert_eq!(
                announcer.posts[(count - 1) % 2],
                ("Copied".into(), false, false)
            );
        }
    }

    #[test]
    fn joins_a_frames_items_and_escalates_errors() {
        let mut announcer = Announcer::default();
        announcer.say(Category::Status, "Copied");
        announcer.say(Category::Error, "Could not send");
        announcer.say(Category::Error, "Disconnected");
        announcer.show(true);
        assert_eq!(announcer.post_count, 1);
        assert_eq!(
            announcer.posts[0],
            ("Could not send. Disconnected. Copied".into(), true, true)
        );
    }

    #[test]
    fn locked_app_drops_private_announcements() {
        let mut announcer = Announcer::default();
        announcer.say(Category::Message, "Ada: secret");
        announcer.say(Category::Typing, "Ada is typing");
        announcer.say(Category::Toast, "Studio: Contact saved");
        announcer.say(Category::Error, "Could not send to Ada");
        announcer.say(Category::Status, "Connection lost");
        announcer.show(false);
        assert_eq!(announcer.spoken()[0], "Connection lost");
    }

    #[test]
    fn empty_frames_never_repeat_a_notification() {
        let mut announcer = Announcer::default();
        announcer.say(Category::Status, "Copied");
        announcer.show(true);
        announcer.show(true);
        assert_eq!(announcer.post_count, 1);
    }

    #[test]
    fn locking_discards_private_notices_without_replaying_them_on_unlock() {
        let mut announcer = Announcer::default();
        announcer.say(Category::Message, "Ada: secret");
        announcer.show(true);
        assert_eq!(announcer.spoken()[0], "Ada: secret");
        announcer.say(Category::Typing, "Ada is typing");
        announcer.show(false);
        announcer.show(true);
        assert_eq!(announcer.spoken(), ["", ""]);
        assert_eq!(announcer.post_count, 1);
    }
}
