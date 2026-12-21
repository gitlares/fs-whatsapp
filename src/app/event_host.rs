//! Window integration for event intake and ordered action dispatch.
//! The host reports input only when needed. No widget or raw event escapes it.

use super::Duration;
use std::cell::Cell;

pub trait EventHost {
    /// Only an explicit loss of focus should revoke the previous frame's focus.
    fn window_unfocused(&self) -> bool;
    fn wake_after(&self, delay: Duration);
    fn call_fullscreen(&self, fullscreen: bool);
    /// Focus changed or new input arrived since the quote navigation request.
    fn follow_interrupted(&self, frame: u64, focus: Option<u64>) -> bool;
    fn minimized(&self) -> bool;
    fn close_window(&self);
    fn show_window(&self);

    // The background host has no editor, selection, menus or graphic resources.
    fn visible_session(&self) -> bool {
        false
    }
    fn copy(&self, _text: String) {}
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn cursor(&self) -> Option<usize> {
        None
    }
    fn select(&self, _start: usize, _end: usize) {}
    fn edit(
        &self,
        _draft: &mut String,
        _original: (usize, usize),
        _selected: (usize, usize),
        _change: impl FnOnce(&mut String),
    ) {
    }
    fn open_external(&self, _url: String) {}
    fn stop_editing(&self) {}
    fn show_focus_ring(&self) {}
    fn search_focused(&self) -> bool {
        false
    }
    fn prepare_overlay(&self) {}
    fn focus_editor(&self) {}
    fn dismiss_message_menu(&self, _chat: &str, _message: &str) {}
    fn reaction_position(
        &self,
        _chat: &str,
        _message: &str,
        _beside_menu: bool,
    ) -> Option<[f32; 4]> {
        None
    }
    fn follow_origin(&self) -> (Option<u64>, u64) {
        (None, 0)
    }
    fn overlay_followed(&self) -> Option<bool> {
        None
    }
    fn trim_history(&self) {}
    fn forget_image(&self, _uri: &str) {}
    fn forget_animation(&self, _path: &std::path::Path) {}
    fn restart_animation(&self, _path: &std::path::Path) {}
    fn forget_wallpaper(&self) {}
    fn refresh_theme(&self, _app: &mut super::App) {}
    fn change_font(&self, _font: crate::settings::FontChoice) {}
    fn stepped_motion(&self) -> bool {
        true
    }
    fn poll_video(
        &self,
        player: &mut crate::video::Player,
        _expanded: bool,
    ) -> Option<crate::video::Notice> {
        player.park();
        None
    }
}

/// No context, render pass or window resources survive into this host.
#[derive(Default)]
pub(super) struct Background {
    pub(super) deadline: Cell<Option<std::time::Instant>>,
}

impl EventHost for Background {
    fn minimized(&self) -> bool {
        true
    }
    fn window_unfocused(&self) -> bool {
        true
    }
    fn wake_after(&self, delay: Duration) {
        if let Some(time) = std::time::Instant::now().checked_add(delay)
            && self.deadline.get().is_none_or(|old| time < old)
        {
            self.deadline.set(Some(time));
        }
    }
    fn call_fullscreen(&self, _: bool) {}
    fn follow_interrupted(&self, _: u64, _: Option<u64>) -> bool {
        true
    }
    // The dispatcher records wants_show and quit_requested on the app.
    fn show_window(&self) {}
    fn close_window(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::Account;
    use crate::app::App;
    use crate::backend::{Command, Event};
    use crate::model::{AccountId, Action};
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    #[test]
    fn worker_actions_keep_their_account_and_run_before_window_actions() {
        let directory = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(directory.path());
        let (mut app, _) = App::headless(dirs.clone(), Settings::default());
        let (mut other, events) =
            Account::detached(&dirs, AccountId::parse("2").unwrap(), Default::default()).unwrap();
        other.backend.record_demo_commands();
        app.accounts[0].backend.record_demo_commands();
        app.accounts.push(other);
        app.window_hidden = false;
        app.window_focused = true;
        app.actions
            .extend([Action::FocusSearch, Action::FocusComposer]);
        events
            .send(Event::ChatSoundPicked {
                chat: "1@s.whatsapp.net".into(),
                path: directory.path().join("fixture.ogg"),
            })
            .unwrap();

        let host = Background::default();
        app.poll_events(&host);
        assert!(!app.window_focused);
        assert_eq!(app.accounts[0].reported_online, Some(false));
        assert!(
            !app.accounts[1]
                .backend
                .take_demo_commands()
                .iter()
                .any(|cmd| matches!(cmd, Command::SetChatSound { .. }))
        );
        app.apply_actions(&host);
        assert_eq!(app.active, 0);
        // FocusSearch enqueues FocusChatList. It runs *after* FocusComposer.
        assert!(app.focus_search && !app.focus_composer);
        assert!(app.accounts[1].backend.take_demo_commands().iter().any(
            |cmd| matches!(cmd, Command::SetChatSound {chat, ..} if chat == "1@s.whatsapp.net")
        ));
        assert!(
            !app.accounts[0]
                .backend
                .take_demo_commands()
                .iter()
                .any(|cmd| matches!(cmd, Command::SetChatSound { .. }))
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
        app.window_hidden = true;
        app.focus_composer = false;
        let host = Background::default();
        app.deferred_account_actions
            .push((AccountId::parse("2").unwrap(), Action::ShowWindow));
        app.apply_actions(&host);
        assert!(!app.wants_show);
        app.actions
            .extend([Action::FocusComposer, Action::ShowWindow]);
        app.apply_actions(&host);
        assert!(app.wants_show);
        assert!(!app.focus_composer);
    }
}
