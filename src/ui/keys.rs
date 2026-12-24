//! AppKit resolves shortcuts for the main window, with native text editing,
//! menu tracking, the viewer and sheets retaining their own responder chains.
//! Resolve semantic commands against the current account on the main thread.

use crate::app::App;
use crate::macos::MenuEdit;
use crate::model::{Action, Dialog, InfoView, Page, Scroll};
use std::ffi::{CStr, c_char, c_void};
use std::hash::{DefaultHasher, Hash, Hasher};

unsafe extern "C" {
    fn fs_window_keys_poll(
        flags: u32,
        owner: u64,
        context: *mut c_void,
        deliver: extern "C" fn(*mut c_void, *const c_char),
    );
}

extern "C" fn receive(context: *mut c_void, command: *const c_char) {
    // SAFETY: fs_window_keys_poll invokes this synchronously for each command,
    // with a borrowed C string and the exclusive output buffer from handle.
    let queue = unsafe { &mut *context.cast::<Vec<String>>() };
    if let Ok(name) = unsafe { CStr::from_ptr(command) }.to_str() {
        queue.push(name.to_owned());
    }
}

fn chat_shortcuts(app: &App) -> bool {
    app.chat_view()
        && app.open_chat.is_some()
        && app.dialog.is_none()
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && !app.call_screen_up()
}

/// The matching flags are FSWindowKeys.Context in WindowKeys.swift. A queued
/// shortcut cannot survive a switch of accounts, chat, page or full-window overlay.
fn context(app: &App) -> (u32, u64) {
    if app.accounts.get(app.active).is_none() || app.app_lock.is_locked() || app.dialog.is_some() {
        return (1, 0);
    }
    let mut flags = 0;
    #[cfg(any(feature = "demo", test))]
    if crate::demo::tour::waiting() {
        flags |= 1024;
    }
    if app.media_overlay_up() {
        flags |= 2;
    }
    if chat_shortcuts(app) {
        flags |= 4;
        if app.messages_focused {
            flags |= 8;
        }
        if app.selection.is_some() {
            flags |= 16;
        }
    }
    if app.emoji_start.is_some() || app.mention_start.is_some() {
        flags |= 32;
    }
    if app.recording.is_some() {
        flags |= 64;
    }
    if app.chat_search_visible() {
        flags |= 128;
    }
    if app.page == Page::Settings {
        flags |= 256;
    }
    if app.contact_edit.is_some()
        || app.group_name_edit.is_some()
        || app.group_description_edit.is_some()
    {
        flags |= 512;
    }
    let mut h = DefaultHasher::new();
    (
        &app.account().id,
        &app.open_chat,
        std::mem::discriminant(&app.page),
        flags & 3,
    )
        .hash(&mut h);
    (flags, h.finish())
}

pub fn handle(app: &mut App) {
    let (flags, owner) = context(app);
    let mut commands = Vec::<String>::new();
    // SAFETY: on the window thread, Swift calls receive while commands is
    // exclusively borrowed. Neither pointer escapes the poll.
    unsafe {
        fs_window_keys_poll(
            flags,
            owner,
            std::ptr::from_mut(&mut commands).cast(),
            receive,
        );
    }
    crate::macos::drain_edits(|edit| {
        // AppKit has already sent cut, paste, undo, redo, selectAll and
        // ordinary copy to the active native editor, including field editors.
        if flags & 1 != 0 {
            return;
        }
        match edit {
            MenuEdit::Search => dispatch(app, "find"),
            MenuEdit::SearchChats => dispatch(app, "search"),
            MenuEdit::Copy => dispatch(app, "copy-selection"),
            MenuEdit::Paste => dispatch(app, "paste"),
            MenuEdit::Cut | MenuEdit::SelectAll | MenuEdit::Undo | MenuEdit::Redo => {}
        }
    });
    if flags & 1 == 0 {
        for name in commands {
            dispatch(app, &name);
        }
    }
}

