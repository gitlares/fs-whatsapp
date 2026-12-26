//! AppKit sidebar. The table owns scrolling and responder navigation. Rust
//! retains account-scoped actions, selection, filtering and the bounded window.
use super::{calls::Empty, labels, native_pages as pages, widgets};
use crate::{
    app::App,
    i18n::gettext,
    macos::{WindowHost, chat_list as table, labels as native},
    model::{Action, CallFilter, Chat, ChatActivity, ChatFilter, Dialog, Message, Page},
    theme::{self, Color32, Icon, Palette},
};
use std::{cell::RefCell, ffi::c_void};
use table::{ListEvent, Row, Run};
mod menu;
pub(crate) use menu::{ChatMenu, chat_menu};

const SEARCH: u8 = 1;
const STARRED: u8 = 2;
const UNREAD: u8 = 3;
const SECRET: u8 = 4;
const CALLS: u8 = 5;
const NEW_CALL: u8 = 6;
const COMMUNITIES: u8 = 7;
const UPDATES: u8 = 8;
const ARCHIVE: u8 = 9;
const LOCKED: u8 = 10;
const CHATS: u8 = 11;
const SCHEDULED: u8 = 12;

fn view(app: &App) -> u8 {
    match app.page {
        Page::Calls if app.new_call => NEW_CALL,
        Page::Calls => CALLS,
        Page::Communities => COMMUNITIES,
        Page::Updates => UPDATES,
        Page::Scheduled => SCHEDULED,
        _ if app.show_all_unread => UNREAD,
        _ if app.locked_folder_open() => LOCKED,
        _ if app.secret_code_matched() => SECRET,
        _ if app.show_starred => STARRED,
        _ if !app.search.trim().is_empty() => SEARCH,
        _ if app.show_archived => ARCHIVE,
        _ => CHATS,
    }
}

#[derive(Default)]
struct Sidebar {
    owner: Option<(crate::model::AccountId, u8)>,
    pending: Option<serde_json::Value>,
    events: Vec<(i32, String)>,
    focus: bool,
}
thread_local! {static STATE: RefCell<Sidebar> = RefCell::new(Sidebar::default());}

unsafe extern "C" {
    fn fs_chat_sidebar(
        view: *mut c_void,
        ppp: f64,
        bytes: *const u8,
        len: usize,
        click: extern "C" fn(i32, *const u8, usize),
    );
}

extern "C" fn click(kind: i32, bytes: *const u8, len: usize) {
    let text = if bytes.is_null() {
        String::new()
    } else {
        // SAFETY: Swift lends exactly len UTF-8 bytes for this callback.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) }).into_owned()
    };
    STATE.with_borrow_mut(|state| {
        if kind == 3
            && let Some((3, prior)) = state.events.last_mut()
        {
            *prior = text;
        } else {
            state.events.push((kind, text));
        }
    });
    crate::macos::wake_process();
}

pub fn sync(app: &App, ppp: f32, host: WindowHost<'_>, covered: bool) {
    let pending = STATE.with_borrow_mut(|state| state.pending.take());
    let Some(view) = host.view() else { return };
    let data = pending
        .filter(|_| {
            !covered
                && !app.app_lock.is_locked()
                && !app.media_overlay_up()
                && !app.call_screen_up()
        })
        .map(|frame| frame.to_string())
        .unwrap_or_default();
    // SAFETY: Swift decodes synchronously and retains only the static callback.
    unsafe { fs_chat_sidebar(view, ppp.into(), data.as_ptr(), data.len(), click) };
}

fn receive(app: &mut App, current: u8) -> Vec<ListEvent> {
    let owner = (app.core.id.clone(), current);
    let (changed, events) = STATE.with_borrow_mut(|state| {
        let changed = state.owner.as_ref() != Some(&owner);
        let mut events = std::mem::take(&mut state.events);
        if changed {
            // The same field survives the first edit, clearing a search and
            // matching the secret code. Never move edits to a different account.
            let same_field = |page| matches!(page, CHATS | ARCHIVE | SEARCH | SECRET);
            let preserve = state.owner.as_ref().is_some_and(|(id, page)| {
                *id == owner.0 && same_field(*page) && same_field(current)
            });
            events.retain(|(event, _)| preserve && *event == 3);
            state.focus = false;
        }
        state.owner = Some(owner);
        (changed, events)
    });
    let mut rows = table::take_events();
    if changed {
        rows.clear();
    }
    if app.dialog.is_some()
        || app.call_screen_up()
        || app.app_lock.is_locked()
        || app.media_overlay_up()
    {
        return Vec::new();
    }
    for (event, text) in events {
        match event {
            1 => match current {
                NEW_CALL => app.actions.push(Action::ShowNewCall(false)),
                UNREAD => app.actions.push(Action::ShowAllUnread(false)),
                STARRED => app.actions.push(Action::ToggleStarred),
                _ => {
                    if app.locked_folder {
                        app.actions.push(Action::CloseLockedFolder);
                    } else if app.show_archived {
                        app.actions.push(Action::ShowArchived(false));
                    }
                }
            },
            2 => {
                if let Some(action) = list_header_buttons(app).first() {
                    app.actions.push(match action {
                        HeaderButton::NewScheduled => Action::ShowDialog(Dialog::Schedule {
                            chat: app.open_chat.clone().unwrap_or_default(),
                            id: None,
                        }),
                        HeaderButton::NewChat => Action::ShowDialog(Dialog::NewChat),
                        HeaderButton::NewCall => Action::ShowNewCall(true),
                        HeaderButton::NewStatus => Action::ComposeStatus,
                        HeaderButton::RefreshCommunities => Action::RefreshCommunities,
                    });
                }
            }
            3 => match current {
                CALLS => app.calls_search = text,
                SCHEDULED => app.schedules.search = text,
                NEW_CALL => app.new_call_search = text,
                COMMUNITIES => app.communities_search = text,
                _ if app.search != text => app.actions.push(Action::Search(text)),
                _ => {}
            },
            4..=6 if current == SEARCH => search_keyboard(app, event),
            6 if current == SECRET => app.actions.push(Action::OpenLockedFolder),
            7 => match current {
                NEW_CALL if app.new_call_search.is_empty() => {
                    app.actions.push(Action::ShowNewCall(false))
                }
                NEW_CALL => app.new_call_search.clear(),
                CALLS => app.calls_search.clear(),
                SCHEDULED => app.schedules.search.clear(),
                COMMUNITIES => app.communities_search.clear(),
                _ => app.actions.push(Action::Search(String::new())),
            },
            _ => {}
        }
    }
    rows.retain(|event| {
        if let ListEvent::Focus(focus) = event {
            STATE.with_borrow_mut(|state| state.focus = *focus);
            false
        } else {
            true
        }
    });
    rows
}

fn focused() -> bool {
    STATE.with_borrow(|s| s.focus)
}

