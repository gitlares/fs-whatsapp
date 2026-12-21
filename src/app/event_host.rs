//! Window integration for event intake and ordered action dispatch.
//! The host reports input only when needed. No widget or raw event escapes it.

use super::{Action, App, Duration};

pub(crate) trait EventHost {
    /// Only an explicit loss of focus should revoke the previous frame's focus.
    fn window_unfocused(&self) -> bool;
    fn wake_after(&self, delay: Duration);
    fn call_fullscreen(&self, fullscreen: bool);
    /// Focus changed or new input arrived since the quote navigation request.
    fn follow_interrupted(&self, frame: u64, focus: Option<u64>) -> bool;
    /// Called only after the lock, reply source and blocklist checks.
    fn apply_window_action(&self, app: &mut App, action: Action);
}

impl EventHost for egui::Context {
    fn window_unfocused(&self) -> bool {
        self.input(|input| input.viewport().focused) == Some(false)
    }

    fn wake_after(&self, delay: Duration) {
        self.request_repaint_after(delay);
    }

    fn call_fullscreen(&self, fullscreen: bool) {
        self.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }

    fn follow_interrupted(&self, frame: u64, focus: Option<u64>) -> bool {
        let typed = self.cumulative_frame_nr() > frame
            && self.input(|input| {
                let events = &input.raw.events;
                let held = events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            pressed: true,
                            repeat: true,
                            ..
                        }
                    )
                });
                events.iter().any(|event| match event {
                    egui::Event::Key {
                        pressed: true,
                        repeat,
                        ..
                    } => !repeat,
                    egui::Event::Text(_) => !held,
                    egui::Event::Paste(_) => true,
                    _ => false,
                })
            });
        typed || self.memory(|memory| memory.focused().map(|id| id.value())) != focus
    }

    fn apply_window_action(&self, app: &mut App, action: Action) {
        app.apply_window_action(action, self);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::account::Account;
    use crate::backend::Event;
    use crate::model::AccountId;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    #[derive(Default)]
    struct Host(RefCell<Vec<(usize, &'static str)>>);

    impl EventHost for Host {
        fn window_unfocused(&self) -> bool {
            true
        }

        fn wake_after(&self, _: Duration) {}
        fn call_fullscreen(&self, _: bool) {}

        fn follow_interrupted(&self, _: u64, _: Option<u64>) -> bool {
            false
        }

        fn apply_window_action(&self, app: &mut App, action: Action) {
            let name = match action {
                Action::SetChatSound { .. } => "sound",
                Action::ShowWindow => {
                    app.actions.push(Action::FocusSearch);
                    "show"
                }
                Action::FocusSearch => "search",
                Action::FocusComposer => "composer",
                _ => panic!("unexpected action"),
            };
            self.0.borrow_mut().push((app.active, name));
        }
    }

    #[test]
    fn worker_actions_keep_their_account_and_run_before_window_actions() {
        let directory = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(directory.path());
        let (mut app, _) = App::headless(dirs.clone(), Settings::default());
        let (other, events) =
            Account::detached(&dirs, AccountId::parse("2").unwrap(), Default::default()).unwrap();
        app.accounts.push(other);
        app.window_hidden = false;
        app.window_focused = true;
        app.actions
            .extend([Action::ShowWindow, Action::FocusComposer]);
        events
            .send(Event::ChatSoundPicked {
                chat: "1@s.whatsapp.net".into(),
                path: directory.path().join("fixture.ogg"),
            })
            .unwrap();

        let host = Host::default();
        app.poll_events(&host);
        assert!(!app.window_focused);
        assert_eq!(app.accounts[0].reported_online, Some(false));
        assert!(host.0.borrow().is_empty());
        app.apply_actions(&host);
        assert_eq!(app.active, 0);
        assert_eq!(
            host.0.into_inner(),
            [(1, "sound"), (0, "show"), (0, "composer"), (0, "search")]
        );
    }

    #[test]
    fn lock_and_missing_account_are_checked_before_dispatch() {
        let directory = tempfile::tempdir().unwrap();
        let settings = Settings {
            app_lock_hash: Some(crate::app_lock::verifier("fixture")),
            ..Default::default()
        };
        let (mut app, _) = App::headless(AppDirs::under(directory.path()), settings);
        let host = Host::default();
        app.deferred_account_actions
            .push((AccountId::parse("2").unwrap(), Action::ShowWindow));
        app.actions
            .extend([Action::FocusComposer, Action::ShowWindow]);
        app.apply_actions(&host);
        assert_eq!(host.0.into_inner(), [(0, "show")]);
    }
}
