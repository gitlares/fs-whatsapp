//! A single AppKit update. The Swift owner drains commands after returning
//! from Rust, so a close or a full-screen transition cannot reenter the app.
use super::{App, Duration, EventHost};
use crate::ui::conversation;
use std::cell::Cell;

#[derive(Default)]
pub struct NativeHost {
    pub minimized: bool,
    pub unfocused: bool,
    pub dark: bool,
    pub closing: bool,
    pub just_minimized: bool,
    pub inset: f32,
    pub user_input: bool,
    pub now: f64,
    pub dragging: bool,
    pub pressed: Option<[f32; 2]>,
    pub command: Cell<u32>,
    pub generation: u64,
    pub deadline: Cell<Option<Duration>>,
    pub selected: Cell<Option<(usize, usize)>>,
    pub live: bool,
    pub reduce_motion: bool,
    pub search: bool,
}

impl EventHost for NativeHost {
    fn window_unfocused(&self) -> bool {
        self.unfocused || self.minimized
    }
    fn minimized(&self) -> bool {
        self.minimized
    }
    fn wake_after(&self, d: Duration) {
        self.deadline
            .set(Some(self.deadline.get().map_or(d, |old| old.min(d))));
    }
    fn call_fullscreen(&self, on: bool) {
        self.command
            .set(self.command.get() | if on { 4 } else { 8 });
    }
    fn follow_interrupted(&self, frame: u64, _: Option<u64>) -> bool {
        self.generation != frame
    }
    fn follow_origin(&self) -> (Option<u64>, u64) {
        (None, self.generation)
    }
    fn visible_session(&self) -> bool {
        true
    }
    fn close_window(&self) {
        self.command.set(self.command.get() | 2);
    }
    fn show_window(&self) {
        self.command.set(self.command.get() | 1);
    }
    fn copy(&self, text: String) {
        if self.live
            && let Ok(mut pasteboard) = arboard::Clipboard::new()
        {
            let _ = pasteboard.set_text(text);
        }
    }
    fn clipboard(&self) -> Option<String> {
        self.live.then(super::clipboard_text).flatten()
    }
    fn cursor(&self) -> Option<usize> {
        if self.live {
            conversation::cursor()
        } else {
            self.selected.get().map(|p| p.1)
        }
    }
    fn select(&self, a: usize, b: usize) {
        self.selected.set(Some((a, b)));
        if self.live {
            conversation::select(a, b);
        }
    }
    fn edit(
        &self,
        draft: &mut String,
        _: (usize, usize),
        selection: (usize, usize),
        change: impl FnOnce(&mut String),
    ) {
        change(draft);
        self.select(selection.0, selection.1);
    }
    fn open_external(&self, url: String) {
        if self.live {
            let _ = open::that_detached(url);
        }
    }
    fn stop_editing(&self) {
        if self.live {
            conversation::focus(false);
        }
    }
    fn search_focused(&self) -> bool {
        self.search
    }
    fn prepare_overlay(&self) {
        self.stop_editing();
    }
    fn focus_editor(&self) {
        if self.live {
            conversation::focus(true);
        }
    }
    fn forget_animation(&self, path: &std::path::Path) {
        crate::animation::forget(path);
    }
    fn restart_animation(&self, path: &std::path::Path) {
        crate::animation::restart(path);
    }
    fn refresh_theme(&self, app: &mut App) {
        app.apply_theme(self);
    }
    fn stepped_motion(&self) -> bool {
        self.reduce_motion
    }
    fn poll_video(
        &self,
        player: &mut crate::video::Player,
        expanded: bool,
    ) -> Option<crate::video::Notice> {
        player.set_expanded(expanded);
        player.poll(|delay| self.wake_after(delay))
    }
}