pub fn show(app: &mut App, rect: [f32; 4]) {
    let current = view(app);
    let mut escape = false;
    table::input(app, |key| match key {
        crate::macos::ControlInput::Text(text) => crate::macos::composer::insert(&text),
        crate::macos::ControlInput::Escape => escape = true,
    });
    if escape {
        super::keys::escape(app, false, false);
    }
    let first = STATE.with_borrow(|s| {
        s.owner
            .as_ref()
            .is_none_or(|(i, k)| i != &app.core.id || *k != current)
    });
    let events = receive(app, current);
    let [x, y, w, h] = rect;
    let locale = app.locale;
    let palette = app.palette;
    let (title, back) = match current {
        NEW_CALL => (gettext(locale, "New call"), true),
        UNREAD => (gettext(locale, "All accounts"), true),
        STARRED => (gettext(locale, "Starred"), true),
        LOCKED => (gettext(locale, "Locked chats"), true),
        _ if app.page == Page::Chats && app.show_archived => (gettext(locale, "Archived"), true),
        _ => (tab_title(app, &app.page), false),
    };
    let (symbol, tip) = match list_header_buttons(app).first() {
        Some(HeaderButton::NewChat) => (
            "square.and.pencil",
            format!("{} (⌘N)", gettext(locale, "New chat")),
        ),
        Some(HeaderButton::NewCall) => {
            ("phone.badge.plus", gettext(locale, "New call").into_owned())
        }
        Some(HeaderButton::NewStatus) => (
            "square.and.pencil",
            gettext(locale, "New status").into_owned(),
        ),
        Some(HeaderButton::RefreshCommunities) => (
            "arrow.clockwise",
            gettext(locale, "Refresh communities").into_owned(),
        ),
        Some(HeaderButton::NewScheduled) => (
            "calendar.badge.plus",
            gettext(locale, "Schedule message…").into_owned(),
        ),
        None => ("", String::new()),
    };
    let search = !matches!(current, UPDATES | UNREAD);
    let focus = search
        && app.dialog.is_none()
        && ((first && current == NEW_CALL) || std::mem::take(&mut app.focus_search));
    if app.focus_composer || focus {
        STATE.with_borrow_mut(|state| state.focus = false);
    }
    let (query, hint) = match current {
        COMMUNITIES => (
            &app.communities_search,
            gettext(locale, "Search communities or groups"),
        ),
        CALLS => (&app.calls_search, gettext(locale, "Search name or number")),
        SCHEDULED => (
            &app.schedules.search,
            gettext(locale, "Search scheduled messages"),
        ),
        NEW_CALL => (
            &app.new_call_search,
            gettext(locale, "Search name or number"),
        ),
        _ => (&app.search, gettext(locale, "Search")),
    };
    // Action::Search runs after the frame. Echo the newest edit until it does
    // so the field editor never receives the previous string or loses its caret.
    let query = if matches!(
        current,
        CHATS | ARCHIVE | SEARCH | SECRET | LOCKED | STARRED
    ) {
        app.actions
            .iter()
            .rev()
            .find_map(|action| match action {
                Action::Search(text) => Some(text),
                _ => None,
            })
            .unwrap_or(query)
    } else {
        query
    };
    let mut top = if search { 106. } else { 60. };
    if matches!(current, CALLS | SCHEDULED | CHATS | LOCKED | ARCHIVE) {
        top = 120.;
        chip_row(
            app,
            [x + 14., y + top, (w - 28.).max(1.), labels::CHIP_ROW_HEIGHT],
            false,
        );
        top += labels::CHIP_ROW_HEIGHT;
        if !matches!(current, CALLS | SCHEDULED) && !app.labels.is_empty() {
            top += 2.;
            chip_row(
                app,
                [x + 14., y + top, (w - 28.).max(1.), labels::CHIP_ROW_HEIGHT],
                true,
            );
            top += labels::CHIP_ROW_HEIGHT;
        }
        top += 6.;
    }
    let mut frame = serde_json::json!({
        "rect":rect,"title":title,"back":back,"backTitle":if current==NEW_CALL {gettext(locale,"Back to the calls")}else{gettext(locale,"Back to chats")},
        "symbol":symbol,"tip":tip,"search":search,"query":query,"hint":hint,"focus":focus,
        "text":palette.text.to_srgba_unmultiplied(),"secondary":palette.secondary.to_srgba_unmultiplied(),
        "fill":palette.tint(theme::TINT_HOVER).to_srgba_unmultiplied(),"top":top,
        "accent":palette.accent.to_srgba_unmultiplied(),"clear":gettext(locale,"Clear")
    });
    let body = [x, y + top, w, (h - top).max(0.)];
    if let Err(empty) = body_page(app, current, body, events) {
        frame["empty"] =
            serde_json::json!({"title":empty.title,"detail":empty.body,"icon":empty.icon.bytes()});
    }
    STATE.with_borrow_mut(|state| state.pending = Some(frame));
}

fn body_page(
    app: &mut App,
    current: u8,
    rect: [f32; 4],
    events: Vec<ListEvent>,
) -> Result<(), Empty> {
    let to_top = std::mem::take(&mut app.scroll_chats_to_top);
    let mut page = match current {
        NEW_CALL | CALLS => super::calls::list(app)?,
        UPDATES => super::updates::list(app)?,
        SCHEDULED => super::scheduled::list(app)?,
        COMMUNITIES => {
            let (mut page, actions) = super::communities::list(app)?;
            for event in events {
                if let ListEvent::Open(id) = event
                    && let Some(index) = page.rows.iter().position(|r| r.id == id)
                    && let Some(action) = actions[index].clone()
                {
                    app.actions.push(action);
                }
            }
            page.present(app, rect, focused());
            return Ok(());
        }
        SEARCH | STARRED | UNREAD | SECRET => return secondary(app, current, rect, events),
        _ => return list(app, rect, to_top, events),
    };
    for event in events {
        if current == UPDATES {
            super::updates::activate(&page, event, &mut app.actions)
        } else if current == SCHEDULED {
            super::scheduled::activate(app, event)
        } else {
            super::calls::activate(&page, event, &mut app.actions)
        }
    }
    page.present(app, rect, focused());
    Ok(())
}

fn search_keyboard(app: &mut App, key: i32) {
    let (down, up, enter) = (key == 4, key == 5, key == 6);
    let chats: Vec<_> = app
        .visible_chats()
        .into_iter()
        .map(|chat| chat.id.clone())
        .collect();
    if chats.is_empty() {
        app.search_selected = None;
        return;
    }
    let before = app.search_selected.clone();
    let mut index = before
        .as_ref()
        .and_then(|selected| chats.iter().position(|chat| chat == selected));
    if down {
        index = Some(index.map_or(0, |index| (index + 1).min(chats.len() - 1)));
    }
    if up {
        index = index.map(|index| index.saturating_sub(1));
    }
    app.search_selected = index.map(|index| chats[index].clone());
    if app.search_selected != before {
        let selected = app.search_selected.clone();
        app.scroll_chat_into_view = selected;
    }
    if enter {
        let chat = app
            .search_selected
            .clone()
            .unwrap_or_else(|| chats[0].clone());
        app.actions.push(Action::Search(String::new()));
        app.actions.push(Action::OpenChat(chat));
    }
}

/// The header's title beside our avatar: the tab the list shows.
fn tab_title(app: &App, page: &Page) -> std::borrow::Cow<'static, str> {
    // Each name is asked for by itself: a name chosen first, then
    // translated, is one the template never hears of.
    match page {
        Page::Calls => crate::i18n::gettext(app.locale, "Calls"),
        Page::Updates => crate::i18n::gettext(app.locale, "Updates"),
        Page::Communities => crate::i18n::gettext(app.locale, "Communities"),
        Page::Scheduled => crate::i18n::gettext(app.locale, "Scheduled"),
        _ => crate::i18n::gettext(app.locale, "Chats"),
    }
}
/// A button on the right of the chat list header's first row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderButton {
    NewChat,
    NewCall,
    NewStatus,
    RefreshCommunities,
    NewScheduled,
}

/// The buttons the list header draws for what it shows: none over the
/// new-call list or the starred messages, whose Back leads out of them.
fn list_header_buttons(app: &App) -> Vec<HeaderButton> {
    if app.page == Page::Communities {
        return vec![HeaderButton::RefreshCommunities];
    }
    if app.page == Page::Scheduled {
        // It writes to the chat beside the list.
        return if app.current_chat().is_some_and(|chat| chat.can_send()) {
            vec![HeaderButton::NewScheduled]
        } else {
            Vec::new()
        };
    }
    let calls = app.page == Page::Calls;
    if app.page == Page::Updates {
        return vec![HeaderButton::NewStatus];
    }
    if (calls && app.new_call) || (!calls && (app.show_starred || app.show_all_unread)) {
        return Vec::new();
    }
    vec![if calls {
        HeaderButton::NewCall
    } else {
        HeaderButton::NewChat
    }]
}

/// Whether a filter's chip reads as chosen: the filters let go while a label,
/// the archive or the locked folder is open.
fn filter_selected(app: &App, filter: ChatFilter) -> bool {
    !app.locked_folder_open()
        && !app.show_archived
        && app.label_filter.is_none()
        && app.chat_filter == filter
}