pub(crate) fn dispatch(app: &mut App, name: &str) {
    use super::rail::Destination;
    if name == "quit" {
        app.actions.push(Action::Quit);
        return;
    }
    if app.media_overlay_up() {
        if name == "copy-selection"
            && let Some(preview) = &app.image_preview
            && !preview.shows_video(&app.viewer_media)
            && let Some(path) = preview.path()
        {
            app.actions.push(Action::CopyImage(path.to_owned()));
        }
        return;
    }
    match name {
        #[cfg(any(feature = "demo", test))]
        "tour-start" => crate::demo::tour::start(),
        "escape" | "escape-composer" | "escape-search" => {
            escape(app, name == "escape-composer", name == "escape-search")
        }
        "find" => app.actions.push(find_action(app)),
        "search" => app.actions.push(Action::FocusSearch),
        "compose" if chat_shortcuts(app) => app.actions.push(Action::FocusComposer),
        "lock" if app.settings.app_lock_hash.is_some() => app.actions.push(Action::LockApp),
        "switch" => app.actions.extend(next_account_action(app)),
        "close" => app.actions.push(Action::CloseWindow),
        "settings" => app.actions.push(Action::ToggleSettings),
        "new" if app.is_linked() => app.actions.push(Action::ShowDialog(Dialog::NewChat)),
        "archive" => app.actions.extend(archive_action(app)),
        "help" => app.actions.push(Action::ShowDialog(Dialog::Shortcuts)),
        "larger" => app.actions.push(Action::ZoomBy(0.1)),
        "smaller" => app.actions.push(Action::ZoomBy(-0.1)),
        "reset" => app.actions.push(Action::ResetZoom),
        "copy-selection" if chat_shortcuts(app) && !app.chat_search_calendar => {
            if let Some(text) = super::conversation::selected_text(app) {
                app.actions.push(Action::CopyText(text));
            }
        }
        "paste" if chat_shortcuts(app) && app.selection.is_none() => {
            app.actions.push(Action::PasteComposer)
        }
        "bottom" if chat_shortcuts(app) => app.actions.push(Action::ScrollToBottom),
        "send-recording" if app.recording.is_some() => app.actions.push(Action::SendRecording),
        "page-up" | "page-down" | "home" | "end" if chat_shortcuts(app) => {
            let scroll = match name {
                "page-up" => Scroll::PageUp,
                "page-down" => Scroll::PageDown,
                "home" => Scroll::Top,
                _ => Scroll::Bottom,
            };
            app.actions.push(Action::ScrollPage(scroll));
        }
        "chats" | "calls" | "updates" | "communities" if app.is_linked() => {
            let destination = match name {
                "chats" => Destination::Chats,
                "calls" => Destination::Calls,
                "updates" => Destination::Updates,
                _ => Destination::Communities,
            };
            app.actions.extend(destination.actions(app));
        }
        "previous" | "next" => switch_chat(app, if name == "previous" { -1 } else { 1 }, None),
        digit if matches!(digit.as_bytes(), [b'1'..=b'9']) && app.page == Page::Chats => {
            switch_chat(app, 0, Some(usize::from(digit.as_bytes()[0] - b'1')));
        }
        _ if chat_shortcuts(app) && app.messages_focused => {
            let actions = message_command(app, name);
            app.actions.extend(actions);
        }
        _ => {}
    }
}

/// Keep the established dismissal order, independent of the focused
/// responder. An active composer cancels its draft operation first.
pub(crate) fn escape(app: &mut App, composer_focused: bool, search_focused: bool) {
    if app.dialog.is_some() {
        app.actions.push(Action::CloseDialog);
    } else if app.recording.is_some() {
        app.actions.push(Action::CancelRecording);
    } else if app.picker.is_some() || app.reaction_target.is_some() {
        app.actions.push(Action::ClosePicker);
    } else if app.selection.is_some() {
        // Taken here, the key never reaches the selection bar, and
        // would otherwise fall through to closing the chat.
        app.actions.push(Action::CancelSelection);
    } else if app.show_all_unread && app.page == Page::Chats {
        app.actions.push(Action::ShowAllUnread(false));
    } else if app.show_starred {
        app.actions.push(Action::ToggleStarred);
    } else if app.chat_search_visible() && app.chat_search_calendar {
        // The day filter first, then the pane it hangs from.
        app.chat_search_calendar = false;
    } else if app.chat_search_visible() && !composer_focused {
        app.actions.push(Action::CloseChatSearch);
    } else if app.emoji_start.is_some() {
        app.actions.push(Action::CloseEmojiSuggestions);
    } else if app.mention_start.is_some() {
        app.actions.push(Action::CloseMentions);
    } else if !app.pending.is_empty() {
        app.actions.push(Action::ClearPending);
    } else if app.editing.is_some() {
        app.actions.push(Action::CancelEdit);
    } else if app.reply_to.is_some() {
        app.actions.push(Action::CancelReply);
    } else if app.call_fullscreen {
        // The window shrinks back first, and only then does the next Escape put the surface
        // aside. Neither one ends the call; only the hang-up button does that.
        app.actions.push(Action::ToggleCallFullscreen);
    } else if app.call_surface_open() {
        // The same move the surface's own button makes: the call keeps running, and the bar at
        // the bottom of the chat offers the way back.
        app.actions.push(Action::LeaveCallSurface);
    } else if app.info_visible() && app.group_name_edit.is_some() {
        // Cancels the group rename and keeps the panel open.
        app.actions.push(Action::CloseGroupName);
    } else if app.info_visible() && app.group_description_edit.is_some() {
        app.actions.push(Action::CloseGroupDescription);
    } else if app.info_visible() && app.contact_edit.is_some() {
        app.actions.push(Action::CloseContactEdit);
    } else if app.info_visible() {
        // After what the composer was in the middle of: the media view
        // and the members page go back to the overview, and the
        // overview closes the panel.
        let media = matches!(
            app.info.as_ref().map(|info| info.view),
            Some(InfoView::Media(_) | InfoView::Members)
        );
        app.actions.push(if media {
            Action::ShowInfo(InfoView::Overview)
        } else {
            Action::CloseInfo
        });
    } else if app.page == Page::Wallpaper {
        app.actions.push(Action::Open(Page::Settings));
    } else if app.page == Page::Settings && !app.settings_search.is_empty() {
        app.actions.push(Action::SearchSettings(String::new()));
    } else if app.page == Page::Calls && app.new_call {
        app.actions.push(Action::ShowNewCall(false));
    } else if app.page == Page::Updates && app.status_composing {
        app.actions.push(Action::ComposeStatus);
    } else if app.page == Page::Updates && app.status_viewer.is_some() {
        app.actions.push(Action::CloseStatusViewer);
    } else if app.page == Page::Communities && app.open_chat.is_some() {
        app.actions.push(Action::CloseChat);
    } else if app.page == Page::Communities && app.selected_community.is_some() {
        app.actions.push(Action::SelectCommunity(None));
    } else if app.page == Page::Settings
        || app.page == Page::Calls
        || app.page == Page::Updates
        || app.page == Page::Communities
        || app.page == Page::Scheduled
    {
        app.actions.push(Action::Open(Page::Chats));
    } else if search_focused || !app.search.is_empty() {
        if !app.search.is_empty() {
            app.actions.push(Action::Search(String::new()));
        }
        if app.open_chat.is_some() {
            app.actions.push(Action::FocusComposer);
        }
    } else if app.chat_search_visible() {
        app.actions.push(Action::CloseChatSearch);
    } else if app.open_chat.is_some() {
        app.actions.push(Action::CloseChat);
    } else if app.locked_folder {
        app.actions.push(Action::CloseLockedFolder);
    } else if app.show_archived {
        // As the locked folder above and WhatsApp Web: with no chat open,
        // Escape goes back from the archive to the chats.
        app.actions.push(Action::ShowArchived(false));
    }
}

