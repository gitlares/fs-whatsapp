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
    fn prewarm_picker(&self, _recent: &[String]) {}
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
    fn stepped_audio(&self) -> bool {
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

fn selection(start: usize, end: usize) -> egui::text::CCursorRange {
    use egui::text::{CCursor, CCursorRange};
    if start == end {
        CCursorRange::one(CCursor::new(start))
    } else {
        CCursorRange::two(CCursor::new(start), CCursor::new(end))
    }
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

    fn copy(&self, text: String) {
        self.copy_text(text);
    }

    fn clipboard(&self) -> Option<String> {
        Some(if cfg!(test) {
            self.data_mut(|data| {
                data.remove_temp::<String>(egui::Id::unique("fixture-clipboard-text"))
            })
            .unwrap_or_default()
        } else {
            super::clipboard_text().unwrap_or_default()
        })
    }

    fn cursor(&self) -> Option<usize> {
        egui::TextEdit::load_state(self, egui::Id::unique("composer-text"))?
            .cursor
            .char_range()
            .map(|range| range.primary.index.0)
    }

    fn select(&self, start: usize, end: usize) {
        let id = egui::Id::unique("composer-text");
        let mut state = egui::TextEdit::load_state(self, id).unwrap_or_default();
        state.cursor.set_char_range(Some(selection(start, end)));
        egui::TextEdit::store_state(self, id, state);
    }

    /// A cut or format is one undo step, even across multiple spans.
    fn edit(
        &self,
        draft: &mut String,
        original: (usize, usize),
        selected: (usize, usize),
        change: impl FnOnce(&mut String),
    ) {
        let id = egui::Id::unique("composer-text");
        let mut state = egui::TextEdit::load_state(self, id).unwrap_or_default();
        let mut undo = state.undoer();
        undo.add_undo(&(selection(original.0, original.1), draft.clone()));
        change(draft);
        let range = selection(selected.0, selected.1);
        undo.feed_state(self.input(|input| input.time), &(range, draft.clone()));
        state.set_undoer(undo);
        state.cursor.set_char_range(Some(range));
        egui::TextEdit::store_state(self, id, state);
        self.focus_editor();
    }

    fn open_external(&self, url: String) {
        self.open_url(egui::OpenUrl::new_tab(url));
    }

    fn stop_editing(&self) {
        self.memory_mut(|m| m.stop_text_input());
    }

    fn show_focus_ring(&self) {
        self.data_mut(|data| data.insert_temp(crate::theme::keyboard_focus_id(), true));
    }

    fn search_focused(&self) -> bool {
        self.memory(|m| m.has_focus(egui::Id::unique("chat-search")))
    }

    fn prepare_overlay(&self) {
        let composer = crate::ui::conversation::composer_id();
        let followed = crate::ui::overlay::followed(self);
        self.memory_mut(|memory| {
            if let Some(focused) = memory.focused()
                && (focused == composer || !followed)
            {
                memory.surrender_focus(focused);
            }
        });
    }

    fn focus_editor(&self) {
        self.memory_mut(|m| m.request_focus(egui::Id::unique("composer-text")));
    }

    fn dismiss_message_menu(&self, chat: &str, message: &str) {
        egui::Popup::close_id(
            self,
            crate::ui::conversation::bubble_id(chat, message).with("popup"),
        );
    }

    fn reaction_position(&self, chat: &str, message: &str, beside_menu: bool) -> Option<[f32; 4]> {
        let id = crate::ui::conversation::bubble_id(chat, message);
        let anchor = if beside_menu {
            "menu-rect"
        } else {
            "react-rect"
        };
        self.data(|data| data.get_temp::<egui::Rect>(id.with(anchor)))
            .map(|r| [r.min.x, r.min.y, r.max.x, r.max.y])
    }

    fn prewarm_picker(&self, recent: &[String]) {
        crate::emoji::prewarm(self, crate::ui::picker::first_page(recent));
    }

    fn follow_origin(&self) -> (Option<u64>, u64) {
        (
            self.memory(|m| m.focused().map(|id| id.value())),
            self.cumulative_frame_nr(),
        )
    }

    fn visible_session(&self) -> bool {
        true
    }
    fn overlay_followed(&self) -> Option<bool> {
        Some(crate::ui::overlay::followed(self))
    }
    fn trim_history(&self) {
        crate::markup::trim_inactive(self);
    }
    fn forget_image(&self, uri: &str) {
        crate::image_cache::forget(self, uri);
    }
    fn forget_animation(&self, path: &std::path::Path) {
        crate::animation::forget(self, path);
    }
    fn restart_animation(&self, path: &std::path::Path) {
        crate::animation::restart(self, path);
    }
    fn forget_wallpaper(&self) {
        crate::wallpaper::forget_image(self);
    }
    fn refresh_theme(&self, app: &mut super::App) {
        app.apply_theme(self);
    }
    fn change_font(&self, font: crate::settings::FontChoice) {
        crate::theme::set_font(self, font);
        self.request_repaint();
    }
    fn stepped_audio(&self) -> bool {
        crate::motion::screen_reader_attached(self)
    }
    fn poll_video(
        &self,
        player: &mut crate::video::Player,
        expanded: bool,
    ) -> Option<crate::video::Notice> {
        player.set_expanded(expanded);
        player.poll(self)
    }

    fn minimized(&self) -> bool {
        self.input(|i| i.viewport().minimized == Some(true))
    }

    fn close_window(&self) {
        self.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn show_window(&self) {
        self.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        self.send_viewport_cmd(egui::ViewportCommand::Focus);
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