/// Apply a filter activation from AppKit.
pub(super) fn apply_native_filter(app: &mut App, id: &str) {
    if id == "channel-menu" {
        let now = crate::util::now();
        let muted = app
            .chats
            .iter()
            .filter(|c| c.is_channel())
            .all(|c| c.muted(now));
        app.actions.push(Action::MuteAllChannels(!muted));
        return;
    }
    if let Some(key) = id.strip_prefix("scheduled:") {
        if app.page == Page::Scheduled {
            super::scheduled::choose(app, key);
        }
        return;
    }
    if let Some(key) = id.strip_prefix("calls:") {
        if app.page == Page::Calls
            && !app.new_call
            && let Some(filter) = CallFilter::EVERY
                .iter()
                .find(|f| f.key().as_deref().unwrap_or("all") == key)
        {
            let next = if *filter == app.call_filter {
                CallFilter::All
            } else {
                *filter
            };
            if next != app.call_filter {
                app.actions.push(Action::SetCallFilter(next));
            }
        }
        return;
    }
    let Some(filter) = id
        .parse::<usize>()
        .ok()
        .and_then(|index| ChatFilter::EVERY.get(index))
        .copied()
    else {
        return;
    };
    // A second click on the active chip returns to every chat.
    let next = filter.on_press(filter_selected(app, filter));
    app.actions.push(Action::SetChatFilter(next));
}

fn chip_row(app: &App, rect: [f32; 4], custom: bool) {
    let mut items = Vec::new();
    let mut add = |id: String,
                   name: &str,
                   count: usize,
                   selected: bool,
                   dot: Option<[u8; 4]>,
                   tooltip: String| {
        items.push(native::Item {
            id,
            name: name.into(),
            manage: false,
            focus: false,
            selected,
            dot,
            rect: crate::macos::pack([rect[0], rect[1], 0., 28.]),
            count: if count > 0 {
                count.to_string()
            } else {
                String::new()
            },
            access: widgets::unread_chats_label(app.locale, name, count),
            tooltip,
            icon: &[],
        });
    };
    if custom {
        for label in fs_whats_core::labels::unread_rows(&app.core) {
            add(
                label.id.to_owned(),
                label.name,
                label.chats,
                labels::active_label(app) == Some(label.id),
                Some(labels::color_of(&app.palette, label.color_hex)),
                String::new(),
            );
        }
        let manage = gettext(app.locale, "Manage labels").into_owned();
        items.push(native::Item {
            id: String::new(),
            name: String::new(),
            manage: true,
            selected: false,
            focus: false,
            dot: None,
            rect: crate::macos::pack([rect[0], rect[1], 28., 28.]),
            count: String::new(),
            tooltip: manage.clone(),
            access: manage,
            icon: Icon::Plus.bytes(),
        });
    } else if app.page == Page::Scheduled {
        for filter in super::scheduled::Filter::EVERY {
            add(
                format!("scheduled:{}", filter.key()),
                &filter.label(app.locale),
                0,
                app.schedules.filter == filter,
                None,
                String::new(),
            );
        }
    } else if app.page == Page::Calls {
        for filter in CallFilter::EVERY {
            add(
                format!("calls:{}", filter.key().as_deref().unwrap_or("all")),
                &filter.label(app.locale),
                0,
                app.call_filter == filter,
                None,
                String::new(),
            );
        }
    } else {
        let counts = ChatFilter::unread_counts(&app.chats);
        for filter in ChatFilter::EVERY {
            let count = if filter == ChatFilter::All {
                0
            } else {
                counts[filter as usize]
            };
            let context = if filter == ChatFilter::Channels {
                let now = crate::util::now();
                if app
                    .chats
                    .iter()
                    .filter(|c| c.is_channel())
                    .all(|c| c.muted(now))
                {
                    gettext(app.locale, "Unmute all channels").into_owned()
                } else {
                    gettext(app.locale, "Mute all channels").into_owned()
                }
            } else {
                String::new()
            };
            add(
                (filter as u8).to_string(),
                &filter.label(app.locale),
                count,
                filter_selected(app, filter),
                None,
                context,
            );
        }
    }
    native::submit(native::Frame {
        row: if custom {
            native::Row::Labels
        } else {
            native::Row::Filters
        },
        rect,
        hidden: false,
        fade: Some(16.),
        fade_left: Some(16.),
        items,
        style: labels::native_style(&app.palette),
    });
}

fn empty(app: &App, icon: Icon, title: &'static str, body: &'static str) -> Empty {
    Empty {
        icon,
        title: gettext(app.locale, title).into_owned(),
        body: gettext(app.locale, body).into_owned(),
    }
}

fn list(app: &mut App, rect: [f32; 4], to_top: bool, events: Vec<ListEvent>) -> Result<(), Empty> {
    use crate::macos::chat_list as native;
    let order = app.visible_chat_indices();
    if order.is_empty() {
        if app.locked_folder_open() {
            return Err(empty(
                app,
                Icon::LockOpen,
                "No locked chats",
                "Lock a chat from its context menu to hide it here.",
            ));
        }
        let locale = app.locale;
        let (title, body) = if app.show_archived {
            (
                crate::i18n::gettext(locale, "Nothing archived"),
                crate::i18n::gettext(locale, "Archived chats appear here."),
            )
        } else if app.chat_filter != ChatFilter::All {
            let title = match app.chat_filter {
                ChatFilter::Unread => crate::i18n::gettext(locale, "No unread chats"),
                ChatFilter::Private => crate::i18n::gettext(locale, "No private chats"),
                ChatFilter::Channels => crate::i18n::gettext(locale, "No channels"),
                ChatFilter::Favorites => crate::i18n::gettext(locale, "No favorites yet"),
                _ => crate::i18n::gettext(locale, "No groups"),
            };
            (
                title,
                crate::i18n::gettext(locale, "Choose All to see every chat."),
            )
        } else if app.syncing {
            (
                crate::i18n::gettext(locale, "Loading your chats"),
                crate::i18n::gettext(locale, "Receiving history from your phone."),
            )
        } else {
            (
                crate::i18n::gettext(locale, "No chats yet"),
                crate::i18n::gettext(locale, "Use New chat to message a contact or yourself."),
            )
        };

        return Err(Empty {
            icon: Icon::MessageCircle,
            title: title.into_owned(),
            body: body.into_owned(),
        });
    }
    if native::keeping_focus(app.focus_composer) {
        app.focus_composer = false;
        STATE.with_borrow_mut(|s| s.focus = true);
    }
    let total = order.len();
    // The archive and the locked folder have no Unread chip to keep a chat in.
    let keeps_unread = !app.show_archived && !app.locked_folder_open();
    #[cfg(feature = "demo")]
    if native::ready()
        && let Some(chat) = app.open_chat_menu.take()
        && let Some(row) = app.chat(&chat)
    {
        native::present_menu(
            app.settings.zoom,
            chat_menu(app, row),
            [rect[0] + 12.0, rect[1] + 8.0],
        );
    }
    for event in events {
        use native::ListEvent;
        match event {
            ListEvent::Open(chat) => {
                if !order.iter().any(|&i| app.chats[i].id == chat) {
                    continue;
                }
                app.actions.push(Action::OpenChat(chat.clone()));
                if keeps_unread {
                    app.actions.push(Action::KeepUnread(chat));
                }
            }
            ListEvent::Menu(chat, at) => {
                if let Some(row) = app.chat(&chat)
                    && (!row.locked || app.locked_folder_open())
                {
                    native::present_menu(app.settings.zoom, chat_menu(app, row), at);
                }
            }
            ListEvent::Enter => app.actions.push(Action::FocusComposer),
            ListEvent::Text(text) => {
                if app.open_chat.is_some() {
                    app.actions.push(Action::FocusComposer);
                    native::type_later(app, text);
                }
            }
            ListEvent::Focus(_) => {}
            ListEvent::Moved | ListEvent::Voice(_) | ListEvent::Button(_) => {}
            step @ (ListEvent::Step(_) | ListEvent::Home | ListEvent::End | ListEvent::Page(_)) => {
                let (_, visible) = native::visible();
                let chats: Vec<String> = order
                    .iter()
                    .map(|&index| app.chats[index].id.clone())
                    .collect();
                if let Some(next) = native::target(
                    &chats,
                    app.open_chat.as_deref(),
                    &step,
                    visible.saturating_sub(1),
                ) {
                    let chat = chats[next].clone();
                    app.scroll_chat_into_view = Some(chat.clone());
                    app.actions.push(Action::OpenChat(chat.clone()));
                    if keeps_unread {
                        app.actions.push(Action::KeepUnread(chat));
                    }
                    native::keep_focus();
                }
            }
        }
    }
    let row_height = theme::ROW_HEIGHT;
    let (first, count) = native::visible();
    let count = if count == 0 {
        (rect[3] / row_height).ceil() as usize + 1
    } else {
        count
    };
    let range = native::window(first, count, total);
    let palette = app.palette;
    let now = crate::util::now();
    let rows: Vec<native::Row> = range
        .clone()
        .map(|index| {
            let chat = app.chats[order[index]].clone();
            native_row(app, &chat, now)
        })
        .collect();
    let target = app.scroll_chat_into_view.as_ref().and_then(|target| {
        order
            .iter()
            .position(|&index| app.chats[index].id == *target)
    });
    let mut offset = None;
    if let Some(target) = target {
        offset = Some(row_scroll_offset(
            offset.unwrap_or_else(native::offset),
            rect[3],
            target,
            row_height,
            0.0,
        ));
        app.scroll_chat_into_view = None;
    } else if to_top && native::offset() <= row_height {
        offset = Some(0.0);
    }
    let selected = app.open_chat.clone().unwrap_or_default();
    let focus = focused();
    native::submit(native::Frame {
        rect,
        hidden: false,
        focus,
        offset,
        rows,
        start: range.start,
        total,
        selected,
        style: native_style(&palette),
        icons: super::native_pages::icons(),
        label: crate::i18n::gettext(app.locale, "Chats").into_owned(),
        page: view(app) + 10,
        headings: [0; 3],
    });
    Ok(())
}
pub(super) fn native_style(palette: &Palette) -> crate::macos::chat_list::Style {
    let rgba = |color: Color32| color.to_srgba_unmultiplied();
    let (selected, hover) = if palette.vibrant() {
        (
            palette.tint(theme::TINT_SELECTED),
            palette.tint(theme::TINT_HOVER),
        )
    } else {
        (palette.surface_active, palette.surface_hover)
    };
    crate::macos::chat_list::Style {
        accent: rgba(palette.accent),
        on_accent: rgba(palette.on_accent),
        dim: rgba(palette.dim),
        text: rgba(palette.text),
        surface: rgba(palette.surface),
        selected_fill: rgba(selected),
        hover_fill: rgba(hover),
        selected_edge: rgba(palette.raised_edge(palette.surface_active)),
        hover_edge: rgba(palette.raised_edge(palette.surface_hover)),
        shadow: rgba(palette.bubble_shadow().color.gamma_multiply(0.6)),
        vibrant: u8::from(palette.vibrant()),
    }
}