fn switch_chat(app: &mut App, step: i64, number: Option<usize>) {
    if app.dialog.is_some()
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
    {
        return;
    }
    let every = app.show_all_unread && app.page == Page::Chats;
    if every {
        // The rows of every account's unread chats, each in its account.
        app.actions
            .extend(all_unread_step(&app.all_unread, step, number));
    }
    let visible = if every {
        Vec::new()
    } else {
        app.visible_chats()
    };
    if !visible.is_empty() {
        let current = app
            .open_chat
            .as_ref()
            .and_then(|open| visible.iter().position(|chat| chat.id == *open));
        let next = number.unwrap_or_else(|| match current {
            Some(index) => (index as i64 + step).rem_euclid(visible.len() as i64) as usize,
            None => 0,
        });
        if let Some(next) = visible.get(next).map(|chat| chat.id.clone()) {
            if number.is_some() {
                app.search_selected = None;
            }
            // Stepping through the Unread list must not shift it underfoot.
            if app.search.trim().is_empty() && !app.show_archived {
                app.actions.push(Action::KeepUnread(next.clone()));
            }
            app.scroll_chat_into_view = Some(next.clone());
            app.actions.push(Action::OpenChat(next));
        }
    }
}

/// What Ctrl+1..9 (`number`) or Alt+Up/Down (`step`) opens among every
/// account's unread chats: the row at that place, or the one beside the
/// open chat's, in the row's own account.
fn all_unread_step(
    rows: &[crate::app::UnreadRow],
    step: i64,
    number: Option<usize>,
) -> Option<Action> {
    if rows.is_empty() {
        return None;
    }
    let current = rows.iter().position(|row| row.open);
    let next = number.unwrap_or_else(|| match current {
        Some(index) => (index as i64 + step).rem_euclid(rows.len() as i64) as usize,
        None => 0,
    });
    rows.get(next).map(|row| Action::OpenUnreadIn {
        account: row.account.clone(),
        chat: row.chat.clone(),
    })
}

fn message_command(app: &mut App, key: &str) -> Vec<Action> {
    use super::conversation as view;
    let Some(chat) = app.open_chat.as_deref() else {
        return Vec::new();
    };
    let Some(id) = view::current_message(app, chat) else {
        return Vec::new();
    };
    // While this chat selects messages, a key acting on one message would
    // act behind the selection's back, and the bubbles draw no menu then: one
    // asked for would open only once the selection ends. The keys that move
    // the list still move it.
    if app.selecting_in(chat) {
        return Vec::new();
    }
    let Some(message) = app
        .conversations
        .get(chat)
        .and_then(|conversation| conversation.message(id))
    else {
        return Vec::new();
    };
    // A call in the chat is a record: its menu only calls back, so Space and
    // Enter open that menu and the other keys that act on a message leave it
    // alone.
    let record = matches!(message.content, crate::model::Content::Call { .. });
    let mut actions = Vec::new();
    let mut revoke_refused = None;

    if key == "message-menu" || (record && key == "call-menu") {
        actions.push(Action::OpenMessageMenu(id.to_owned()));
    } else if !record {
        match key {
            "reply" if view::can_reply(&message.content) => {
                actions.push(Action::Reply(id.to_owned()));
                actions.push(Action::FocusComposer);
            }
            "quote" => actions.extend(message.quoted.as_ref().map(view::quote_key_action)),
            "react" => actions.push(view::open_reaction_picker_action(chat, id, true)),
            "copy-message" => actions.extend(view::copy_key_action(message, &|mention: &str| {
                app.mention_name(mention)
            })),
            "forward" if crate::app::can_select(&message.content) => {
                actions.push(view::forward_action(chat, id))
            }
            "revoke" => match view::revoke_blocker(message, crate::util::now()) {
                None => actions.push(view::delete_for_everyone_action(chat, id)),
                Some(blocker) => revoke_refused = Some(blocker),
            },
            "delete" => actions.push(view::delete_for_me_action(chat, id)),
            _ => {}
        }
    }
    if let Some(blocker) = revoke_refused {
        let text = view::revoke_refusal_said(app.locale, blocker);
        app.announcer.say(crate::announcer::Category::Status, text);
    }
    actions
}