/// A chat row's contents for AppKit: what `row` and `paint_row_head` draw,
/// in plain data.
fn native_row(app: &mut App, chat: &Chat, now: i64) -> crate::macos::chat_list::Row {
    use crate::macos::chat_list::{Row, Run, flag};
    let palette = app.palette;
    let locale = app.locale;
    let rgba = |color: Color32| color.to_srgba_unmultiplied();
    let title = app.chat_title(chat);
    let muted = chat.muted(now);
    let unread = chat.looks_unread();
    let picture = app.avatar(&chat.id);
    let community = super::communities::chat_badge(app, chat);
    let preview_color = if unread && !muted {
        palette.secondary
    } else {
        palette.dim
    };
    let mut row = Row {
        id: chat.id.clone(),
        access: unread_announcement(locale, &title, chat),
        picture: picture
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        avatar_fill: rgba(palette.avatar(crate::util::hue(&chat.id))),
        name_rgba: rgba(palette.text),
        stamp: if chat.last_activity > 0 {
            crate::util::chat_stamp(locale, chat.last_activity)
        } else {
            String::new()
        },
        stamp_rgba: rgba(if unread && !muted {
            palette.accent
        } else {
            palette.dim
        }),
        ..Default::default()
    };
    match widgets::placeholder(&title, &chat.id) {
        widgets::Placeholder::Icon(Icon::Users) => row.placeholder = 1,
        widgets::Placeholder::Icon(_) => row.placeholder = 2,
        widgets::Placeholder::Initials(initials) => row.initials = initials,
    }
    row.title = title;
    row.dots = label_dots(app, chat)
        .into_iter()
        .map(|(name, color)| crate::macos::chat_list::Dot { name, rgba: color })
        .collect();
    if !row.dots.is_empty() {
        let names: Vec<&str> = row.dots.iter().map(|dot| dot.name.as_str()).collect();
        row.access = format!(
            "{}. {}",
            row.access,
            crate::i18n::gettext(locale, "Labels: {names}").replace("{names}", &names.join(", "))
        );
    }
    let mut flags = 0;
    if chat.disappearing_timer().is_some() {
        flags |= flag::DISAPPEARING;
    }
    if unread {
        flags |= flag::NAME_BOLD;
        if chat.unread > 0 {
            row.badge = 1;
            row.badge_text = if chat.unread > 99 {
                "99+".to_owned()
            } else {
                chat.unread.to_string()
            };
        } else if chat.marked_unread {
            row.badge = 2;
        }
    }
    if muted {
        flags |= flag::MUTED | flag::BADGE_MUTED;
    }
    // A mention calls even in a muted chat, as on WhatsApp.
    if chat.unread > 0 && chat.unread_mention.is_some() {
        flags |= flag::MENTION;
    }
    if chat.pinned {
        flags |= flag::PINNED;
    }
    if let Some((name, color)) = community {
        flags |= flag::COMMUNITY;
        row.community = name;
        row.community_rgba = color;
    }
    let run = |text: String, weight: u8, color: Color32| Run {
        text,
        weight,
        rgba: rgba(color),
    };
    let typing = app.typing_in(&chat.id);
    if !typing.is_empty() {
        let recording = typing[0].2 == ChatActivity::RecordingAudio;
        let name = typing[0].1.trim_start_matches('~');
        let who = if chat.is_group() && recording {
            crate::i18n::gettext(locale, "{name} is recording audio…").replace("{name}", name)
        } else if chat.is_group() {
            crate::i18n::gettext(locale, "{name} is typing…").replace("{name}", name)
        } else if recording {
            crate::i18n::gettext(locale, "recording audio…").into_owned()
        } else {
            crate::i18n::gettext(locale, "typing…").into_owned()
        };
        row.runs.push(run(who, 1, palette.accent));
    } else if let Some(draft) = app.draft_preview(&chat.id) {
        // Unsent text waits here as in WhatsApp, marked in the accent.
        let label = format!("{} ", crate::i18n::gettext(locale, "Draft:"));
        row.runs.push(run(label, 1, palette.accent));
        row.runs.push(run(clip_preview(&draft), 0, preview_color));
    } else if let Some(last) = &chat.last {
        let mut prefix = String::new();
        if last.from_me {
            flags |= flag::TICK_SLOT;
            let status = super::conversation::display_delivery(
                last.status,
                last.from_me,
                chat.kind,
                app.account_receipts_off,
            );
            use crate::model::Delivery;
            row.tick = match status {
                Delivery::None => 0,
                Delivery::Pending => 1,
                Delivery::Sent => 2,
                Delivery::Failed => 4,
                Delivery::Read | Delivery::Delivered | Delivery::Played => 3,
            };
            row.tick_rgba = rgba(match status {
                crate::model::Delivery::Read | crate::model::Delivery::Played => palette.read,
                crate::model::Delivery::Failed => palette.danger,
                _ => palette.secondary,
            });
        } else if chat.is_group() {
            let sender = app.display_name_or(&last.sender, last.sender_name.as_deref());
            let first = app.short_name(&last.sender, &sender);
            prefix = format!("{first}: ");
            row.runs.push(run(prefix.clone(), 0, preview_color));
        }
        // The row runs the message's lines together, as WhatsApp and
        // Telegram do, so a short first line reads on to an ellipsis.
        let text = crate::markup::plain(&app.resolve_mention_tokens(&last.full_in(locale)), &[]);
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let long = words.chars().count() > 36;
        row.runs.push(run(clip_preview(&words), 0, preview_color));
        // The whole message, when the row cuts it short or runs its lines together.
        if long || last.full.trim_end() != last.summary {
            let full: String = last.full_in(locale).chars().take(2_000).collect();
            let full = crate::markup::plain(&app.resolve_mention_tokens(&full), &[]);
            row.tooltip = format!("{prefix}{}", full.trim_end());
        }
    }
    row.flags = flags;
    row
}

/// The local labels a chat wears, in the manager's order, with their colours.
pub(super) fn label_dots(app: &App, chat: &Chat) -> Vec<(String, [u8; 4])> {
    if chat.labels.is_empty() {
        return Vec::new();
    }
    app.labels
        .iter()
        .filter(|label| app.chat_wears(chat, &label.id))
        .map(|label| {
            (
                label.name.clone(),
                labels::color_of(&app.palette, &label.color_hex),
            )
        })
        .collect()
}

/// A preview line needs no more text than a row can show.
fn clip_preview(text: &str) -> String {
    text.chars().take(240).collect()
}

/// Returns the smallest offset that fully reveals a fixed-height row.
fn row_scroll_offset(
    current: f32,
    viewport_height: f32,
    row: usize,
    row_height: f32,
    spacing: f32,
) -> f32 {
    let top = row as f32 * (row_height + spacing);
    let bottom = top + row_height;
    if top < current {
        top
    } else if bottom > current + viewport_height {
        (bottom - viewport_height).max(0.0)
    } else {
        current
    }
}
fn unread_announcement(locale: crate::i18n::Locale, title: &str, chat: &Chat) -> String {
    use crate::i18n::{gettext, ngettext};
    let count = chat.unread;
    // A chat marked unread by hand has no count to read, so it must not
    // announce zero; a count reads in this language's own plural form. Each
    // message is asked for by itself, where the template can find it.
    let state = if chat.marked_unread && count == 0 {
        gettext(locale, "unread").into_owned()
    } else if chat.unread_mention.is_some() {
        ngettext(
            locale,
            "{} unread message, mentioned you",
            "{} unread messages, mentioned you",
            count,
        )
        .replace("{}", &count.to_string())
    } else {
        ngettext(locale, "{} unread message", "{} unread messages", count)
            .replace("{}", &count.to_string())
    };
    format!("{title}, {state}")
}

fn secondary(
    app: &mut App,
    current: u8,
    rect: [f32; 4],
    events: Vec<ListEvent>,
) -> Result<(), Empty> {
    // Only visible rows and a small margin may trigger avatar lookups,
    // markup parsing or string copies. Section positions remain known to
    // NSTableView outside that window, so scrolling never changes row heights.
    let (first, count) = table::visible();
    let count = count.max((rect[3] / theme::ROW_HEIGHT).ceil() as usize + 1);
    let mut total = 1;
    let mut start = 0;
    let mut headings = [0; 3];
    let mut rows = Vec::<Row>::new();
    let mut selected = String::new();
    let mut choices = Vec::<(String, Action)>::new();
    let locale = app.locale;
    let p = app.palette;
    let mut offset = None;
    let mut push = |mut row: Row, id: String, action: Action| {
        row.id = id.clone();
        choices.push((id, action));
        rows.push(row);
    };
    let heading = |text: &'static str| Row {
        id: format!("heading:{text}"),
        kind: table::kind::HEADING,
        title: gettext(locale, text).into_owned(),
        name_rgba: p.secondary.to_srgba_unmultiplied(),
        ..Default::default()
    };
    let run = |text: String| Run {
        text,
        weight: 0,
        rgba: p.dim.to_srgba_unmultiplied(),
    };
    let label = match current {
        SECRET => {
            let title = gettext(locale, "Locked chats").into_owned();
            let row = Row {
                title: title.clone(),
                access: title.clone(),
                stamp: app.locked_count().to_string(),
                name_rgba: p.text.to_srgba_unmultiplied(),
                stamp_rgba: p.accent.to_srgba_unmultiplied(),
                avatar_fill: p.accent.to_srgba_unmultiplied(),
                initials: "🔓".into(),
                ..Default::default()
            };
            push(row, "unlock".into(), Action::OpenLockedFolder);
            title
        }
        UNREAD => {
            if app.all_unread.is_empty() {
                return Err(empty(
                    app,
                    Icon::Inbox,
                    "No unread chats",
                    "New messages from every account appear here.",
                ));
            }
            total = app.all_unread.len();
            let range = table::window(first, count, total);
            start = range.start;
            for item in &app.all_unread[range] {
                let id = format!("{}:{}", item.account.as_str(), item.chat);
                if item.open {
                    selected = id.clone();
                }
                let mut row = pages::avatar_row(
                    &p,
                    id.clone(),
                    &item.title,
                    &item.chat,
                    item.picture.clone(),
                );
                row.access = format!("{}, {}", item.title, item.account_name);
                row.tooltip = item.account_name.clone();
                row.stamp = crate::util::chat_stamp(locale, item.last_activity);
                row.stamp_rgba = if item.muted { p.dim } else { p.accent }.to_srgba_unmultiplied();
                row.flags = table::flag::NAME_BOLD;
                if item.mention {
                    row.flags |= table::flag::MENTION;
                }
                if item.muted {
                    row.flags |= table::flag::MUTED | table::flag::BADGE_MUTED;
                }
                if item.unread > 0 {
                    row.badge = 1;
                    row.badge_text = pages::badge_text(item.unread);
                } else if item.marked_unread {
                    row.badge = 2;
                }
                row.account_picture = item
                    .account_picture
                    .as_ref()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                row.account_name = item.account_name.clone();
                row.account_fill = p
                    .avatar(crate::util::hue(&item.account_me))
                    .to_srgba_unmultiplied();
                row.runs.push(Run {
                    text: format!("{} · ", item.account_name),
                    weight: 1,
                    rgba: p.accent.to_srgba_unmultiplied(),
                });
                row.runs.push(run(clip_preview(&item.preview)));
                push(
                    row,
                    id,
                    Action::OpenUnreadIn {
                        account: item.account.clone(),
                        chat: item.chat.clone(),
                    },
                );
            }
            gettext(locale, "All accounts").into_owned()
        }
        STARRED => {
            let stars: Vec<_> = app
                .starred
                .iter()
                .enumerate()
                .filter(|(_, s)| !app.chat(&s.message.chat).is_some_and(|chat| chat.locked))
                .map(|(i, _)| i)
                .collect();
            if stars.is_empty() {
                return Err(empty(
                    app,
                    Icon::Star,
                    "No starred messages",
                    "Right-click a message and choose Star to keep it here.",
                ));
            }
            total = stars.len();
            let range = table::window(first, count, total);
            start = range.start;
            for &index in &stars[range] {
                let message = app.starred[index].message.clone();
                let mut row = message_row(app, &message);
                row.tooltip = crate::markup::plain(
                    &app.resolve_mention_tokens(&message.content.full_summary_in(locale)),
                    &[],
                );
                row.stamp = format!("★ {}", row.stamp);
                push(
                    row,
                    format!("star:{}:{}", message.chat, message.id),
                    Action::OpenMessage {
                        chat: message.chat,
                        message: message.id,
                    },
                );
            }
            gettext(locale, "Starred").into_owned()
        }
        _ => {
            let chats = app.visible_chat_indices();
            let contacts = app.matching_contacts();
            let needle = crate::util::search_key(app.search.trim());
            let offer_self = !needle.is_empty()
                && app.me.is_some()
                && app.offers_self(&needle)
                && !chats
                    .iter()
                    .any(|&i| app.me.as_ref() == Some(&app.chats[i].id));
            let hits: Vec<_> = app
                .search_hits
                .iter()
                .enumerate()
                .filter(|(_, hit)| !app.chat(&hit.chat).is_some_and(|chat| chat.locked))
                .map(|(index, _)| index)
                .collect();
            total = 0;
            for (section, size) in [
                chats.len(),
                hits.len(),
                contacts.len() + usize::from(offer_self),
            ]
            .into_iter()
            .enumerate()
            {
                if size > 0 {
                    headings[section] = total + 1;
                    total += size + 1;
                }
            }
            if total == 0 {
                return Err(empty(
                    app,
                    Icon::Search,
                    "No results",
                    "Try another name, number, or message text.",
                ));
            }
            let range = table::window(first, count + 3, total);
            start = range.start;
            let contact_ids: Vec<_> = contacts
                .into_iter()
                .enumerate()
                .filter_map(|(index, c)| {
                    let row = headings[2] + usize::from(offer_self) + index;
                    range.contains(&row).then(|| c.id.clone())
                })
                .collect();
            let now = crate::util::now();
            if let Some(target) = &app.scroll_chat_into_view
                && let Some(index) = chats.iter().position(|&i| app.chats[i].id == *target)
            {
                // The first row is a 36-point heading.
                offset = Some(
                    row_scroll_offset(table::offset() - 36., rect[3], index, theme::ROW_HEIGHT, 0.)
                        + 36.,
                );
                app.scroll_chat_into_view = None;
            }
            for (section, title) in ["Chats", "Messages", "Contacts"].into_iter().enumerate() {
                let base = headings[section];
                if base == 0 {
                    continue;
                }
                if range.contains(&(base - 1)) {
                    push(
                        heading(title),
                        format!("heading:{section}"),
                        Action::FocusComposer,
                    );
                }
                let from = range.start.saturating_sub(base);
                let to = range.end.saturating_sub(base);
                match section {
                    0 => {
                        for &i in &chats[from.min(chats.len())..to.min(chats.len())] {
                            let chat = app.chats[i].clone();
                            let id = format!("chat:{}", chat.id);
                            if app.search_selected.as_ref() == Some(&chat.id) {
                                selected = id.clone();
                            }
                            push(native_row(app, &chat, now), id, Action::OpenChat(chat.id));
                        }
                    }
                    1 => {
                        for &i in &hits[from.min(hits.len())..to.min(hits.len())] {
                            let hit = app.search_hits[i].clone();
                            push(
                                message_row(app, &hit),
                                format!("hit:{}:{}", hit.chat, hit.id),
                                Action::OpenMessage {
                                    chat: hit.chat,
                                    message: hit.id,
                                },
                            );
                        }
                    }
                    _ => {
                        if offer_self
                            && range.contains(&base)
                            && let Some(me) = app.me.clone()
                        {
                            let title = app.self_title();
                            let mut row =
                                pages::avatar_row(&p, "self".into(), &title, &me, app.avatar(&me));
                            row.runs
                                .push(run(gettext(locale, "Message yourself").into_owned()));
                            row.access = title;
                            push(row, "self".into(), Action::MessageYourself);
                        }
                        for id in &contact_ids {
                            let name = app.display_name(id);
                            let mut row =
                                pages::avatar_row(&p, id.clone(), &name, id, app.avatar(id));
                            row.access = name.clone();
                            if let Some(phone) = crate::model::phone_of(id) {
                                row.runs.push(run(crate::util::phone(phone)));
                            }
                            push(
                                row,
                                format!("contact:{id}"),
                                Action::StartChat {
                                    id: id.clone(),
                                    name,
                                    dismiss_dialog: true,
                                },
                            );
                        }
                    }
                }
            }
            gettext(locale, "Search").into_owned()
        }
    };
    for event in events {
        match event {
            ListEvent::Step(direction) if current == SEARCH => {
                search_keyboard(app, if direction < 0 { 5 } else { 4 })
            }
            ListEvent::Enter if current == SEARCH => search_keyboard(app, 6),
            ListEvent::Enter if current == SECRET => app.actions.push(Action::OpenLockedFolder),
            ListEvent::Open(id) if !id.starts_with("heading:") => {
                if let Some((_, action)) = choices.iter().find(|(key, _)| *key == id) {
                    app.actions.push(action.clone());
                }
            }
            ListEvent::Menu(id, at) => {
                if let Some(chat) = id.strip_prefix("chat:").and_then(|id| app.chat(id))
                    && !chat.locked
                {
                    table::present_menu(app.settings.zoom, chat_menu(app, chat), at);
                } else if current == STARRED
                    && let Some((_, Action::OpenMessage { chat, message })) =
                        choices.iter().find(|(key, _)| *key == id)
                {
                    starred_menu(app, chat, message);
                }
            }
            _ => {}
        }
    }
    table::submit(table::Frame {
        rect,
        hidden: false,
        focus: focused(),
        offset,
        total,
        rows,
        start,
        headings,
        selected,
        style: native_style(&p),
        icons: pages::icons(),
        label,
        page: current + 10,
    });
    Ok(())
}
fn message_row(app: &mut App, hit: &Message) -> Row {
    let title = app.chat_title_of(&hit.chat);
    let picture = app.avatar(&hit.chat);
    let mut row = pages::avatar_row(&app.palette, String::new(), &title, &hit.chat, picture);
    row.access = title;
    row.stamp = crate::util::chat_stamp(app.locale, hit.timestamp);
    row.stamp_rgba = app.palette.dim.to_srgba_unmultiplied();
    let mut text = String::new();
    if hit.from_me {
        text = format!("{}: ", gettext(app.locale, "You"));
    } else if crate::model::ChatKind::from_id(&hit.chat) == crate::model::ChatKind::Group {
        let sender = app.display_name_or(&hit.sender, hit.sender_name.as_deref());
        text = format!("{}: ", app.short_name(&hit.sender, &sender));
    }
    text.push_str(&app.preview_line(&hit.summary_in(app.locale), hit));
    row.runs.push(Run {
        text: clip_preview(&text),
        weight: 0,
        rgba: app.palette.dim.to_srgba_unmultiplied(),
    });
    row
}