/// Ctrl+F searches the open chat, as in WhatsApp, the chat list when no
/// chat is open, and the settings on the Settings page.
fn find_action(app: &App) -> Action {
    match app.page {
        Page::Settings => Action::FocusSettingsSearch,
        Page::Chats | Page::Calls | Page::Communities | Page::Scheduled
            if app.open_chat.is_some() =>
        {
            Action::OpenChatSearch
        }
        _ => Action::FocusSearch,
    }
}

/// Ctrl+E archives the open chat, or unarchives an archived one, as in
/// WhatsApp. Archiving closes the chat, as the chat menus do.
fn archive_action(app: &App) -> Option<Action> {
    if !app.chat_view()
        || app.dialog.is_some()
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
    {
        return None;
    }
    let chat = app.chat(app.open_chat.as_deref()?)?;
    Some(Action::SetArchived(chat.id.clone(), !chat.archived))
}

/// Ctrl+Shift+A shows the next linked number, in the switcher's order and
/// wrapping after the last. An account still being added is left through
/// its own Cancel, not by this shortcut.
fn next_account_action(app: &App) -> Option<Action> {
    if !app.has_several_accounts()
        || app.adding_account
        || app.dialog.is_some()
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
    {
        return None;
    }
    let next = (app.active + 1) % app.accounts.len();
    Some(Action::SwitchAccount(app.accounts[next].id.clone()))
}

/// The message list's shortcut: Control+2 on macOS, where
/// Command with a digit opens a chat. `label` shows "Control" as ⌃ there.
const MESSAGES_KEYS: &str = "Control+2";

/// Deletes the current message for me. A Mac's Delete key is Backspace, and
/// Fn+Delete is Delete.
const DELETE_KEYS: &str = "Delete / Fn+Delete";

/// Deletes the current message for everyone, the same keys with Shift.
const DELETE_FOR_EVERYONE_KEYS: &str = "Shift+Delete / Shift+Fn+Delete";

/// Shortcuts shown in the help dialog.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+K / Ctrl+Shift+F", "Search chats"),
    ("Ctrl+F", "Search the open chat or the settings"),
    (
        "↑ / ↓, Enter",
        "Walk the open chat's search results and jump to one",
    ),
    ("Ctrl+L", "Focus the message input"),
    ("Alt+↑ / Alt+↓", "Previous / next chat"),
    ("Ctrl+Shift+[ / ]", "Previous / next chat, as in WhatsApp"),
    ("Ctrl+1..9", "Open a chat by its position in the chat list"),
    ("Ctrl+Shift+1", "Chats"),
    ("Ctrl+Shift+2", "Calls"),
    ("Ctrl+Shift+3", "Updates"),
    ("Ctrl+Shift+4", "Communities"),
    ("↑", "Edit the previous message (when the input is empty)"),
    ("Enter", "Send (Shift+Enter for a new line)"),
    (
        "Escape",
        "Dismiss the current action, close the chat, or return from search, Calls, Starred or Archived",
    ),
    ("Ctrl+N", "New chat or message yourself"),
    ("Ctrl+E", "Archive or unarchive the open chat"),
    ("Ctrl+Shift+A", "Switch to the next linked number"),
    (
        "Ctrl+V",
        "Paste text, or stage a picture from the clipboard",
    ),
    ("Ctrl+C", "Copy the selected messages"),
    (
        "Ctrl+End",
        "Jump to the newest message (when the input is empty)",
    ),
    (MESSAGES_KEYS, "Go to the message list"),
    (
        "↑ / ↓, Home / End, PgUp / PgDn",
        "Move through messages (in the message list)",
    ),
    ("Shift+F10", "Message menu (in the message list)"),
    ("R", "Reply to the message (in the message list)"),
    ("E", "React to the message (in the message list)"),
    ("C", "Copy the message (in the message list)"),
    ("F", "Forward the message (in the message list)"),
    (
        DELETE_KEYS,
        "Delete the message for me (in the message list)",
    ),
    (
        DELETE_FOR_EVERYONE_KEYS,
        "Delete the message for everyone (in the message list)",
    ),
    ("G", "Go to the replied message (in the message list)"),
    ("PgUp / PgDn", "Scroll the open chat by a page"),
    (
        "Home / End",
        "Top / bottom of the open chat (when the input is empty)",
    ),
    ("Ctrl+,", "Settings"),
    ("Ctrl++ / Ctrl+-", "Zoom in / out"),
    ("Ctrl+0", "Reset zoom"),
    ("← / →", "Previous / next item in the media viewer"),
    ("? / Ctrl+/", "Keyboard shortcuts (? when not typing)"),
    ("Ctrl+Shift+L", "Lock FS Whats (with an app lock password)"),
    ("Ctrl+W", "Close the window (FS Whats remains in the tray)"),
    ("Ctrl+Q", "Quit"),
];