fn starred_menu(app: &mut App, chat: &str, id: &str) {
    let Some(entry) = app
        .starred
        .iter()
        .find(|s| s.message.id == id && s.message.chat == chat)
    else {
        return;
    };
    let message = &entry.message;
    let mut options = vec![(
        "Go to message",
        Action::OpenMessage {
            chat: chat.into(),
            message: id.into(),
        },
    )];
    if let Some(action) = super::conversation::copy_key_action(message, &|id| app.mention_name(id))
    {
        let label = if matches!(action, Action::CopyImage(_)) {
            "Copy image"
        } else {
            "Copy text"
        };
        options.push((label, action));
    }
    options.push((
        "Unstar",
        Action::SetStar {
            chat: chat.into(),
            message: id.into(),
            starred: false,
        },
    ));
    if crate::app::can_select(&message.content) {
        options.push(("Forward", super::conversation::forward_action(chat, id)));
    }
    options.push((
        "Delete for me",
        Action::ShowDialog(Dialog::ConfirmDeleteMessage {
            chat: chat.into(),
            message: id.into(),
            for_everyone: false,
        }),
    ));
    let items = options
        .iter()
        .map(|(label, _)| crate::swift_bridge::HistoryMenuItem {
            title: gettext(app.locale, label).into_owned(),
            enabled: true,
        })
        .collect();
    if let Some(index) = crate::swift_bridge::history_menu_host().choose(items, false)
        && let Some((_, action)) = options.into_iter().nth(index as usize)
    {
        app.actions.push(action);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// How wide `count` items `edge` points wide are with `spacing` between them.
    fn row_width(count: usize, edge: f32, spacing: f32) -> f32 {
        if count == 0 {
            return 0.0;
        }
        count as f32 * edge + (count - 1) as f32 * spacing
    }

    /// Whether a title `width` points wide fits in `available` beside a row of
    /// buttons `buttons` points wide, with `spacing` between the two.
    fn title_fits(width: f32, available: f32, buttons: f32, spacing: f32) -> bool {
        width + spacing + buttons <= available
    }
    /// The list's title is asked for by itself, in the reader's language: a
    /// name chosen first and translated after is one the template never
    /// hears of, so no catalog can translate it.
    #[test]
    fn the_lists_title_is_translated() {
        let (_directory, mut app, _ids) = chat_list_app(1);
        app.locale = crate::i18n::Locale::Dutch;
        let calls = crate::i18n::gettext(app.locale, "Calls");
        assert_ne!(calls, "Calls", "the catalog translates the name");
        assert_eq!(tab_title(&app, &Page::Calls), calls);
    }

    /// A header title shows only when it fits before its buttons, whatever
    /// the language makes of it.
    #[test]
    fn header_titles_make_way_for_their_buttons() {
        let spacing = 8.0;
        // Two 30-point buttons take 30 + 8 + 30 = 68 points, and the title
        // keeps 8 from them.
        let two = row_width(2, 30.0, spacing);
        assert_eq!(two, 68.0);
        assert!(title_fits(100.0, 176.0, two, spacing));
        assert!(!title_fits(100.0, 175.0, two, spacing));
        // A third button, the Settings one off macOS, needs 38 more.
        let three = row_width(3, 30.0, spacing);
        assert!(!title_fits(100.0, 176.0, three, spacing));
        assert!(title_fits(100.0, 214.0, three, spacing));
        assert_eq!(row_width(0, 30.0, spacing), 0.0);
    }

    /// A screen reader hears a chat's unread count in the reader's language
    /// and plural form, and a chat marked unread by hand hears no count.
    #[test]
    fn the_unread_state_is_announced_in_the_readers_language() {
        let locale = crate::i18n::Locale::Dutch;
        let mut chat = Chat::new("4917000000001@s.whatsapp.net".to_owned(), "Ada".to_owned());
        chat.unread = 3;
        let count = crate::i18n::ngettext(locale, "{} unread message", "{} unread messages", 3)
            .replace("{}", "3");
        assert_ne!(
            count, "3 unread messages",
            "the catalog translates the count"
        );
        assert_eq!(
            unread_announcement(locale, "Ada", &chat),
            format!("Ada, {count}")
        );
        chat.marked_unread = true;
        chat.unread = 0;
        let announced = unread_announcement(locale, "Ada", &chat);
        assert!(
            !announced.contains(['0', '1', '2', '3', '4', '5', '6', '7', '8', '9']),
            "no count is read for it: {announced}"
        );
    }

    /// The Calls tab's header carries New call, as WhatsApp's Calls pane
    /// does; the new-call list's header and the starred messages' have none.
    #[test]
    fn the_calls_tab_header_offers_a_new_call() {
        use HeaderButton::NewCall;
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        assert_eq!(list_header_buttons(&app), [HeaderButton::NewChat]);
        app.page = Page::Calls;
        assert_eq!(list_header_buttons(&app), [NewCall]);
        app.new_call = true;
        assert!(list_header_buttons(&app).is_empty());
        app.page = Page::Chats;
        app.show_starred = true;
        assert!(list_header_buttons(&app).is_empty());
    }

    use crate::paths::AppDirs;
    use crate::settings::Settings;

    fn click_clear_chat_in_the_list_menu(app: &mut App, chat: &Chat) {
        app.chats.push(chat.clone());
        let menu = chat_menu(app, chat);
        let title = crate::i18n::gettext(app.locale, "Clear chat");
        let index = menu
            .items
            .iter()
            .position(|item| item.title == title)
            .unwrap();
        assert_eq!(menu.items[index].enabled, app.is_connected());
        menu.apply(app, index);
    }

    #[test]
    fn clear_chat_in_the_list_menu_confirms_for_the_clicked_chat_when_connected() {
        for locale in [crate::i18n::Locale::English, crate::i18n::Locale::German] {
            let directory = tempfile::tempdir().unwrap();
            let (mut app, _) = App::headless(AppDirs::under(directory.path()), Settings::default());
            let clicked = Chat::new("clicked@g.us".into(), "Clicked group".into());
            let open = Chat::new("open@s.whatsapp.net".into(), "Open chat".into());
            app.open_chat = Some(open.id.clone());
            app.link = crate::backend::LinkStatus::Connected;
            app.locale = locale;

            click_clear_chat_in_the_list_menu(&mut app, &clicked);

            // Only request confirmation for the clicked row: no clearing or navigation.
            assert_eq!(
                app.actions,
                [Action::ShowDialog(Dialog::ConfirmClearChat(
                    clicked.id.clone()
                ))],
                "{locale:?}"
            );
            assert_eq!(app.open_chat.as_deref(), Some(open.id.as_str()));
        }
    }

    #[test]
    fn clear_chat_in_the_list_menu_is_disabled_while_disconnected() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(directory.path()), Settings::default());
        let clicked = Chat::new("clicked@g.us".into(), "Clicked group".into());
        let open = Chat::new("open@s.whatsapp.net".into(), "Open chat".into());
        app.open_chat = Some(open.id.clone());
        app.link = crate::backend::LinkStatus::Disconnected {
            reason: "fixture".into(),
        };
        click_clear_chat_in_the_list_menu(&mut app, &clicked);

        assert!(app.actions.is_empty(), "{:?}", app.actions);
        assert_eq!(app.open_chat.as_deref(), Some(open.id.as_str()));
    }

    #[test]
    fn swift_filter_clicks_select_toggle_and_reject_unknown_ids() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        for filter in ChatFilter::EVERY {
            app.chat_filter = ChatFilter::All;
            crate::swift_bridge::filter_row_select((filter as u8).to_string());
            labels::apply_native(&mut app);
            assert_eq!(app.actions.pop(), Some(Action::SetChatFilter(filter)));
            app.chat_filter = filter;
            crate::swift_bridge::filter_row_select((filter as u8).to_string());
            labels::apply_native(&mut app);
            assert_eq!(
                app.actions.pop(),
                Some(Action::SetChatFilter(ChatFilter::All))
            );
        }
        crate::swift_bridge::filter_row_select("999".into());
        labels::apply_native(&mut app);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn the_native_row_carries_badges_and_accessibility() {
        use crate::macos::chat_list::flag;
        let (_directory, mut app, ids) = chat_list_app(3);
        let now = crate::util::now();
        app.chats[0].unread = 120;
        app.chats[0].unread_mention = Some("m1".into());
        app.chats[0].pinned = true;
        app.chats[1].marked_unread = true;
        app.chats[1].muted_until = Some(0);
        let palette = app.palette;
        let rgba = |color: Color32| color.to_srgba_unmultiplied();

        let chat = app.chats[0].clone();
        let row = native_row(&mut app, &chat, now);
        assert_eq!(row.id, ids[0]);
        assert_eq!(row.title, app.chat_title(&chat));
        assert_eq!(
            row.access,
            unread_announcement(app.locale, &row.title, &chat)
        );
        assert_eq!((row.badge, row.badge_text.as_str()), (1, "99+"));
        assert_ne!(row.flags & crate::macos::chat_list::flag::MENTION, 0);
        assert_ne!(row.flags & flag::PINNED, 0);
        assert_ne!(row.flags & flag::NAME_BOLD, 0);
        assert_eq!(row.flags & flag::MUTED, 0);
        assert_eq!(row.stamp_rgba, rgba(palette.accent));
        assert_eq!(row.initials, "C0");

        // Marked unread by hand: an empty dot, and a muted chat's dim ink.
        let chat = app.chats[1].clone();
        let row = native_row(&mut app, &chat, now);
        assert_eq!(row.badge, 2);
        assert!(row.badge_text.is_empty());
        assert_ne!(row.flags & flag::MUTED, 0);
        assert_ne!(row.flags & flag::BADGE_MUTED, 0);
        assert_eq!(row.stamp_rgba, rgba(palette.dim));

        // Nothing to say: no badge, regular name, no preview.
        let chat = app.chats[2].clone();
        let row = native_row(&mut app, &chat, now);
        assert_eq!((row.badge, row.flags), (0, 0));
        assert!(row.runs.is_empty() && row.tooltip.is_empty());
    }

    /// The preview line keeps its parts in the chat row's order and weights:
    /// ticks for what we sent, the sender of a group's message, then the text
    /// with its lines run together.
    #[test]
    fn the_native_preview_keeps_drafts_and_receipts() {
        use crate::macos::chat_list::flag;
        let (_directory, mut app, _ids) = chat_list_app(2);
        let now = crate::util::now();
        let palette = app.palette;
        app.chats[0].last = Some(crate::model::LastMessage {
            from_me: true,
            sender: String::new(),
            sender_name: None,
            summary: "one".into(),
            full: "one\ntwo".into(),
            labelled: false,
            status: crate::model::Delivery::Read,
        });
        let chat = app.chats[0].clone();
        let row = native_row(&mut app, &chat, now);
        assert_ne!(row.flags & flag::TICK_SLOT, 0);
        assert_eq!(row.tick, 3);
        assert_eq!(row.tick_rgba, palette.read.to_srgba_unmultiplied());
        assert_eq!(row.runs.len(), 1);
        assert_eq!(row.runs[0].text, "one two");
        assert_eq!(row.runs[0].weight, 0);
        // The whole message is offered because the row ran its lines together.
        assert_eq!(row.tooltip.trim_end(), "one\ntwo");

        // A draft waits in the accent, as in the ordinary row.
        let drafted = app.chats[1].id.clone();
        app.drafts.insert(drafted, "hola".into());
        let chat = app.chats[1].clone();
        let row = native_row(&mut app, &chat, now);
        let weights: Vec<_> = row.runs.iter().map(|run| run.weight).collect();
        assert_eq!(weights, [1, 0]);
        assert_eq!(row.runs[0].rgba, palette.accent.to_srgba_unmultiplied());
        assert_eq!(row.runs[1].text, "hola");
    }

    fn chat_list_app(count: usize) -> (tempfile::TempDir, App, Vec<String>) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        let mut ids = Vec::new();
        for index in 0..count {
            let id = format!("49170000{index:04}@s.whatsapp.net");
            let mut chat = Chat::new(id.clone(), format!("Chat {index:03}"));
            chat.last_activity = 10_000 - index as i64;
            app.chats.push(chat);
            ids.push(id);
        }

        (directory, app, ids)
    }

    #[test]
    fn editing_the_sidebar_survives_the_first_result_frame_only_in_its_account() {
        let (_directory, mut app, _) = chat_list_app(1);
        let _ = receive(&mut app, CHATS);
        STATE.with_borrow_mut(|state| state.events.push((3, "Ch".into())));
        app.search = "C".into();
        let _ = receive(&mut app, SEARCH);
        assert_eq!(app.actions.pop(), Some(Action::Search("Ch".into())));
        STATE.with_borrow_mut(|state| {
            state
                .events
                .extend([(3, "Chat".into()), (2, String::new())])
        });
        app.core.id = crate::model::AccountId("2".into());
        let _ = receive(&mut app, SEARCH);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn returning_from_archived_chats_uses_the_same_action_as_escape() {
        let (_directory, mut app, _) = chat_list_app(1);
        app.show_archived = true;
        let _ = receive(&mut app, ARCHIVE);
        STATE.with_borrow_mut(|state| state.events.push((1, String::new())));
        let _ = receive(&mut app, ARCHIVE);
        assert_eq!(app.actions.pop(), Some(Action::ShowArchived(false)));
    }

    #[test]
    fn scroll_reveal_keeps_the_nearest_visible_edge() {
        assert_eq!(row_scroll_offset(12., 140., 0, 68., 0.), 0.);
        assert_eq!(row_scroll_offset(12., 140., 1, 68., 0.), 12.);
        assert_eq!(row_scroll_offset(12., 140., 3, 68., 0.), 132.);
    }
}
#[cfg(test)]
mod chip_tests {
    use super::*;
    use crate::{model::Label, paths::AppDirs, settings::Settings};
    #[test]
    fn native_call_filters_only_target_call_history() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.page = Page::Calls;
        apply_native_filter(&mut app, "calls:missed");
        assert_eq!(
            app.actions.pop(),
            Some(Action::SetCallFilter(CallFilter::Missed))
        );
        app.call_filter = CallFilter::Missed;
        apply_native_filter(&mut app, "calls:missed");
        assert_eq!(
            app.actions.pop(),
            Some(Action::SetCallFilter(CallFilter::All))
        );
        app.page = Page::Chats;
        apply_native_filter(&mut app, "calls:missed");
        assert!(app.actions.is_empty());
    }

    fn label(id: &str, name: &str) -> Label {
        Label {
            id: id.to_owned(),
            name: name.to_owned(),
            color_hex: "#22c55e".to_owned(),
            created_at: 1,
        }
    }

    #[test]
    fn a_label_chip_picks_its_label_and_a_second_click_shows_all() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = vec![label("label-1", "Work")];
        for expected in [Some("label-1".to_string()), None] {
            native::push_click(native::Click::Chip("label-1".into()));
            labels::apply_native(&mut app);
            assert_eq!(app.actions.pop(), Some(Action::SelectLabel(expected)));
            app.label_filter = Some("label-1".into());
        }
    }
}
#[cfg(test)]
mod call_table_tests {
    use super::super::calls::{
        self,
        tests::{ADA, GRACE, call, group_entry},
    };
    use super::*;
    use crate::model::{CallStatus, Content};
    fn calls_app() -> (tempfile::TempDir, App) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.page = Page::Calls;
        app.call_log = vec![
            call(ADA, "1", false, 60, CallStatus::Missed),
            call(GRACE, "2", true, 30, CallStatus::Answered),
        ];
        app.call_log_loaded = true;
        (directory, app)
    }
    fn click(app: &mut App, chat: &str, button: fn(String) -> ListEvent) {
        let page = calls::list(app).ok().unwrap();
        let row = page
            .rows
            .iter()
            .find(|r| calls::split_native_id(&r.id).is_some_and(|(c, _)| c == chat))
            .unwrap();
        calls::activate(&page, button(row.id.clone()), &mut app.actions);
    }
    #[test]
    fn a_history_row_opens_its_chat_and_its_button_calls_back() {
        let (_dir, mut app) = calls_app();
        click(&mut app, ADA, ListEvent::Open);
        assert!(
            matches!(app.actions.pop(),Some(Action::PickCall{chat,message}) if chat==ADA && message=="1")
        );
        click(&mut app, ADA, ListEvent::Button);
        assert_eq!(app.actions.pop(), Some(Action::StartCall(ADA.into())));
    }
    #[test]
    fn a_group_call_only_calls_back_when_supported() {
        for enabled in [false, true] {
            let _setting = crate::calls::override_group_calls(enabled);
            let (_dir, mut app) = calls_app();
            let group_id = "120363000000000009@g.us";
            let mut entry = call(group_id, "8", true, 60, CallStatus::Answered);
            if let Content::Call { group, .. } = &mut entry.content {
                *group = true;
            }
            app.call_log.insert(0, entry);
            click(&mut app, group_id, ListEvent::Button);
            assert_eq!(
                app.actions.pop(),
                enabled.then(|| Action::StartCall(group_id.into()))
            );
        }
    }
    #[test]
    fn a_call_link_row_only_records_the_call() {
        let (_dir, mut app) = calls_app();
        let link = crate::model::CALL_LINK_CHAT;
        app.call_log
            .insert(0, call(link, "9", true, 90, CallStatus::Answered));
        app.calls_search = "call link".to_owned();
        click(&mut app, link, ListEvent::Open);
        click(&mut app, link, ListEvent::Button);
        assert!(app.actions.is_empty());
    }
    #[test]
    fn a_call_from_the_new_call_list_closes_it() {
        let (_dir, mut app) = calls_app();
        app.new_call = true;
        app.chats.push(Chat::new(GRACE.into(), "Grace".into()));
        click(&mut app, GRACE, ListEvent::Voice);
        assert_eq!(
            app.actions,
            [Action::StartCall(GRACE.into()), Action::ShowNewCall(false)]
        );
    }
    #[test]
    fn a_groups_history_row_keeps_the_whole_duration_and_count() {
        let (_dir, mut app) = calls_app();
        app.call_log
            .insert(0, group_entry("120363000000000009@g.us", "g", Some(4)));
        let page = calls::list(&mut app).ok().unwrap();
        let counted = page
            .rows
            .iter()
            .filter(|row| row.tail.contains("participant"))
            .collect::<Vec<_>>();
        assert_eq!(counted.len(), 1);
        assert_eq!(counted[0].tail.trim(), "· 12 min 34 s · 4 participants");
        assert!(
            page.rows
                .iter()
                .flat_map(|r| &r.runs)
                .any(|r| r.text == "Missed voice call")
        );
    }
}