/// What a shortcut does, in the reader's language. The table keeps each
/// description's English words, which never change under it; this is where
/// each is said.
pub fn does(locale: crate::i18n::Locale, what: &'static str) -> std::borrow::Cow<'static, str> {
    use crate::i18n::gettext;
    match what {
        "Search chats" => gettext(locale, "Search chats"),
        "Search the open chat or the settings" => {
            gettext(locale, "Search the open chat or the settings")
        }
        "Walk the open chat's search results and jump to one" => gettext(
            locale,
            "Walk the open chat's search results and jump to one",
        ),
        "Focus the message input" => gettext(locale, "Focus the message input"),
        "Previous / next chat" => gettext(locale, "Previous / next chat"),
        "Previous / next chat, as in WhatsApp" => {
            gettext(locale, "Previous / next chat, as in WhatsApp")
        }
        "Open a chat by its position in the chat list" => {
            gettext(locale, "Open a chat by its position in the chat list")
        }
        "Chats" => gettext(locale, "Chats"),
        "Calls" => gettext(locale, "Calls"),
        "Updates" => gettext(locale, "Updates"),
        "Communities" => gettext(locale, "Communities"),
        "Edit the previous message (when the input is empty)" => gettext(
            locale,
            "Edit the previous message (when the input is empty)",
        ),
        "Send (Shift+Enter for a new line)" => gettext(locale, "Send (Shift+Enter for a new line)"),
        "Dismiss the current action, close the chat, or return from search, Calls, Starred or Archived" => {
            gettext(
                locale,
                "Dismiss the current action, close the chat, or return from search, Calls, Starred or Archived",
            )
        }
        "New chat or message yourself" => gettext(locale, "New chat or message yourself"),
        "Archive or unarchive the open chat" => {
            gettext(locale, "Archive or unarchive the open chat")
        }
        "Switch to the next linked number" => gettext(locale, "Switch to the next linked number"),
        "Paste text, or stage a picture from the clipboard" => {
            gettext(locale, "Paste text, or stage a picture from the clipboard")
        }
        "Copy the selected messages" => gettext(locale, "Copy the selected messages"),
        "Jump to the newest message (when the input is empty)" => gettext(
            locale,
            "Jump to the newest message (when the input is empty)",
        ),
        "Go to the message list" => gettext(locale, "Go to the message list"),
        "Move through messages (in the message list)" => {
            gettext(locale, "Move through messages (in the message list)")
        }
        "Message menu (in the message list)" => {
            gettext(locale, "Message menu (in the message list)")
        }
        "Reply to the message (in the message list)" => {
            gettext(locale, "Reply to the message (in the message list)")
        }
        "React to the message (in the message list)" => {
            gettext(locale, "React to the message (in the message list)")
        }
        "Copy the message (in the message list)" => {
            gettext(locale, "Copy the message (in the message list)")
        }
        "Forward the message (in the message list)" => {
            gettext(locale, "Forward the message (in the message list)")
        }
        "Delete the message for me (in the message list)" => {
            gettext(locale, "Delete the message for me (in the message list)")
        }
        "Delete the message for everyone (in the message list)" => gettext(
            locale,
            "Delete the message for everyone (in the message list)",
        ),
        "Go to the replied message (in the message list)" => {
            gettext(locale, "Go to the replied message (in the message list)")
        }
        "Scroll the open chat by a page" => gettext(locale, "Scroll the open chat by a page"),
        "Top / bottom of the open chat (when the input is empty)" => gettext(
            locale,
            "Top / bottom of the open chat (when the input is empty)",
        ),
        "Settings" => gettext(locale, "Settings"),
        "Zoom in / out" => gettext(locale, "Zoom in / out"),
        "Reset zoom" => gettext(locale, "Reset zoom"),
        "Previous / next item in the media viewer" => {
            gettext(locale, "Previous / next item in the media viewer")
        }
        "Keyboard shortcuts (? when not typing)" => {
            gettext(locale, "Keyboard shortcuts (? when not typing)")
        }
        "Lock FS Whats (with an app lock password)" => {
            gettext(locale, "Lock FS Whats (with an app lock password)")
        }
        "Close the window (FS Whats remains in the tray)" => {
            gettext(locale, "Close the window (FS Whats remains in the tray)")
        }
        "Quit" => gettext(locale, "Quit"),
        other => other.into(),
    }
}

/// Uses Command and Option labels on macOS.
pub fn label(keys: &str) -> String {
    keys.replace("Shift+Enter", "⇧↩ / ⌥↩")
        .replace("Control", "⌃")
        .replace("Ctrl", "⌘")
        .replace("Strg", "⌘")
        .replace("Alt", "⌥")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Chat;
    /// Every description the shortcuts dialog shows is asked for by its own
    /// literal, so a catalog can translate it, and a language without the
    /// words keeps the English.
    #[test]
    fn every_shortcut_description_is_said_through_gettext() {
        let source = include_str!("keys.rs");
        // The function's own text, however rustfmt lays it out.
        let said = source
            .split("pub fn does(")
            .nth(1)
            .and_then(|rest| {
                rest.split(
                    "
}
",
                )
                .next()
            })
            .expect("the function that says them");
        let english = crate::i18n::Locale::default();
        for (_, what) in SHORTCUTS {
            assert!(
                said.contains(&format!("\"{what}\"")),
                "{what:?} is not said by its own literal"
            );
            assert_eq!(does(english, what), *what);
        }
    }

    /// An app whose open chat holds `messages`, by id and content, in order,
    /// with the folder it keeps its files in, which goes when dropped.
    fn app_with(messages: Vec<(&str, crate::model::Content)>) -> (tempfile::TempDir, App, String) {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let chat = "1@s.whatsapp.net".to_owned();
        let conversation = app.conversations.entry(chat.clone()).or_default();
        for (index, (id, content)) in messages.into_iter().enumerate() {
            conversation.messages.push(crate::model::Message {
                id: id.into(),
                chat: chat.clone(),
                sender: chat.clone(),
                sender_name: None,
                from_me: false,
                timestamp: 1 + index as i64,
                history_order: None,
                content,
                status: crate::model::Delivery::None,
                delivered_at: None,
                read_at: None,
                quoted: None,
                reactions: Vec::new(),
                edited: false,
                mentions: Vec::new(),
                forwarded: false,
                thumbnail: None,
            });
        }
        app.open_chat = Some(chat.clone());
        (root, app, chat)
    }

    #[test]
    fn ctrl_f_searches_the_open_chat_the_list_or_the_settings() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        assert!(matches!(find_action(&app), Action::FocusSearch));
        app.open_chat = Some("1@s.whatsapp.net".into());
        app.page = Page::Chats;
        assert!(matches!(find_action(&app), Action::OpenChatSearch));
        app.page = Page::Settings;
        assert!(matches!(find_action(&app), Action::FocusSettingsSearch));
        app.page = Page::Wallpaper;
        assert!(matches!(find_action(&app), Action::FocusSearch));
    }

    #[test]
    fn escape_clears_the_settings_search_before_leaving_settings() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Settings;
        app.settings_search = "sound".into();
        escape(&mut app, false, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::SearchSettings(text)] if text.is_empty())
        );
        app.actions.clear();
        app.settings_search.clear();
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    #[test]
    fn escape_leaves_the_calls_page() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Calls;
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    #[test]
    fn escape_closes_the_new_call_list_then_returns_to_the_chats() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Calls;
        app.new_call = true;
        app.open_chat = Some("ada@s.whatsapp.net".into());
        app.picked_call = Some(("ada@s.whatsapp.net".into(), "call-1".into()));
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::ShowNewCall(false)]
        ));
        app.actions.clear();
        app.new_call = false;
        // Beside the history, the picked chat stays open on the way out.
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    /// Escape leaves the call screen rather than the call.
    ///
    /// The window shrinks back first and only the next Escape puts the surface aside, and neither
    /// one hangs up: a call the reader stepped away from is still running behind the bar. This is
    /// the rule the whole call surface turns on, so it is checked through the real key handler
    /// rather than only through the actions it pushes.
    #[test]
    fn escape_leaves_the_call_screen_without_ending_the_call() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.call = Some(crate::calls::CallUpdate {
            generation: 1,
            chat: "1@s.whatsapp.net".to_owned(),
            direction: crate::model::CallDirection::Outgoing,
            video: false,
            phase: crate::calls::CallPhase::Active,
            started: Some(std::time::Instant::now()),
            muted: false,
            camera_on: false,
            speaker_muted: false,
            remote_video: false,
            video_requested: false,
            outcome: None,
            peer_audio: None,
            lost_devices: Vec::new(),
            microphone: None,
            speaker: None,
            camera: None,
            group: None,
        });
        app.call_fullscreen = true;
        escape(&mut app, false, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::ToggleCallFullscreen]),
            "the window shrinks back first: {:?}",
            app.actions
        );
        app.actions.clear();
        // The window is back at its normal size, which is what that action does, so the next
        // Escape reaches the surface rather than the full-screen state.
        app.call_fullscreen = false;
        escape(&mut app, false, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::LeaveCallSurface]),
            "and only then does the surface step aside: {:?}",
            app.actions
        );
        assert!(
            !app.actions
                .iter()
                .any(|action| matches!(action, Action::HangupCall)),
            "neither Escape hangs up"
        );
        assert_eq!(
            app.call.as_ref().map(|call| call.phase),
            Some(crate::calls::CallPhase::Active),
            "Escape never ends the call"
        );
    }

    #[test]
    fn escape_folds_the_day_filter_then_the_search_pane_then_the_chat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.chat_search_open = true;
        app.chat_search_calendar = true;
        escape(&mut app, false, false);
        assert!(!app.chat_search_calendar);
        assert!(app.actions.is_empty(), "the pane stays for now");
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CloseChatSearch]));
        app.actions.clear();
        // Settings hide the pane, so Escape leaves them instead.
        app.page = Page::Settings;
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    #[test]
    fn escape_closes_the_chat_then_leaves_the_archive() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.show_archived = true;
        app.open_chat = Some("fixture".into());
        escape(&mut app, false, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::CloseChat]),
            "the open chat closes first"
        );
        app.actions.clear();
        app.open_chat = None;
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::ShowArchived(false)]
        ));
        app.actions.clear();
        app.show_archived = false;
        escape(&mut app, false, false);
        assert!(app.actions.is_empty(), "the chats have nothing to leave");
    }

    #[test]
    fn escape_returns_from_the_media_view_then_closes_the_info_panel() {
        use crate::model::{InfoPanel, InfoView, MediaTab};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Media(MediaTab::Links),
        });
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::ShowInfo(InfoView::Overview)]
        ));
        app.actions.clear();
        app.info.as_mut().unwrap().view = InfoView::Overview;
        // A group rename in the panel is cancelled before the panel closes.
        app.group_name_edit = Some("Rust".into());
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CloseGroupName]));
        app.actions.clear();
        app.group_name_edit = None;
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CloseInfo]));
    }

    /// What the composer is in the middle of goes first: a reply, an edit,
    /// staged files and suggestions are cancelled before the panel closes,
    /// and a focused composer with nothing to cancel still closes the panel
    /// rather than the chat.
    #[test]
    fn escape_cancels_composer_state_before_closing_the_info_panel() {
        use crate::model::{InfoPanel, InfoView};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Overview,
        });
        app.reply_to = Some("reply".into());
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CancelReply]));
        assert!(app.info.is_some(), "the panel stays");
        app.actions.clear();
        app.reply_to = None;
        app.emoji_start = Some(0);
        escape(&mut app, false, false);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::CloseEmojiSuggestions]
        ));
        app.actions.clear();
        app.emoji_start = None;
        app.stage(crate::app::Pending::File("unsent.png".into()));
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::ClearPending]));
        app.actions.clear();
        app.pending.clear();
        escape(&mut app, true, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::CloseInfo]),
            "the panel, not the chat: {:?}",
            app.actions
        );
    }

    #[test]
    fn escape_cancels_a_contact_rename_and_keeps_the_info_panel() {
        use crate::model::{InfoPanel, InfoView};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Overview,
        });
        app.contact_edit = Some(("Ada".into(), String::new()));
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CloseContactEdit]));
    }

    #[test]
    fn escape_returns_from_search_and_reply_before_closing_the_chat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.reply_to = Some("reply".into());
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CancelReply]));
        app.actions.clear();
        app.reply_to = None;
        app.search = "Ada".into();
        escape(&mut app, false, false);
        assert!(
            matches!(app.actions.as_slice(), [Action::Search(text), Action::FocusComposer] if text.is_empty())
        );
        app.actions.clear();
        app.search.clear();
        escape(&mut app, false, false);
        assert!(matches!(app.actions.as_slice(), [Action::CloseChat]));
    }

    fn app_with_chats(count: usize) -> (tempfile::TempDir, App, Vec<String>) {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let ids: Vec<String> = (0..count)
            .map(|index| format!("49170000{index:04}@s.whatsapp.net"))
            .collect();
        for (index, id) in ids.iter().enumerate() {
            let mut chat = Chat::new(id.clone(), format!("Chat {index:02}"));
            chat.last_activity = 100 - index as i64;
            app.chats.push(chat);
        }
        app.page = Page::Chats;
        (root, app, ids)
    }

    #[test]
    fn numbered_shortcuts_follow_pins_filters_search_and_archived_order() {
        let (_root, mut app, ids) = app_with_chats(4);
        app.chats[3].pinned = true;
        app.chats[2].archived = true;
        app.chats[1].locked = true;
        dispatch(&mut app, "1");
        assert!(app.actions.contains(&Action::OpenChat(ids[3].clone())));
        app.actions.clear();
        dispatch(&mut app, "2");
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));

        app.chat_filter = crate::model::ChatFilter::Unread;
        app.chats[0].unread = 1;
        app.actions.clear();
        dispatch(&mut app, "1");
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
        assert!(app.actions.contains(&Action::KeepUnread(ids[0].clone())));

        app.search = "Chat 02".into();
        app.search_selected = Some(ids[0].clone());
        app.actions.clear();
        dispatch(&mut app, "9");
        assert!(app.actions.is_empty());
        assert_eq!(app.search_selected.as_ref(), Some(&ids[0]));
        dispatch(&mut app, "1");
        assert_eq!(app.actions, [Action::OpenChat(ids[2].clone())]);
        assert!(app.search_selected.is_none());

        app.search.clear();
        app.show_archived = true;
        app.actions.clear();
        dispatch(&mut app, "1");
        assert_eq!(app.actions, [Action::OpenChat(ids[2].clone())]);
    }

    /// Ctrl+1..9 and Alt+Up/Down walk every account's unread chats by their
    /// rows, each opened in its own account.
    #[test]
    fn chat_shortcuts_walk_every_accounts_unread_rows() {
        let row = |account: &str, chat: &str, open: bool| crate::app::UnreadRow {
            account: crate::model::AccountId::parse(account).unwrap(),
            account_me: String::new(),
            account_name: String::new(),
            account_picture: None,
            chat: chat.into(),
            title: String::new(),
            picture: None,
            preview: String::new(),
            last_activity: 0,
            unread: 1,
            marked_unread: false,
            muted: false,
            mention: false,
            open,
        };
        let opens = |action: Option<Action>, account: &str, chat: &str| {
            matches!(action, Some(Action::OpenUnreadIn { account: a, chat: c })
                if a.as_str() == account && c == chat)
        };
        let rows = [
            row("2", "a", false),
            row("1", "b", true),
            row("2", "c", false),
        ];
        assert!(opens(all_unread_step(&rows, 0, Some(0)), "2", "a"));
        assert!(opens(all_unread_step(&rows, 1, None), "2", "c"));
        assert!(opens(all_unread_step(&rows, -1, None), "2", "a"));
        assert!(all_unread_step(&rows, 0, Some(5)).is_none());
        assert!(all_unread_step(&[], 1, None).is_none());
    }

    /// One number on screen and a second linked beside it.
    fn app_with_two_numbers() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path());
        let mut app = App::headless(dirs.clone(), crate::settings::Settings::default()).0;
        let second = crate::account::Account::detached(
            &dirs,
            crate::model::AccountId::parse("2").unwrap(),
            crate::settings::AccountSettings::default(),
        )
        .unwrap()
        .0;
        app.accounts.push(second);
        app.active = 0;
        app.page = Page::Chats;
        (root, app)
    }

    #[test]
    fn find_and_search_chats_have_distinct_targets_with_a_chat_open() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        dispatch(&mut app, "find");
        dispatch(&mut app, "search");
        assert_eq!(app.actions, [Action::OpenChatSearch, Action::FocusSearch]);
        app.actions.clear();
        app.page = Page::Settings;
        dispatch(&mut app, "find");
        assert_eq!(app.actions, [Action::FocusSettingsSearch]);
    }

    #[test]
    fn shortcut_queues_are_bound_to_the_account_and_current_view() {
        let (_root, mut app) = app_with_two_numbers();
        app.open_chat = Some("chat".into());
        let (_, first) = context(&app);
        app.active = 1;
        assert_ne!(first, context(&app).1);
        app.active = 0;
        app.open_chat = Some("another".into());
        assert_ne!(first, context(&app).1);
        app.open_chat = Some("chat".into());
        app.page = Page::Settings;
        assert_ne!(first, context(&app).1);
        app.dialog = Some(Dialog::Shortcuts);
        assert_eq!(context(&app).0, 1);
    }

    #[test]
    fn account_switch_wraps_and_respects_an_active_add_flow() {
        let (_root, mut app) = app_with_two_numbers();
        for (current, next) in [(0, 1), (1, 0)] {
            app.active = current;
            app.actions.clear();
            dispatch(&mut app, "switch");
            assert_eq!(
                app.actions,
                [Action::SwitchAccount(app.accounts[next].id.clone())]
            );
        }
        app.actions.clear();
        app.adding_account = true;
        dispatch(&mut app, "switch");
        assert!(app.actions.is_empty());
    }

    #[test]
    fn message_actions_stay_with_the_focused_history_and_skip_selection() {
        let (_root, mut app, chat) = app_with(vec![("text", crate::model::Content::text("Hello"))]);
        app.page = Page::Chats;
        dispatch(&mut app, "delete");
        assert!(app.actions.is_empty());
        app.messages_focused = true;
        dispatch(&mut app, "quote");
        assert!(app.actions.is_empty());
        dispatch(&mut app, "reply");
        assert_eq!(
            app.actions,
            [Action::Reply("text".into()), Action::FocusComposer]
        );
        app.actions.clear();
        app.selection = Some((chat, ["text".to_owned()].into_iter().collect()));
        dispatch(&mut app, "delete");
        assert!(app.actions.is_empty());
    }

    #[test]
    fn archive_and_unarchive_are_scoped_to_the_current_chat() {
        let (_root, mut app, ids) = app_with_chats(2);
        app.open_chat = Some(ids[1].clone());
        for archived in [true, false] {
            app.chats[1].archived = archived;
            app.actions.clear();
            dispatch(&mut app, "archive");
            assert_eq!(
                app.actions,
                [Action::SetArchived(ids[1].clone(), !archived)]
            );
        }
    }
}
