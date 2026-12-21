//! The left panel: the chat list.

use egui::{Align, Frame, Key, Layout, Margin, Rect, Sense, Vec2, pos2, vec2};

use crate::app::App;
use crate::macos::labels as native;
use crate::model::CallFilter;
use crate::model::{Action, Chat, ChatActivity, ChatFilter, Contact, Dialog, Message, Page};
use crate::theme::{self, Icon, Palette};

mod menu;
pub(crate) use menu::{ChatMenu, chat_menu};

use super::conversation;
use super::focus::{Stop, TabStop};
use super::labels;
use super::widgets;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    search_keyboard(app, ui);
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, app.palette.sidebar());
    // With no search under it, the Updates header meets its rows.
    if app.page == Page::Updates {
        ui.spacing_mut().item_spacing.y = 0.0;
    }
    header(app, ui);
    body(app, ui);
    widgets::paint_edge_beside(ui, &app.palette, rect);
}

/// What the list pane holds under its header: the chats, or on the Calls
/// tab the call history or the new-call list.
fn body(app: &mut App, ui: &mut egui::Ui) {
    if app.page == Page::Calls {
        call_list(app, ui);
    } else if app.page == Page::Updates {
        match super::updates::list(app) {
            Ok(mut page) => present_page(app, ui, &mut page, super::updates::activate),
            Err(empty) => page_empty(app, ui, empty),
        }
    } else if app.page == Page::Communities {
        match super::communities::list(app) {
            Ok((mut page, actions)) => present_page(app, ui, &mut page, |page, event, out| {
                if let crate::macos::chat_list::ListEvent::Open(id) = event
                    && let Some(index) = page.rows.iter().position(|r| r.id == id)
                    && let Some(action) = actions[index].clone()
                {
                    out.push(action);
                }
            }),
            Err(empty) => page_empty(app, ui, empty),
        }
    } else {
        list(app, ui);
    }
}

/// Paints a chat row's community badge: a small pill of `color` with the
/// community's name (or Announcements), at most `max_width` wide, ending at
/// `right` and centred on `center_y`. Returns its width, or 0 when there is
/// no room for it.
fn paint_card_badge(
    ui: &egui::Ui,
    palette: &Palette,
    name: &str,
    color: egui::Color32,
    max_width: f32,
    right: f32,
    center_y: f32,
) -> f32 {
    const PILL_HEIGHT: f32 = 18.0;
    const PAD: f32 = 7.0;
    let max_text_width = max_width - 2.0 * PAD;
    if name.is_empty() || max_text_width < 24.0 {
        return 0.0;
    }
    let text = widgets::line(
        ui,
        name,
        theme::medium(10.5),
        palette.text,
        max_text_width,
        1,
    );
    let width = text.size().x + 2.0 * PAD;
    let pill = Rect::from_min_max(
        pos2(right - width, center_y - PILL_HEIGHT / 2.0),
        pos2(right, center_y + PILL_HEIGHT / 2.0),
    );
    let painter = ui.painter();
    painter.rect_filled(pill, PILL_HEIGHT / 2.0, color.gamma_multiply(0.16));
    painter.rect_stroke(
        pill,
        PILL_HEIGHT / 2.0,
        egui::Stroke::new(1.0, color.gamma_multiply(0.38)),
        egui::StrokeKind::Inside,
    );
    text.paint(
        ui,
        pos2(pill.left() + PAD, pill.center().y - text.size().y / 2.0),
        palette.text,
    );
    width
}

pub(crate) fn call_row_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::unique(("call-row", chat, message))
}

fn call_list(app: &mut App, ui: &mut egui::Ui) {
    match super::calls::list(app) {
        Ok(mut page) => {
            present_page(app, ui, &mut page, super::calls::activate);
        }
        Err(empty) => page_empty(app, ui, empty),
    }
}

fn page_empty(app: &App, ui: &mut egui::Ui, empty: super::calls::Empty) {
    Frame::new()
        .inner_margin(Margin::symmetric(24, 0))
        .show(ui, |ui| {
            widgets::empty_state(ui, &app.palette, empty.icon, &empty.title, &empty.body);
        });
}

/// The host alone owns layout and keyboard focus. Both native and fixture
/// clicks resolve against the same current rows before any action is queued.
pub(super) fn present_page(
    app: &mut App,
    ui: &mut egui::Ui,
    page: &mut super::native_pages::Page,
    mut activate: impl FnMut(
        &super::native_pages::Page,
        crate::macos::chat_list::ListEvent,
        &mut Vec<Action>,
    ),
) {
    use crate::macos::chat_list::{self as table, ListEvent};
    let rect = ui.available_rect_before_wrap();
    let id = super::table_focus_id();
    if app.window_attached
        && ui.is_enabled()
        && rect.width() > 1.0
        && rect.height() > 1.0
        && ui.clip_rect().contains_rect(rect)
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.app_lock.is_locked()
        && !egui::Popup::is_any_open(ui.ctx())
    {
        for event in table::take_events() {
            match event {
                ListEvent::Focus(true) => ui.memory_mut(|m| m.request_focus(id)),
                ListEvent::Focus(false) => ui.memory_mut(|m| {
                    if m.has_focus(id) {
                        m.surrender_focus(id);
                    }
                }),
                other => activate(page, other, &mut app.actions),
            }
        }
        if page.present(app, super::bounds(rect), ui.memory(|m| m.has_focus(id))) {
            ui.interact(rect, id, Sense::focusable_noninteractive())
                .tab_stop(Stop::ChatList);
            ui.advance_cursor_after_rect(rect);
            return;
        }
    }
    egui::ScrollArea::vertical()
        .id_salt(("page", page.kind))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut index = 0u16;
            for row in &page.rows {
                let stop = (page.kind == super::native_pages::COMMUNITIES
                    && row.kind != table::kind::DIVIDER)
                    .then(|| {
                        let stop = Stop::CommunityList(index);
                        index = index.saturating_add(1);
                        stop
                    });
                if let Some(event) = page_row(ui, &app.palette, row, row.id == page.selected, stop)
                {
                    activate(page, event, &mut app.actions);
                }
            }
        });
}

/// A single fallback for a covered table or a headless fixture. No secondary
/// contact search, grouping, call eligibility or action logic here.
pub(super) fn page_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    row: &crate::macos::chat_list::Row,
    selected: bool,
    stop: Option<Stop>,
) -> Option<crate::macos::chat_list::ListEvent> {
    use super::native_pages::icon;
    use crate::macos::chat_list::{ListEvent, extra, flag, kind};
    let ink = |[r, g, b, a]: [u8; 4]| egui::Color32::from_rgba_unmultiplied(r, g, b, a);
    if row.kind == kind::DIVIDER {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.), Sense::hover());
        ui.painter().hline(
            (rect.left() + row_layout::TEXT_LEFT)..=rect.right(),
            rect.center().y,
            egui::Stroke::new(1., palette.outline),
        );
        return None;
    }
    let heading = row.kind == kind::HEADING;
    let link = row.kind == kind::LINK;
    let contact = row.kind == kind::CONTACT;
    let (rect, _) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if heading || link {
                36.0
            } else {
                theme::ROW_HEIGHT
            },
        ),
        Sense::hover(),
    );
    if heading {
        ui.painter().text(
            rect.left_center() + vec2(16.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &row.title,
            theme::medium(13.0),
            ink(row.name_rgba),
        );
        return None;
    }
    let (chat, id) = if let Some(community) = row.id.strip_prefix("c:") {
        (community, egui::Id::unique(("community-row", community)))
    } else if stop.is_some() {
        (
            row.id.rsplit(':').next().unwrap_or_default(),
            ui.scope_id().with(&row.id),
        )
    } else {
        match super::calls::split_native_id(&row.id) {
            Some((chat, message)) => (chat, call_row_id(chat, message)),
            None => (
                row.id.as_str(),
                egui::Id::unique(("status-row", row.id.as_str())),
            ),
        }
    };
    let response = ui.interact(
        rect,
        id,
        if contact {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let response = if let Some(stop) = stop {
        response.tab_stop(stop)
    } else {
        response
    };
    let response = if contact {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    theme::reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            row.access.as_str(),
        )
    });
    let mut action = response.clicked().then(|| ListEvent::Open(row.id.clone()));
    let mut button = |inset: f32, icon, tip: &str| {
        let button_rect =
            Rect::from_center_size(rect.right_center() - vec2(inset, 0.), Vec2::splat(34.));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(button_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        theme::icon_button(&mut child, icon, 18., palette.secondary, palette.text, tip).clicked()
    };
    if contact && button(64., Icon::Phone, &row.voice_tip) {
        action = Some(ListEvent::Voice(row.id.clone()));
    }
    if (contact || row.button != 0)
        && button(
            30.,
            if contact || row.button == icon::VIDEO + 1 {
                Icon::Video
            } else {
                Icon::Phone
            },
            &row.button_tip,
        )
    {
        action = Some(ListEvent::Button(row.id.clone()));
    }
    if !ui.is_rect_visible(rect) {
        return action;
    }
    if selected || response.hovered() {
        widgets::row_highlight(
            ui,
            palette,
            rect,
            if selected {
                palette.surface_active
            } else {
                palette.surface_hover
            },
        );
    }
    if link {
        let text = widgets::line(
            ui,
            &row.title,
            theme::medium(13.),
            palette.accent,
            (rect.width() - 90.).max(0.),
            1,
        );
        text.paint(
            ui,
            rect.left_center() + vec2(76., -text.size().y / 2.),
            palette.accent,
        );
        return action;
    }
    let avatar = Rect::from_center_size(rect.left_center() + vec2(38., 0.), Vec2::splat(48.));
    if row.placeholder == 3 {
        ui.painter()
            .circle_filled(avatar.center(), 24., ink(row.avatar_fill));
        Icon::Bell.image(ink(row.ring), 22.).paint_at(
            ui,
            Rect::from_center_size(avatar.center(), Vec2::splat(22.)),
        );
    } else if row.placeholder == 4 {
        super::call::paint_link_avatar(ui, palette, avatar);
    } else {
        widgets::paint_avatar(
            ui,
            palette,
            avatar,
            &row.title,
            chat,
            (!row.picture.is_empty()).then(|| std::path::Path::new(&row.picture)),
        );
    }
    if row.extra & extra::RING != 0 {
        ui.painter()
            .circle_stroke(avatar.center(), 27., (2., ink(row.ring)));
    }
    let left = rect.left() + 76.;
    let right = rect.right()
        - if contact {
            92.
        } else if row.button != 0 {
            53.
        } else {
            14.
        };
    let stamp =
        ui.painter()
            .layout_no_wrap(row.stamp.clone(), theme::regular(11.5), ink(row.stamp_rgba));
    let width = (right - stamp.size().x - 8. - left).max(0.);
    ui.painter().galley(
        pos2(right - stamp.size().x, rect.top() + 15.),
        stamp,
        ink(row.stamp_rgba),
    );
    let font = if row.flags & flag::NAME_BOLD != 0 {
        theme::semibold(13.5)
    } else if row.extra & extra::NAME_LARGE != 0 {
        theme::medium(14.5)
    } else {
        theme::medium(13.5)
    };
    widgets::line(ui, &row.title, font, ink(row.name_rgba), width, 1).paint(
        ui,
        pos2(left, rect.top() + 14.),
        ink(row.name_rgba),
    );
    if let Some(run) = row.runs.first() {
        let mut at = pos2(left, rect.top() + 38.);
        if row.glyph != 0 {
            let glyph = match row.glyph - 1 {
                icon::PHONE_MISSED => Icon::PhoneMissed,
                icon::PHONE_INCOMING => Icon::PhoneIncoming,
                _ => Icon::PhoneOutgoing,
            };
            theme::paint_icon(
                ui,
                glyph,
                Rect::from_min_size(at + vec2(0., 1.), Vec2::splat(15.)),
                15.,
                ink(row.glyph_rgba),
            );
            at.x += 21.;
        }
        let mut width = (right - at.x).max(0.);
        if row.badge != 0 {
            let count = if row.badge == 1 {
                row.badge_text.parse().unwrap_or(100)
            } else {
                0
            };
            width -= widgets::unread_indicator(
                ui,
                palette,
                pos2(right - 10., at.y + 8.),
                count,
                row.badge == 2,
                row.flags & flag::BADGE_MUTED != 0,
            ) + 6.;
        } else if row.extra & extra::CHEVRON != 0 {
            Icon::ChevronRight.image(palette.dim, 14.).paint_at(
                ui,
                Rect::from_center_size(pos2(right - 7., at.y + 8.), Vec2::splat(14.)),
            );
            width -= 20.;
        }
        let width = width.max(0.);
        if row.tail.is_empty() {
            widgets::line(ui, &run.text, theme::regular(13.), ink(run.rgba), width, 1).paint(
                ui,
                at,
                ink(run.rgba),
            );
        } else {
            paint_summary(
                ui,
                palette,
                at,
                width,
                &format!("{} {}", run.text, row.tail),
                &run.text,
                row.tail.strip_prefix("· "),
            );
        }
    }
    action
}

/// Draws a history row's summary at `at`, in `width`. A row too narrow for
/// the whole line cuts the kind of call short and keeps what follows it whole:
/// how long a call was is what its row is read for (#1162).
fn paint_summary(
    ui: &egui::Ui,
    palette: &theme::Palette,
    at: egui::Pos2,
    width: f32,
    summary: &str,
    kind: &str,
    detail: Option<&str>,
) {
    let font = theme::regular(13.0);
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), palette.secondary)
            .size()
            .x
    };
    let line =
        |text: &str, width: f32| widgets::line(ui, text, font.clone(), palette.secondary, width, 1);
    // Right-to-left text stays one line, laid out in its own order, and so
    // does a row with no room for the kind but its ellipsis.
    let split = detail.filter(|detail| {
        !summary.chars().any(crate::bidi::is_strong_rtl)
            && measure(summary) > width
            && measure(&format!("· {detail}")) + measure(" ") + measure("…") <= width
    });
    let Some(detail) = split else {
        line(summary, width).paint(ui, at, palette.secondary);
        return;
    };
    let detail = line(&format!("· {detail}"), width);
    let space = measure(" ");
    let room = width - detail.galley.size().x - space;
    let kind = line(kind, room);
    kind.paint(ui, at, palette.secondary);
    detail.paint(
        ui,
        pos2(at.x + kind.galley.size().x + space, at.y),
        palette.secondary,
    );
}

/// Walks matching chats while the global search field keeps keyboard focus.
/// Enter leaves search and opens the reached chat ready for typing. A
/// disabled list leaves the keys to the view in front.
fn search_keyboard(app: &mut App, ui: &egui::Ui) {
    let field = egui::Id::unique("chat-search");
    if !ui.is_enabled()
        || app.search.trim().is_empty()
        || app.locked_folder_open()
        || app.secret_code_matched()
        || !ui.memory(|memory| memory.has_focus(field))
    {
        return;
    }
    let (down, up, enter) = ui.input_mut(|input| {
        (
            super::keys::take_plain(input, Key::ArrowDown),
            super::keys::take_plain(input, Key::ArrowUp),
            super::keys::take_plain(input, Key::Enter),
        )
    });
    if !down && !up && !enter {
        return;
    }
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
        ui.memory_mut(|memory| memory.surrender_focus(field));
        app.actions.push(Action::Search(String::new()));
        app.actions.push(Action::OpenChat(chat));
    }
}

/// The header's margin under its row, as the conversation header's.
const HEADER_BOTTOM: f32 = 8.0;

/// Whether the list column shows every account's unread chats.
fn every_accounts_unread(app: &App) -> bool {
    app.page != Page::Calls && app.show_all_unread
}

/// The header's title beside our avatar: the tab the list shows.
fn tab_title(app: &App, page: &Page) -> std::borrow::Cow<'static, str> {
    // Each name is asked for by itself: a name chosen first, then
    // translated, is one the template never hears of.
    match page {
        Page::Calls => crate::i18n::gettext(app.locale, "Calls"),
        Page::Updates => crate::i18n::gettext(app.locale, "Updates"),
        Page::Communities => crate::i18n::gettext(app.locale, "Communities"),
        _ => crate::i18n::gettext(app.locale, "Chats"),
    }
}

/// The new-call list's header, as WhatsApp's drawer has it: Back and "New
/// call" in place of the avatar and the tab's title.
fn new_call_header(app: &mut App, ui: &mut egui::Ui, title: f32, buttons: f32) {
    let palette = app.palette;
    if theme::icon_button(
        ui,
        Icon::ArrowLeft,
        18.0,
        palette.secondary,
        palette.text,
        crate::i18n::gettext(app.locale, "Back to the calls").as_ref(),
    )
    .tab_stop(Stop::Back)
    .clicked()
    {
        app.actions.push(Action::ShowNewCall(false));
    }
    header_title(
        ui,
        crate::i18n::gettext(app.locale, "New call").as_ref(),
        theme::bold(title),
        palette.text,
        buttons,
    );
}

/// The search field under the header's first row, and the filter chips
/// under it. The Calls tab searches its own list by name or number, and its
/// chips pick every call or the missed ones.
fn search_and_filters(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let width = ui.available_width();
    if app.page == Page::Communities {
        let mut text = app.communities_search.clone();
        let hint = crate::i18n::gettext(app.locale, "Search communities or groups");
        widgets::search_field(
            ui,
            app.locale,
            &palette,
            egui::Id::unique("communities-search"),
            &mut text,
            hint.as_ref(),
            width,
        )
        .tab_stop(Stop::Search);
        app.communities_search = text;
        return;
    }
    if app.page == Page::Calls {
        let hint = crate::i18n::gettext(app.locale, "Search name or number");
        let (id, mut text) = if app.new_call {
            ("new-call-search", app.new_call_search.clone())
        } else {
            ("calls-search", app.calls_search.clone())
        };
        let response = widgets::search_field(
            ui,
            app.locale,
            &palette,
            egui::Id::unique(id),
            &mut text,
            hint.as_ref(),
            width,
        )
        .tab_stop(Stop::Search);
        if app.new_call {
            // The list opens ready for a name, as New chat does.
            if ui.memory(|memory| memory.focused().is_none()) && ui.is_enabled() {
                response.request_focus();
            }
            app.new_call_search = text;
        } else {
            app.calls_search = text;
            chip_row(app, ui, Chips::Calls);
        }
        return;
    }
    let field = crate::macos::chat_search::Field::List;
    let mut text =
        crate::macos::chat_search::take_query(app, field).unwrap_or_else(|| app.search.clone());
    let response =
        widgets::chat_search_field(ui, app, field, &mut text, width).tab_stop(Stop::Search);
    if text != app.search {
        app.actions.push(Action::Search(text));
    }
    // A disabled field cannot take the keyboard; the request waits.
    if app.focus_search && ui.is_enabled() {
        app.focus_search = false;
        response.request_focus();
    }
    filter_chips(app, ui);
}

/// A button on the right of the chat list header's first row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderButton {
    NewChat,
    NewCall,
    NewStatus,
    RefreshCommunities,
}

/// The size of the header buttons' icons.
const HEADER_ICON: f32 = 18.0;

/// The buttons the list header draws for what it shows: none over the
/// new-call list or the starred messages, whose Back leads out of them.
fn list_header_buttons(app: &App) -> Vec<HeaderButton> {
    if app.page == Page::Communities {
        return vec![HeaderButton::RefreshCommunities];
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

/// AppKit owns pointer actions. Keep one stop in the list's keyboard order.
fn new_chat_button(app: &mut App, ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let palette = app.palette;
    app.new_chat_button = None;
    if !app.window_attached
        || app.new_chat_failed
        || !ui.is_enabled()
        || app.dialog.is_some()
        || app.call_screen_up()
        || app.media_overlay_up()
        || egui::Popup::is_any_open(ui.ctx())
    {
        return theme::icon_button(
            ui,
            Icon::SquarePen,
            HEADER_ICON,
            palette.secondary,
            palette.text,
            tooltip,
        );
    }
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(HEADER_ICON + theme::ICON_BUTTON_PAD),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, 6.0);
    #[cfg(any(test, feature = "demo"))]
    super::focus::name_button(ui.ctx(), tooltip, response.id);
    if ui.clip_rect().contains_rect(rect) {
        app.new_chat_button = Some(crate::macos::new_chat::Placement {
            rect: super::bounds(rect),
            size: HEADER_ICON,
            focused: ui.memory(|m| m.has_focus(response.id)),
            tooltip: tooltip.into(),
        });
    } else {
        theme::paint_icon(ui, Icon::SquarePen, rect, HEADER_ICON, palette.secondary);
    }
    response
}

/// Draws `buttons` in a right-to-left layout, with the macOS shortcuts in
/// their tooltips when `macos`.
fn header_button_row(app: &mut App, ui: &mut egui::Ui, buttons: &[HeaderButton], macos: bool) {
    let palette = app.palette;
    for button in buttons {
        match button {
            HeaderButton::NewChat => {
                // macOS names the key with the button, as its menu does. The
                // name is the translated "New chat" either way: no catalog
                // but Polish had the macOS label, so a Mac read it in English.
                let name = crate::i18n::gettext(app.locale, "New chat");
                let tooltip = if macos {
                    format!("{name} (⌘N)")
                } else {
                    name.into_owned()
                };
                if new_chat_button(app, ui, &tooltip)
                    .tab_stop(Stop::NewChat)
                    .clicked()
                {
                    app.actions.push(Action::ShowDialog(Dialog::NewChat));
                }
            }
            HeaderButton::NewCall => {
                if theme::icon_button(
                    ui,
                    Icon::PhonePlus,
                    HEADER_ICON,
                    palette.secondary,
                    palette.text,
                    crate::i18n::gettext(app.locale, "New call").as_ref(),
                )
                .tab_stop(Stop::NewChat)
                .clicked()
                {
                    app.actions.push(Action::ShowNewCall(true));
                }
            }
            HeaderButton::NewStatus => {
                if theme::icon_button(
                    ui,
                    Icon::SquarePen,
                    HEADER_ICON,
                    palette.secondary,
                    palette.text,
                    crate::i18n::gettext(app.locale, "New status").as_ref(),
                )
                .tab_stop(Stop::NewChat)
                .clicked()
                {
                    app.actions.push(Action::ComposeStatus);
                }
            }
            HeaderButton::RefreshCommunities => {
                if theme::icon_button(
                    ui,
                    Icon::Refresh,
                    HEADER_ICON,
                    palette.secondary,
                    palette.text,
                    crate::i18n::gettext(app.locale, "Refresh communities").as_ref(),
                )
                .tab_stop(Stop::NewChat)
                .clicked()
                {
                    app.actions.push(Action::RefreshCommunities);
                }
            }
        }
    }
}

/// How wide `buttons` are drawn, with the spacing between them.
fn header_buttons_width(ui: &egui::Ui, buttons: &[HeaderButton]) -> f32 {
    row_width(
        buttons.len(),
        HEADER_ICON + theme::ICON_BUTTON_PAD,
        ui.spacing().item_spacing.x,
    )
}

/// How wide `count` items `edge` points wide are with `spacing` between them.
fn row_width(count: usize, edge: f32, spacing: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    count as f32 * edge + (count - 1) as f32 * spacing
}

/// Draws the chat list header's title when it fits before the buttons that
/// follow it on the right, `buttons` points wide, and leaves it out
/// otherwise: in a narrow list it ran under them.
fn header_title(
    ui: &mut egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    buttons: f32,
) {
    let width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x;
    let spacing = ui.spacing().item_spacing.x;
    if title_fits(width, ui.available_width(), buttons, spacing) {
        theme::text(ui, text, font, color);
    }
}

/// Whether a title `width` points wide fits in `available` beside a row of
/// buttons `buttons` points wide, with `spacing` between the two.
fn title_fits(width: f32, available: f32, buttons: f32, spacing: f32) -> bool {
    width + spacing + buttons <= available
}

/// Where the chat list header's first row was laid out, for layout tests.
pub(crate) fn header_row_id() -> egui::Id {
    egui::Id::unique("chat-list-header-row")
}

fn header(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // The traffic lights sit over the rail and the start of this header.
    let mut drag = ui.max_rect();
    drag.max.y = drag.min.y + 60.0;
    super::titlebar_drag(ui, drag);
    Frame::new()
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            let row = ui.horizontal(|ui| {
                ui.set_min_height(super::conversation::HEADER_ROW);
                // The traffic lights reach past the rail over this header.
                ui.add_space(super::rail::lights_overhang(
                    crate::theme::traffic_light_inset(ui.ctx()),
                ));
                let buttons = list_header_buttons(app);
                if app.page == Page::Calls && app.new_call {
                    new_call_header(app, ui, 16.0, header_buttons_width(ui, &buttons));
                } else if app.page != Page::Calls && app.show_all_unread {
                    if theme::icon_button(
                        ui,
                        Icon::ArrowLeft,
                        18.0,
                        palette.secondary,
                        palette.text,
                        "Back to chats",
                    )
                    .tab_stop(Stop::Back)
                    .clicked()
                    {
                        app.actions.push(Action::ShowAllUnread(false));
                    }
                    header_title(
                        ui,
                        crate::i18n::gettext(app.locale, "All accounts").as_ref(),
                        theme::bold(16.0),
                        palette.text,
                        header_buttons_width(ui, &buttons),
                    );
                } else if app.page != Page::Calls && app.show_starred {
                    if theme::icon_button(
                        ui,
                        Icon::ArrowLeft,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &crate::i18n::gettext(app.locale, "Back to chats"),
                    )
                    .tab_stop(Stop::Back)
                    .clicked()
                    {
                        app.actions.push(Action::ToggleStarred);
                    }
                    header_title(
                        ui,
                        crate::i18n::gettext(app.locale, "Starred").as_ref(),
                        theme::bold(16.0),
                        palette.text,
                        header_buttons_width(ui, &buttons),
                    );
                } else if app.page == Page::Chats && (app.show_archived || app.locked_folder) {
                    if theme::icon_button(
                        ui,
                        Icon::ArrowLeft,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &crate::i18n::gettext(app.locale, "Back to chats"),
                    )
                    .tab_stop(Stop::Back)
                    .clicked()
                    {
                        app.show_archived = false;
                        if app.locked_folder {
                            app.actions.push(Action::CloseLockedFolder);
                        }
                    }
                    header_title(
                        ui,
                        &if app.locked_folder {
                            crate::i18n::gettext(app.locale, "Locked chats")
                        } else {
                            crate::i18n::gettext(app.locale, "Archived")
                        },
                        theme::bold(16.0),
                        palette.text,
                        header_buttons_width(ui, &buttons),
                    );
                } else {
                    // Our avatar and the account switcher are in the rail,
                    // under the traffic lights.
                    header_title(
                        ui,
                        &tab_title(app, &app.page),
                        theme::bold(20.0),
                        palette.text,
                        header_buttons_width(ui, &buttons),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    header_button_row(app, ui, &buttons, true);
                });
            });
            ui.ctx()
                .data_mut(|data| data.insert_temp(header_row_id(), row.response.rect));
            // Updates and every account's unread chats have no search or
            // chips: the header ends with its row, as tall as the chat
            // header beside it, and the rows start under it.
            if app.page != Page::Updates && !every_accounts_unread(app) {
                ui.add_space(6.0);
                search_and_filters(app, ui);
            }
        });
}

/// Stable main-list row id used by interaction tests.
pub fn chat_row_id(chat: &str) -> egui::Id {
    egui::Id::unique(("chat-row", chat))
}

/// Stable filter-chip id used by interaction tests.
pub fn filter_chip_id(filter: ChatFilter) -> egui::Id {
    egui::Id::unique(("chat-filter", filter as u8))
}

/// Width of the fade over the filter chips' right edge.
pub(super) const CHIP_FADE: f32 = 16.0;

/// Whether a filter's chip reads as chosen: the filters let go while a label,
/// the archive or the locked folder is open.
fn filter_selected(app: &App, filter: ChatFilter) -> bool {
    !app.locked_folder_open()
        && !app.show_archived
        && app.label_filter.is_none()
        && app.chat_filter == filter
}

/// A click AppKit's chips took, applied as the egui chip applies its own.
pub(super) fn apply_native_filter(app: &mut App, id: &str) {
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

/// Filter chips under the search field. Search lists every match, so the
/// chips hide there.
fn filter_chips(app: &mut App, ui: &mut egui::Ui) {
    if app.show_starred {
        // The starred panel replaces the chat list, so its filters go with it.
        return;
    }
    if !app.locked_folder_open() && !app.search.trim().is_empty() {
        return;
    }
    chip_row(app, ui, Chips::Chats);
    if !app.labels.is_empty() {
        chip_row(app, ui, Chips::Labels);
    }
}

fn label_ink(palette: &Palette, hex: &str) -> egui::Color32 {
    let [r, g, b, a] = labels::color_of(palette, hex);
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn call_filter_chip_id(filter: CallFilter) -> egui::Id {
    egui::Id::unique(("call-filter", filter as u8))
}

/// Stable label-chip id used by interaction tests.
pub fn chip_id(label: &str) -> egui::Id {
    egui::Id::unique(("label-chip", label))
}

/// Stable id for the label chip row, used by interaction tests.
pub fn chip_row_id() -> egui::Id {
    egui::Id::unique("label-chip-row")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chips {
    Chats,
    Calls,
    Labels,
}

#[derive(Clone, Copy)]
enum Chip<'a> {
    Chat(ChatFilter),
    Call(CallFilter),
    Label(u8, &'a str),
}

/// All three rows share one native layout, scroll window and keyboard order.
/// The Calls row uses the filters slot (the chat list isn't mounted there).
fn chip_row(app: &mut App, ui: &mut egui::Ui, kind: Chips) {
    let palette = app.palette;
    let locale = app.locale;
    let hosted = app.window_attached;
    let (row, salt, gap) = match kind {
        Chips::Chats => (native::Row::Filters, "chat-filters", 8.0),
        Chips::Calls => (native::Row::Filters, "call-filters", 8.0),
        Chips::Labels => (native::Row::Labels, "label-chips", 2.0),
    };
    let live = hosted
        && native::ready(row)
        && !egui::Popup::is_any_open(ui.ctx())
        && app.dialog.is_none()
        && !app.call_screen_up();
    let mut items = Vec::new();
    let mut picked = None;
    ui.add_space(gap);
    let output = widgets::chip_scroll_row(ui, salt, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
            let mut add = |ui: &mut egui::Ui,
                           choice: Chip<'_>,
                           name: &str,
                           count: usize,
                           selected: bool,
                           dot: Option<egui::Color32>| {
                let (id, tag, stop) = match choice {
                    Chip::Chat(filter) => (
                        (filter as u8).to_string(),
                        filter_chip_id(filter),
                        match filter {
                            ChatFilter::All => Stop::All,
                            ChatFilter::Unread => Stop::Unread,
                            ChatFilter::Private => Stop::Private,
                            ChatFilter::Favorites => Stop::Favorites,
                            ChatFilter::Groups => Stop::Groups,
                            ChatFilter::Channels => Stop::Channels,
                        },
                    ),
                    Chip::Label(index, id) => (id.to_owned(), chip_id(id), Stop::Label(index)),
                    Chip::Call(filter) => (
                        format!("calls:{}", filter.key().as_deref().unwrap_or("all")),
                        call_filter_chip_id(filter),
                        match filter {
                            CallFilter::All => Stop::All,
                            CallFilter::Missed => Stop::Missed,
                        },
                    ),
                };
                let chip = widgets::unread_chip_painting(
                    ui, locale, &palette, dot, name, count, selected, !live,
                )
                .tab_stop(stop);
                ui.ctx().data_mut(|data| data.insert_temp(tag, chip.rect));
                if chip.clicked() {
                    picked = Some(id.clone());
                }
                if hosted {
                    items.push(native::Item {
                        id,
                        manage: false,
                        selected,
                        focus: chip.has_focus(),
                        rect: crate::macos::pack(crate::ui::bounds(chip.rect)),
                        dot: dot.map(|c| c.to_srgba_unmultiplied()),
                        name: name.to_owned(),
                        count: if count > 0 {
                            count.to_string()
                        } else {
                            String::new()
                        },
                        tooltip: String::new(),
                        access: widgets::unread_chats_label(locale, name, count),
                        icon: &[],
                    });
                }
                chip
            };
            match kind {
                Chips::Chats => {
                    let counts = ChatFilter::unread_counts(&app.chats);
                    for filter in ChatFilter::EVERY {
                        let count = if filter == ChatFilter::All {
                            0
                        } else {
                            counts[filter as usize]
                        };
                        let chip = add(
                            ui,
                            Chip::Chat(filter),
                            filter.label(locale).as_ref(),
                            count,
                            filter_selected(app, filter),
                            None,
                        );
                        if filter == ChatFilter::Channels {
                            let now = crate::util::now();
                            let all_muted = app
                                .chats
                                .iter()
                                .filter(|chat| chat.is_channel())
                                .all(|chat| chat.muted(now));
                            fastframe_ui::Menu::new().show_context(&chip, |ui| {
                                let (icon, label) = if all_muted {
                                    (
                                        Icon::Bell,
                                        crate::i18n::gettext(locale, "Unmute all channels"),
                                    )
                                } else {
                                    (
                                        Icon::BellOff,
                                        crate::i18n::gettext(locale, "Mute all channels"),
                                    )
                                };
                                if super::menu::item(ui, Some(icon), &label) {
                                    app.actions.push(Action::MuteAllChannels(!all_muted));
                                    ui.close();
                                }
                            });
                        }
                    }
                }
                Chips::Calls => {
                    for filter in CallFilter::EVERY {
                        let _ = add(
                            ui,
                            Chip::Call(filter),
                            filter.label(locale).as_ref(),
                            0,
                            filter == app.call_filter,
                            None,
                        );
                    }
                }
                Chips::Labels => {
                    for (idx, label) in fs_whats_core::labels::unread_rows(&app.core)
                        .into_iter()
                        .enumerate()
                    {
                        let _ = add(
                            ui,
                            Chip::Label(u8::try_from(idx).unwrap_or(u8::MAX), label.id),
                            label.name,
                            label.chats,
                            labels::active_label(app) == Some(label.id),
                            Some(label_ink(&palette, label.color_hex)),
                        );
                    }
                    let locale = app.locale;
                    let manage = crate::i18n::gettext(locale, "Manage labels");
                    // AppKit draws the plus; egui keeps its room, focus and name.
                    let ink = |color: egui::Color32| {
                        if live {
                            egui::Color32::TRANSPARENT
                        } else {
                            color
                        }
                    };
                    let button = theme::icon_button(
                        ui,
                        Icon::Plus,
                        15.0,
                        ink(palette.secondary),
                        ink(palette.text),
                        &manage,
                    )
                    .tab_stop(Stop::ManageLabels);
                    if hosted {
                        items.push(native::Item {
                            id: String::new(),
                            manage: true,
                            selected: false,
                            focus: button.has_focus(),
                            rect: crate::macos::pack(crate::ui::bounds(button.rect)),
                            dot: None,
                            name: String::new(),
                            count: String::new(),
                            tooltip: manage.to_string(),
                            access: manage.to_string(),
                            icon: Icon::Plus.bytes(),
                        });
                    }
                    if button.clicked() {
                        app.actions.push(Action::ShowDialog(Dialog::Labels));
                    }
                }
            }
            ui.add_space(4.0);
        });
    });
    let hidden =
        output.content_size.x - output.state.clamped_offset().x - output.inner_rect.width();
    if hidden > 0.5 && !live && (!palette.vibrant() || kind == Chips::Labels) {
        widgets::fade_right(ui, output.inner_rect, CHIP_FADE, palette.panel);
    }
    if hosted {
        let mut view = output.inner_rect;
        view.max.y = view.max.y.min(view.min.y + labels::CHIP_ROW_HEIGHT);
        native::submit(native::Frame {
            row,
            rect: super::bounds(view),
            hidden: !live,
            fade: (hidden > 0.5).then_some(CHIP_FADE),
            fade_left: (output.state.clamped_offset().x > 0.5).then_some(CHIP_FADE),
            items,
            style: labels::native_style(&palette),
        });
    }
    if kind == Chips::Labels {
        ui.ctx()
            .data_mut(|data| data.insert_temp(chip_row_id(), output.inner_rect));
    }
    if let Some(id) = picked {
        if kind == Chips::Labels {
            labels::select(app, id);
        } else {
            apply_native_filter(app, &id);
        }
    }
}

/// Stable id for a starred row, so its menu can be addressed by the demo,
/// by tests, and by the row that keeps it open.
pub(crate) fn list_row_id(chat: &str, id: &str) -> egui::Id {
    egui::Id::unique(("list-row", chat, id))
}

/// The starred messages, in the place the chat list usually takes. Newest
/// star first, each row naming the chat, the moment, and the message.
fn starred_list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    if app.starred.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Star,
            crate::i18n::gettext(app.locale, "No starred messages").as_ref(),
            crate::i18n::gettext(
                app.locale,
                "Right-click a message and choose Star to keep it here.",
            )
            .as_ref(),
        );
        return;
    }
    // Rows read the list from the app while they hand their actions back, so
    // the actions are collected here and applied once the list is drawn.
    let mut actions = Vec::new();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for entry in &app.starred {
                if app
                    .chat(&entry.message.chat)
                    .is_some_and(|chat| chat.locked)
                {
                    continue;
                }
                starred_row(
                    app,
                    ui,
                    &palette,
                    &entry.message,
                    conversation::Marks { starred: true },
                    &mut actions,
                );
            }
        });
    app.actions.append(&mut actions);
}

/// Stable id of a row in every account's unread chats, for tests.
pub fn all_unread_row_id(account: &str, chat: &str) -> egui::Id {
    egui::Id::unique(("all-unread-row", account, chat))
}

/// The unread chats of every linked account, newest first. A row wears its
/// account's picture on its avatar, and a click opens the chat in that
/// account.
fn all_unread_list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // Written by the app before the views run; only read here.
    if app.all_unread.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Inbox,
            crate::i18n::gettext(app.locale, "No unread chats").as_ref(),
            crate::i18n::gettext(app.locale, "New messages from every account appear here.")
                .as_ref(),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    // The rows start where the header ends, as the conversation starts under
    // its header beside it: no search field or chips sit between.
    if let Some(row) = ui.ctx().data(|data| data.get_temp::<Rect>(header_row_id())) {
        let gap = row.bottom() + HEADER_BOTTOM - ui.cursor().top();
        if gap.abs() < 24.0 {
            ui.add_space(gap);
        }
    }
    let mut clicked = Vec::new();
    let view: &App = app;
    let rows = &view.all_unread;
    egui::ScrollArea::vertical()
        .id_salt("all-unread-list")
        .auto_shrink([false, false])
        .show_rows(ui, theme::ROW_HEIGHT, rows.len(), |ui, range| {
            for row in &rows[range] {
                let response = ui
                    .push_id(("all-unread", row.account.as_str(), &row.chat), |ui| {
                        all_unread_row(view, ui, row)
                    })
                    .inner;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        all_unread_row_id(row.account.as_str(), &row.chat),
                        response.rect,
                    )
                });
                if response.clicked() {
                    clicked.push(Action::OpenUnreadIn {
                        account: row.account.clone(),
                        chat: row.chat.clone(),
                    });
                }
            }
        });
    app.actions.extend(clicked);
}

/// One chat among every account's unread ones, laid out as a chat row is,
/// with its account's picture on the corner of its avatar.
fn all_unread_row(app: &App, ui: &mut egui::Ui, row: &crate::app::UnreadRow) -> egui::Response {
    let palette = app.palette;
    let locale = app.locale;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    let spoken = format!("{}, {}", row.title, row.account_name);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            row.open,
            spoken.as_str(),
        )
    });
    if ui.is_rect_visible(rect) {
        let RowLine {
            left,
            line_y,
            badge_right,
            preview_color,
        } = paint_row_head(
            ui,
            &palette,
            locale,
            rect,
            &RowHead {
                selected: row.open,
                hovered: response.hovered(),
                title: &row.title,
                id: &row.chat,
                picture: row.picture.as_deref(),
                disappearing: false,
                last_activity: row.last_activity,
                unread: row.unread > 0 || row.marked_unread,
                count: row.unread,
                marked_unread: row.marked_unread,
                mention: row.mention,
                community: None,
                muted: row.muted,
                pinned: false,
                dots: Vec::new(),
            },
        );
        // The account it came to, ringed in the row's own colour, where
        // the chat list puts the disappearing-messages badge.
        let avatar_rect = row_avatar(rect);
        let badge = Rect::from_center_size(
            pos2(avatar_rect.right() - 4.0, avatar_rect.bottom() - 4.0),
            Vec2::splat(ACCOUNT_BADGE),
        );
        let ring = if row.open {
            palette.surface_active
        } else if response.hovered() {
            palette.surface_hover
        } else {
            palette.panel
        };
        ui.painter()
            .circle_filled(badge.center(), ACCOUNT_BADGE / 2.0 + 2.0, ring);
        widgets::paint_avatar(
            ui,
            &palette,
            badge,
            &row.account_name,
            &row.account_me,
            row.account_picture.as_deref(),
        );
        // The account first, so it reads without the picture or a hover.
        // Only the name is cut short, never the dot after it.
        let account = widgets::line(
            ui,
            &row.account_name,
            theme::medium(13.0),
            palette.accent,
            ((badge_right - left) * 0.4).max(0.0),
            1,
        );
        account.paint(ui, pos2(left, line_y), palette.accent);
        let dot = widgets::line(ui, " · ", theme::regular(13.0), palette.dim, 40.0, 1);
        dot.paint(ui, pos2(left + account.size().x, line_y), palette.dim);
        let account_width = account.size().x + dot.size().x;
        let preview = widgets::line(
            ui,
            &row.preview,
            theme::regular(13.0),
            preview_color,
            (badge_right - left - account_width).max(0.0),
            1,
        );
        preview.paint(ui, pos2(left + account_width, line_y), preview_color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&row.account_name)
}

/// The account's picture on the corner of a row's avatar.
const ACCOUNT_BADGE: f32 = 20.0;

/// One starred message: where it is, when it was sent, and the message's own
/// words inside a bubble drawn from its side and fill. Clicking opens its chat
/// at the message; right-clicking the bubble opens the chat's own menu.
fn starred_row(
    app: &App,
    ui: &mut egui::Ui,
    palette: &Palette,
    message: &Message,
    marks: conversation::Marks,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width();
    let clock = widgets::line(
        ui,
        &crate::util::clock(message.timestamp),
        theme::regular(11.0),
        palette.secondary,
        80.0,
        1,
    );
    let body_width = (width - 32.0 - 24.0 - clock.size().x - 10.0).max(60.0);
    // The message's own words with WhatsApp's markup taken off and mentions
    // named, the way the chat list previews one. Color emoji and wrapping go
    // through the same line helper as chat text.
    let summary = message.content.full_summary_in(app.locale);
    let words = crate::markup::plain(&app.resolve_mention_tokens(&summary), &[]);
    let body = widgets::line(
        ui,
        &words,
        theme::regular(13.0),
        palette.text,
        body_width,
        12,
    );
    let bubble_height = body.size().y + 12.0;
    let row_id = list_row_id(&message.chat, &message.id);
    let (rect, _) =
        ui.allocate_exact_size(vec2(width, 26.0 + bubble_height + 10.0), Sense::hover());
    let response = ui.interact(rect, row_id, Sense::click());
    theme::reveal_focus(&response);
    // The chat's own title, as the chat list writes it: a group without a
    // subject is named after its members, never "Unknown".
    let name = app.chat_title_of(&message.chat);
    let label = format!("{name}, {words}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    if !ui.is_rect_visible(rect) {
        return;
    }
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, palette.surface_hover.gamma_multiply(0.5));
    }
    // The message's own date, as the phone shows it, not the star's (#882).
    let when = crate::util::moment_stamp(app.locale, message.timestamp);
    let name_line = widgets::line(
        ui,
        &name,
        theme::medium(14.0),
        palette.text,
        width - 140.0,
        1,
    );
    name_line.paint(
        ui,
        pos2(
            rect.left() + 16.0,
            rect.top() + 14.0 - name_line.size().y / 2.0,
        ),
        palette.text,
    );
    ui.painter().text(
        pos2(rect.right() - 16.0, rect.top() + 14.0),
        egui::Align2::RIGHT_CENTER,
        when,
        theme::regular(11.5),
        palette.secondary,
    );
    // The message itself, as the bubble the chat shows: same fill, same side,
    // with the time in its bottom corner.
    let bubble_width = (body.size().x + 20.0 + clock.size().x + 6.0).min(width - 32.0);
    let left = if message.from_me {
        rect.right() - 16.0 - bubble_width
    } else {
        rect.left() + 16.0
    };
    let bubble = Rect::from_min_size(
        pos2(left, rect.top() + 26.0),
        vec2(bubble_width, bubble_height),
    );
    ui.painter().rect_filled(
        bubble,
        10.0,
        if message.from_me {
            palette.bubble_out
        } else {
            palette.bubble_in
        },
    );
    body.paint(
        ui,
        pos2(bubble.left() + 10.0, bubble.top() + 6.0),
        palette.text,
    );
    clock.paint(
        ui,
        pos2(
            bubble.right() - 10.0 - clock.size().x,
            bubble.bottom() - 6.0 - clock.size().y,
        ),
        palette.secondary,
    );
    // The bubble's rect is what the menu is anchored to, and what a test reads
    // to click it.
    ui.ctx()
        .data_mut(|data| data.insert_temp(row_id.with("bubble"), bubble));
    // Right-click is read from the input because the row's own response cannot
    // tell the bubble from the name line above it. The menu opens only over the
    // bubble, and only when no floating layer covers the chat panel.
    let right_clicked = ui.input(|input| {
        input.pointer.secondary_clicked()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| bubble.contains(pos))
    }) && ui
        .input(|input| input.pointer.interact_pos())
        .is_some_and(|pos| {
            ui.ctx()
                .layer_id_at(pos)
                .is_none_or(|layer| layer == response.layer_id)
        });
    #[cfg(any(test, feature = "demo"))]
    let force_menu = app
        .open_list_menu
        .as_ref()
        .is_some_and(|(chat, id)| chat == &message.chat && id == &message.id);
    #[cfg(not(any(test, feature = "demo")))]
    let force_menu = false;
    let open = if right_clicked || force_menu {
        Some(egui::SetOpenCommand::Bool(true))
    } else if response.clicked() {
        Some(egui::SetOpenCommand::Bool(false))
    } else {
        None
    };
    let popup = egui::Popup::menu(&response)
        .open_memory(open)
        .width(conversation::menu_width(
            ui,
            app.locale,
            &app.settings.reaction_emoji,
            message,
        ))
        .frame(widgets::menu_frame(palette));
    let popup = if force_menu {
        popup.at_position(bubble.left_top() + vec2(12.0, 8.0))
    } else {
        popup.at_pointer_fixed()
    };
    popup.show(|ui| {
        let chat = app
            .chat(&message.chat)
            .cloned()
            .unwrap_or_else(|| Chat::new(message.chat.clone(), name.clone()));
        conversation::list_menu(app, ui, &chat, message, marks, actions);
    });
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        actions.push(Action::OpenMessage {
            chat: message.chat.clone(),
            message: message.id.clone(),
        });
    }
}

fn list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // Taken here so a send seen while the list is hidden cannot move it later.
    let to_top = std::mem::take(&mut app.scroll_chats_to_top);
    if app.show_all_unread {
        all_unread_list(app, ui);
        return;
    }
    if app.locked_folder_open() {
        locked_list(app, ui);
        return;
    }
    if app.secret_code_matched() {
        // Typing the secret code hides every other result: the folder entry
        // is all the search reveals until it is clicked.
        locked_entry(app, ui);
        return;
    }
    if app.show_starred {
        starred_list(app, ui);
        return;
    }
    if !app.search.trim().is_empty() {
        results(app, ui);
        return;
    }
    // Positions in the account's chats: only the rows on screen are copied,
    // since a row's drawing needs the app mutably.
    let order = app.visible_chat_indices();
    if order.is_empty() {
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
        widgets::empty_state(ui, &palette, Icon::MessageCircle, &title, &body);
        return;
    }
    if native_list(app, ui, &order, to_top) {
        return;
    }
    // Rows touch: one clickable surface from top to bottom, no gaps or rules.
    ui.spacing_mut().item_spacing.y = 0.0;
    let row_height = theme::ROW_HEIGHT;
    let total = order.len();
    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt("chat-list")
        .auto_shrink([false, false]);
    let list_id = ui.make_persistent_id(egui::IdSalt::new("chat-list"));
    // The rows start where AppKit's table was, after it drew them.
    if let Some(offset) = crate::macos::chat_list::offset_for_egui() {
        scroll_area = scroll_area.vertical_scroll_offset(offset);
    }
    if let Some(offset) = widgets::take_scroll_offset(ui.ctx(), list_id) {
        scroll_area = scroll_area.vertical_scroll_offset(offset.y);
    }
    if to_top && near_top(ui, "chat-list", row_height) {
        scroll_area = scroll_area.vertical_scroll_offset(0.0);
    }
    let target_row = app.scroll_chat_into_view.as_ref().and_then(|target| {
        order
            .iter()
            .position(|&index| app.chats[index].id == *target)
    });
    // A disabled list leaves the request and any carried scroll to the list
    // drawn for real.
    if let Some(target_row) = target_row.filter(|_| ui.is_enabled()) {
        let current = egui::scroll_area::State::load(ui.ctx(), list_id)
            .unwrap_or_default()
            .clamped_offset()
            .y;
        let offset = row_scroll_offset(
            current,
            ui.available_height(),
            target_row,
            row_height,
            ui.spacing().item_spacing.y,
        );
        scroll_area = scroll_area.vertical_scroll_offset(offset);
        app.scroll_chat_into_view = None;
    }
    // A scroll gesture that began over the list stays with it (#274).
    let carried = if ui.is_enabled() {
        app.scroll_route.take(crate::app::ScrollPane::Chats)
    } else {
        0.0
    };
    let output = scroll_area.show_rows(ui, row_height, total, |ui, range| {
        if carried != 0.0 {
            ui.scroll_with_delta_animation(
                vec2(0.0, carried),
                egui::style::ScrollAnimation::none(),
            );
        }
        for index in range {
            let chat = &app.chats[order[index]].clone();
            // Key by chat so an open menu survives list reordering.
            let response = ui
                .push_id(("chat", &chat.id), |ui| row(app, ui, chat))
                .inner;
            // Store the row rect for interaction tests.
            ui.ctx()
                .data_mut(|data| data.insert_temp(chat_row_id(&chat.id), response.rect));
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(chat_row_id(&chat.id).with("widget"), response.id);
            });
            if response.clicked() && !app.show_archived {
                app.actions.push(Action::KeepUnread(chat.id.clone()));
            }
        }
    });
    crate::macos::chat_list::remember_egui_offset(output.state.clamped_offset().y);
    app.scroll_route
        .place(crate::app::ScrollPane::Chats, output.inner_rect);
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(list_offset_id(), output.state.clamped_offset().y);
        data.insert_temp(list_offset_id().with("id"), output.id);
    });
}

/// The chat list drawn by AppKit's table, when this window can host it and
/// nothing needs to draw over it. Returns whether it took the list: otherwise
/// egui's rows draw it, from where the table was.
fn native_list(app: &mut App, ui: &mut egui::Ui, order: &[usize], to_top: bool) -> bool {
    use crate::macos::chat_list as native;
    let ctx = ui.ctx().clone();
    if !app.window_attached {
        return false;
    }
    let list_id = super::table_focus_id();
    // The arrows opened a chat: the list keeps the focus the chat asked for.
    if native::keeping_focus(app.focus_composer) {
        app.focus_composer = false;
        ctx.memory_mut(|memory| memory.request_focus(list_id));
    }
    let rect = ui.available_rect_before_wrap();
    let usable = ui.is_enabled()
        && rect.width() > 1.0
        && rect.height() > 1.0
        && ui.clip_rect().contains_rect(rect)
        && app.dialog.is_none()
        && !app.call_screen_up()
        && !app.app_lock.is_locked();
    if !usable {
        return false;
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
            ctx.zoom_factor(),
            chat_menu(app, row),
            [rect.left() + 12.0, rect.top() + 8.0],
        );
    }
    for event in native::take_events() {
        use native::ListEvent;
        match event {
            ListEvent::Open(chat) => {
                app.actions.push(Action::OpenChat(chat.clone()));
                if keeps_unread {
                    app.actions.push(Action::KeepUnread(chat));
                }
            }
            ListEvent::Menu(chat, at) => {
                if let Some(row) = app.chat(&chat)
                    && (!row.locked || app.locked_folder_open())
                {
                    native::present_menu(ctx.zoom_factor(), chat_menu(app, row), at);
                }
            }
            ListEvent::Enter => app.actions.push(Action::FocusComposer),
            ListEvent::Text(text) => {
                if app.open_chat.is_some() {
                    app.actions.push(Action::FocusComposer);
                    native::type_later(text);
                }
            }
            ListEvent::Focus(true) => ctx.memory_mut(|memory| memory.request_focus(list_id)),
            ListEvent::Focus(false) => ctx.memory_mut(|memory| {
                if memory.has_focus(list_id) {
                    memory.surrender_focus(list_id);
                }
            }),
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
    let popup = egui::Popup::is_any_open(&ctx);
    let live = native::ready() && !popup && !app.call_screen_up();
    if popup {
        return false;
    }
    let row_height = theme::ROW_HEIGHT;
    let (first, count) = native::visible();
    let count = if count == 0 {
        (rect.height() / row_height).ceil() as usize + 1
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
    let mut offset = native::take_egui_offset();
    if let Some(target) = target {
        offset = Some(row_scroll_offset(
            offset.unwrap_or_else(native::offset),
            rect.height(),
            target,
            row_height,
            0.0,
        ));
        app.scroll_chat_into_view = None;
    } else if to_top && native::offset() <= row_height {
        offset = Some(0.0);
    }
    let selected = app.open_chat.clone().unwrap_or_default();
    let focus = ctx.memory(|memory| memory.has_focus(list_id));
    native::submit(native::Frame {
        rect: super::bounds(rect),
        hidden: !live,
        focus,
        offset,
        rows,
        start: range.start,
        total,
        selected,
        style: native_style(&palette),
        icons: super::native_pages::icons(),
        label: crate::i18n::gettext(app.locale, "Chats").into_owned(),
        page: 0,
    });
    if !live {
        // The table is not up yet: egui draws this frame's rows.
        return false;
    }
    native::mark_native();
    let response = ui.interact(rect, list_id, Sense::focusable_noninteractive());
    ui.advance_cursor_after_rect(rect);
    response.tab_stop(Stop::ChatList);
    true
}

pub(super) fn native_style(palette: &Palette) -> crate::macos::chat_list::Style {
    let rgba = |color: egui::Color32| color.to_srgba_unmultiplied();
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
    let rgba = |color: egui::Color32| color.to_srgba_unmultiplied();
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
        .map(|(name, color)| crate::macos::chat_list::Dot {
            name,
            rgba: rgba(color),
        })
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
    let run = |text: String, weight: u8, color: egui::Color32| Run {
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
            use fastframe_ui::MessageStatus as Mark;
            row.tick = match widgets::tick_status(status) {
                None => 0,
                Some(Mark::Sending) => 1,
                Some(Mark::Sent) => 2,
                Some(Mark::Failed) => 4,
                Some(_) => 3,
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
pub(super) fn label_dots(app: &App, chat: &Chat) -> Vec<(String, egui::Color32)> {
    if chat.labels.is_empty() {
        return Vec::new();
    }
    app.labels
        .iter()
        .filter(|label| app.chat_wears(chat, &label.id))
        .map(|label| {
            (
                label.name.clone(),
                label_ink(&app.palette, &label.color_hex),
            )
        })
        .collect()
}

/// A preview line needs no more text than a row can show.
fn clip_preview(text: &str) -> String {
    text.chars().take(240).collect()
}

/// Whether the list scrolled by `salt` is near enough its top to follow a sent
/// message's chat there: at most one row down, so its first row still shows
/// at least in part. A reader further down is working through older chats, and
/// a send there keeps their place instead of throwing them back to the top.
fn near_top(ui: &egui::Ui, salt: &str, row_height: f32) -> bool {
    let id = ui.make_persistent_id(egui::IdSalt::new(salt));
    let offset = egui::scroll_area::State::load(ui.ctx(), id)
        .unwrap_or_default()
        .clamped_offset()
        .y;
    offset <= row_height
}

/// Where the chat list's scroll offset is kept for tests.
#[cfg(test)]
pub(crate) fn list_offset_id() -> egui::Id {
    egui::Id::unique("chat-list-offset")
}

/// The row the secret code reveals: the only thing the search then shows.
fn locked_entry(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let count = app.locked_count();
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            widgets::row_highlight(ui, &palette, rect, palette.surface_hover);
        }
        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 38.0, rect.center().y), Vec2::splat(22.0));
        Icon::LockOpen
            .image(palette.accent, 22.0)
            .paint_at(ui, icon_rect);
        ui.painter().text(
            pos2(rect.left() + 76.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            crate::i18n::gettext(app.locale, "Locked chats"),
            theme::medium(13.5),
            palette.text,
        );
        ui.painter().text(
            pos2(rect.right() - 16.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            theme::regular(12.5),
            palette.accent,
        );
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.actions.push(Action::OpenLockedFolder);
    }
}

/// The authenticated folder, including archived chats and local title search.
fn locked_list(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let chats = app.visible_chats();
    if chats.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::LockOpen,
            &crate::i18n::gettext(app.locale, "No locked chats"),
            &crate::i18n::gettext(
                app.locale,
                "Lock a chat from its context menu to hide it here.",
            ),
        );
        return;
    }
    let chats: Vec<Chat> = chats.into_iter().cloned().collect();
    // The folder's chats are the chat list's rows, in the same table.
    let order = app.visible_chat_indices();
    if native_list(app, ui, &order, false) {
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt("locked-chats")
        .auto_shrink([false, false]);
    let target_row = app
        .scroll_chat_into_view
        .as_ref()
        .and_then(|target| chats.iter().position(|chat| chat.id == *target));
    if let Some(target_row) = target_row {
        let id = ui.make_persistent_id(egui::IdSalt::new("locked-chats"));
        let current = egui::scroll_area::State::load(ui.ctx(), id)
            .unwrap_or_default()
            .clamped_offset()
            .y;
        let offset = row_scroll_offset(
            current,
            ui.available_height(),
            target_row,
            theme::ROW_HEIGHT,
            ui.spacing().item_spacing.y,
        );
        scroll_area = scroll_area.vertical_scroll_offset(offset);
        app.scroll_chat_into_view = None;
    }
    scroll_area.show_rows(ui, theme::ROW_HEIGHT, chats.len(), |ui, range| {
        for chat in &chats[range] {
            ui.push_id(("chat", &chat.id), |ui| row(app, ui, chat));
        }
    });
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

/// Search results grouped into chats, messages, and contacts.
fn results(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let chats: Vec<Chat> = app.visible_chats().into_iter().cloned().collect();
    let hits: Vec<Message> = app.search_hits.clone();
    let contacts: Vec<Contact> = app.matching_contacts().into_iter().cloned().collect();
    let needle = crate::util::search_key(app.search.trim());
    let offer_self = !needle.is_empty()
        && app.offers_self(&needle)
        && !chats
            .iter()
            .any(|chat| app.me.as_deref() == Some(chat.id.as_str()));
    if chats.is_empty() && hits.is_empty() && contacts.is_empty() && !offer_self {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Search,
            &crate::i18n::gettext(locale, "No results"),
            &crate::i18n::gettext(locale, "Try another name, number, or message text."),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("search-results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !chats.is_empty() {
                section(ui, &palette, &crate::i18n::gettext(locale, "Chats"));
                for chat in &chats {
                    let reveal = ui.is_enabled()
                        && app.scroll_chat_into_view.as_deref() == Some(chat.id.as_str());
                    // A letter matches most chats. Laying every one of them
                    // out makes the whole window slow while the search is
                    // open, so a row nothing would show keeps its height and
                    // nothing else. The row reached with the arrows is always
                    // laid out, so it can ask to be scrolled to.
                    if !reveal && offscreen(ui, theme::ROW_HEIGHT) {
                        // Out of the layout, like the virtualized chat list,
                        // but still announced: a screen reader keeps reading
                        // the results as it does everywhere else.
                        let title = app.chat_title(chat);
                        ui.push_id(("chat", &chat.id), |ui| {
                            let (_, placed) = ui.allocate_exact_size(
                                vec2(ui.available_width(), theme::ROW_HEIGHT),
                                Sense::click(),
                            );
                            placed.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    ui.is_enabled(),
                                    unread_announcement(locale, &title, chat),
                                )
                            });
                            // A screen reader can activate the node: open the
                            // chat as a click on a drawn row does.
                            if placed.clicked() {
                                app.actions.push(Action::OpenChat(chat.id.clone()));
                            }
                        });
                        continue;
                    }
                    let response = ui
                        .push_id(("chat", &chat.id), |ui| row(app, ui, chat))
                        .inner;
                    if reveal {
                        response.scroll_to_me(None);
                        app.scroll_chat_into_view = None;
                    }
                }
            }
            if !hits.is_empty() {
                section(ui, &palette, &crate::i18n::gettext(locale, "Messages"));
                for hit in &hits {
                    ui.push_id(("hit", &hit.chat, &hit.id), |ui| hit_row(app, ui, hit));
                }
            }
            if !contacts.is_empty() || offer_self {
                section(ui, &palette, &crate::i18n::gettext(locale, "Contacts"));
                if offer_self {
                    ui.push_id("self", |ui| self_row(app, ui));
                }
                for contact in &contacts {
                    ui.push_id(("contact", &contact.id), |ui| {
                        contact_row(app, ui, contact, false)
                    });
                }
            }
            ui.add_space(8.0);
        });
}

/// Whether a row of `height` about to be laid out at the cursor lies
/// entirely outside the viewport.
fn offscreen(ui: &egui::Ui, height: f32) -> bool {
    let clip = ui.clip_rect();
    let top = ui.cursor().min.y;
    top + height <= clip.top() || top >= clip.bottom()
}

fn section(ui: &mut egui::Ui, palette: &Palette, label: &str) {
    ui.add_space(10.0);
    Frame::new()
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 0,
            bottom: 10,
        })
        .show(ui, |ui| {
            theme::text(ui, label, theme::semibold(12.5), palette.accent);
        });
}

/// A message search result. Clicking it opens the chat at that message.
fn hit_row(app: &mut App, ui: &mut egui::Ui, hit: &Message) {
    let palette = app.palette;
    let title = match app.chat(&hit.chat) {
        Some(chat) => app.chat_title(&chat.clone()),
        None => app.display_name_or(&hit.chat, None),
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            widgets::row_highlight(ui, &palette, rect, palette.surface_hover);
        }
        let avatar_rect =
            Rect::from_center_size(pos2(rect.left() + 38.0, rect.center().y), Vec2::splat(48.0));
        let picture = app.avatar(&hit.chat);
        widgets::paint_avatar(
            ui,
            &palette,
            avatar_rect,
            &title,
            &hit.chat,
            picture.as_deref(),
        );
        let left = rect.left() + 76.0;
        let right = rect.right() - 14.0;
        let stamp_galley = ui.painter().layout_no_wrap(
            crate::util::chat_stamp(app.locale, hit.timestamp),
            theme::regular(11.5),
            palette.dim,
        );
        let name_top = rect.top() + 14.0;
        ui.painter().galley(
            pos2(right - stamp_galley.size().x, name_top + 1.0),
            stamp_galley.clone(),
            palette.dim,
        );
        let name_width = (right - stamp_galley.size().x - 8.0 - left).max(0.0);
        let name = widgets::line(ui, &title, theme::medium(13.5), palette.text, name_width, 1);
        name.paint(ui, pos2(left, name_top), palette.text);
        // Show the sender for group messages.
        let line_y = rect.top() + 38.0;
        let mut x = left;
        if hit.from_me {
            let who = widgets::line(
                ui,
                &format!("{}: ", crate::i18n::gettext(app.locale, "You")),
                theme::regular(13.0),
                palette.dim,
                (right - x) * 0.5,
                1,
            );
            who.paint(ui, pos2(x, line_y), palette.dim);
            x += who.size().x;
        } else if crate::model::ChatKind::from_id(&hit.chat) == crate::model::ChatKind::Group {
            let sender = app.display_name_or(&hit.sender, hit.sender_name.as_deref());
            let first = app.short_name(&hit.sender, &sender);
            let who = widgets::line(
                ui,
                &format!("{first}: "),
                theme::regular(13.0),
                palette.dim,
                (right - x) * 0.5,
                1,
            );
            who.paint(ui, pos2(x, line_y), palette.dim);
            x += who.size().x;
        }
        let words = widgets::line(
            ui,
            &app.preview_line(&hit.summary_in(app.locale), hit),
            theme::regular(13.0),
            palette.dim,
            (right - x).max(0.0),
            1,
        );
        words.paint(ui, pos2(x, line_y), palette.dim);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        app.actions.push(Action::OpenMessage {
            chat: hit.chat.clone(),
            message: hit.id.clone(),
        });
    }
}

/// A contact without a chat. Clicking starts one.
pub(super) fn contact_row(app: &mut App, ui: &mut egui::Ui, contact: &Contact, selected: bool) {
    let name = app.display_name(&contact.id);
    let detail = crate::model::phone_of(&contact.id).map(crate::util::phone);
    if person_row(app, ui, &contact.id, &name, detail.as_deref(), selected).clicked() {
        app.actions.push(Action::StartChat {
            id: contact.id.clone(),
            name,
            dismiss_dialog: true,
        });
    }
}

/// Offers the chat with ourselves, as "Name (You)" over "Message yourself".
pub(super) fn self_row(app: &mut App, ui: &mut egui::Ui) {
    let Some(me) = app.me.clone() else {
        return;
    };
    let name = app.self_title();
    let detail = crate::i18n::gettext(app.locale, "Message yourself");
    if person_row(app, ui, &me, &name, Some(detail.as_ref()), false).clicked() {
        app.actions.push(Action::MessageYourself);
    }
}

/// The contact whose row New chat last scrolled into view as its first match.
pub(super) fn revealed_row_id() -> egui::Id {
    egui::Id::unique("person-row-revealed")
}

/// A row that starts something, drawn like a person's: an icon on the
/// accent colour where the photo would be. New chat's New group and Add
/// contact.
#[cfg(any(test, feature = "demo"))]
pub(super) fn action_row(app: &App, ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let palette = app.palette;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.has_focus() {
            widgets::row_highlight(ui, &palette, rect, palette.surface_hover);
        }
        let circle =
            Rect::from_center_size(pos2(rect.left() + 38.0, rect.center().y), Vec2::splat(48.0));
        ui.painter()
            .circle_filled(circle.center(), circle.width() / 2.0, palette.accent);
        theme::paint_icon(ui, icon, circle, 22.0, palette.on_accent);
        let left = rect.left() + 76.0;
        let line = widgets::line(
            ui,
            label,
            theme::medium(13.5),
            palette.text,
            rect.right() - 14.0 - left,
            1,
        );
        line.paint(
            ui,
            pos2(left, rect.center().y - line.size().y / 2.0),
            palette.text,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn person_row(
    app: &mut App,
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    detail: Option<&str>,
    selected: bool,
) -> egui::Response {
    let palette = app.palette;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    // The highlighted row is scrolled into view once each time it changes, so
    // Enter never opens a chat the list has scrolled past. Scrolling again
    // every frame would fight the reader.
    let revealed = revealed_row_id();
    if selected {
        if ui
            .ctx()
            .data(|data| data.get_temp::<String>(revealed))
            .as_deref()
            != Some(id)
        {
            response.scroll_to_me(Some(egui::Align::Center));
            ui.ctx()
                .data_mut(|data| data.insert_temp(revealed, id.to_owned()));
        }
    } else if ui
        .ctx()
        .data(|data| data.get_temp::<String>(revealed))
        .as_deref()
        == Some(id)
    {
        ui.ctx().data_mut(|data| data.remove::<String>(revealed));
    }
    if ui.is_rect_visible(rect) {
        if selected {
            widgets::row_highlight(ui, &palette, rect, palette.surface_active);
        } else if response.hovered() {
            widgets::row_highlight(ui, &palette, rect, palette.surface_hover);
        }
        let avatar_rect =
            Rect::from_center_size(pos2(rect.left() + 38.0, rect.center().y), Vec2::splat(48.0));
        let picture = app.avatar(id);
        widgets::paint_avatar(ui, &palette, avatar_rect, name, id, picture.as_deref());
        let left = rect.left() + 76.0;
        let name_line = widgets::line(
            ui,
            name,
            theme::medium(13.5),
            palette.text,
            rect.right() - 14.0 - left,
            1,
        );
        name_line.paint(ui, pos2(left, rect.top() + 14.0), palette.text);
        if let Some(detail) = detail {
            let phone_line = widgets::line(
                ui,
                detail,
                theme::regular(13.0),
                palette.dim,
                rect.right() - 14.0 - left,
                1,
            );
            phone_line.paint(ui, pos2(left, rect.top() + 38.0), palette.dim);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn row(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> egui::Response {
    let palette = app.palette;
    let locale = app.locale;
    let title = app.chat_title(chat);
    // While searching, the result reached with the arrows is the selection;
    // before any arrow press it stays the open chat, as a click leaves it.
    let selected = app
        .search_selected
        .as_ref()
        .filter(|_| !app.search.trim().is_empty())
        .or(app.open_chat.as_ref())
        .is_some_and(|selected| *selected == chat.id);
    let now = crate::util::now();
    let muted = chat.muted(now);
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme::ROW_HEIGHT),
        Sense::click(),
    );
    theme::reveal_focus(&response);
    // The preview area and the whole last message, when the row cuts it short.
    let mut full_preview: Option<(Rect, String, String)> = None;
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            unread_announcement(locale, &title, chat),
        )
    });
    if ui.is_rect_visible(rect) {
        let picture = app.avatar(&chat.id);
        let community = super::communities::chat_badge(app, chat);
        let RowLine {
            left,
            line_y,
            badge_right,
            preview_color,
        } = paint_row_head(
            ui,
            &palette,
            locale,
            rect,
            &RowHead {
                selected,
                hovered: response.hovered(),
                title: &title,
                id: &chat.id,
                picture: picture.as_deref(),
                disappearing: chat.disappearing_timer().is_some(),
                last_activity: chat.last_activity,
                unread: chat.looks_unread(),
                count: chat.unread,
                marked_unread: chat.marked_unread,
                // A mention calls even in a muted chat, as on WhatsApp.
                mention: chat.unread > 0 && chat.unread_mention.is_some(),
                community: community.as_ref().map(|(name, [r, g, b, a])| {
                    (
                        name.as_str(),
                        egui::Color32::from_rgba_unmultiplied(*r, *g, *b, *a),
                    )
                }),
                muted,
                pinned: chat.pinned,
                dots: label_dots(app, chat)
                    .into_iter()
                    .map(|(_, color)| color)
                    .collect(),
            },
        );
        let mut x = left;
        let typing = app.typing_in(&chat.id);
        let preview = if !typing.is_empty() {
            let recording = typing[0].2 == ChatActivity::RecordingAudio;
            let who = if chat.is_group() && recording {
                crate::i18n::gettext(app.locale, "{name} is recording audio…")
                    .replace("{name}", typing[0].1.trim_start_matches('~'))
            } else if chat.is_group() {
                crate::i18n::gettext(app.locale, "{name} is typing…")
                    .replace("{name}", typing[0].1.trim_start_matches('~'))
            } else if recording {
                crate::i18n::gettext(app.locale, "recording audio…").into_owned()
            } else {
                crate::i18n::gettext(app.locale, "typing…").into_owned()
            };
            widgets::line(
                ui,
                &who,
                theme::medium(13.0),
                palette.accent,
                badge_right - x,
                1,
            )
        } else if let Some(draft) = app.draft_preview(&chat.id) {
            // Unsent text waits here as in WhatsApp, marked in the accent.
            let label = format!("{} ", crate::i18n::gettext(app.locale, "Draft:"));
            let label = widgets::line(
                ui,
                &label,
                theme::medium(13.0),
                palette.accent,
                (badge_right - x) * 0.5,
                1,
            );
            let width = label.size().x;
            label.paint(ui, pos2(x, line_y), palette.accent);
            x += width;
            widgets::line(
                ui,
                &draft,
                theme::regular(13.0),
                preview_color,
                (badge_right - x).max(0.0),
                1,
            )
        } else if let Some(last) = &chat.last {
            let mut prefix = String::new();
            if last.from_me {
                let tick_rect =
                    Rect::from_center_size(pos2(x + 8.0, line_y + 8.0), Vec2::splat(16.0));
                widgets::ticks(
                    ui,
                    &palette,
                    tick_rect,
                    super::conversation::display_delivery(
                        last.status,
                        last.from_me,
                        chat.kind,
                        app.account_receipts_off,
                    ),
                );
                x += 20.0;
            } else if chat.is_group() {
                let sender = app.display_name_or(&last.sender, last.sender_name.as_deref());
                let first = app.short_name(&last.sender, &sender);
                prefix = format!("{first}: ");
                let sender = widgets::line(
                    ui,
                    &prefix,
                    theme::regular(13.0),
                    preview_color,
                    (badge_right - x) * 0.5,
                    1,
                );
                let width = sender.size().x;
                sender.paint(ui, pos2(x, line_y), preview_color);
                x += width;
            }
            // The row runs the message's lines together, as WhatsApp and
            // Telegram do, so a short first line reads on to an ellipsis
            // instead of looking like the whole message.
            let text =
                crate::markup::plain(&app.resolve_mention_tokens(&last.full_in(app.locale)), &[]);
            let words = widgets::line(
                ui,
                &text.split_whitespace().collect::<Vec<_>>().join(" "),
                theme::regular(13.0),
                preview_color,
                (badge_right - x).max(0.0),
                1,
            );
            // Offer the whole message when the row cut it short or ran its
            // lines together.
            if words.galley.elided || last.full.trim_end() != last.summary {
                let area = Rect::from_min_max(
                    pos2(left, line_y - 4.0),
                    pos2(badge_right, line_y + words.size().y.max(16.0) + 4.0),
                );
                full_preview = Some((area, prefix, last.full_in(app.locale).into_owned()));
            }
            words
        } else {
            widgets::line(ui, "", theme::regular(13.0), preview_color, 1.0, 1)
        };
        preview.paint(ui, pos2(x, line_y), preview_color);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some((area, prefix, full)) = full_preview {
        full_preview_tooltip(app, ui, &chat.id, area, &prefix, &full);
    }
    if response.clicked() {
        app.actions.push(Action::OpenChat(chat.id.clone()));
    }
    // Search results and the first frame can still use a Rust row.
    if response.secondary_clicked() && app.window_attached {
        let at = response
            .interact_pointer_pos()
            .unwrap_or_else(|| response.rect.center());
        crate::macos::chat_list::present_menu(
            ui.ctx().zoom_factor(),
            chat_menu(app, chat),
            [at.x, at.y],
        );
    }
    response
}

/// What a chat row shows besides its preview line, shared by the chat list
/// and every account's unread chats so the two rows match.
struct RowHead<'a> {
    selected: bool,
    hovered: bool,
    title: &'a str,
    id: &'a str,
    picture: Option<&'a std::path::Path>,
    disappearing: bool,
    /// When the chat last moved, for the time in its corner; 0 for none.
    last_activity: i64,
    unread: bool,
    count: u32,
    marked_unread: bool,
    mention: bool,
    /// A community chat's badge at the name line's end: the community's
    /// name, or Announcements, and its colour.
    community: Option<(&'a str, egui::Color32)>,
    muted: bool,
    pinned: bool,
    /// The colours of the labels the chat wears: three show, then "+N".
    dots: Vec<egui::Color32>,
}

/// Where a row's preview line goes, once [`paint_row_head`] drew the rest.
struct RowLine {
    left: f32,
    line_y: f32,
    badge_right: f32,
    preview_color: egui::Color32,
}

/// Paints a chat row's highlight, avatar, name, time and badges.
fn paint_row_head(
    ui: &egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    rect: Rect,
    head: &RowHead<'_>,
) -> RowLine {
    if head.selected {
        widgets::row_highlight(ui, palette, rect, palette.surface_active);
    } else if head.hovered {
        widgets::row_highlight(ui, palette, rect, palette.surface_hover);
    }
    let avatar_rect = row_avatar(rect);
    widgets::paint_avatar(ui, palette, avatar_rect, head.title, head.id, head.picture);
    if head.disappearing {
        widgets::paint_disappearing_badge(ui, palette, avatar_rect);
    }

    let left = rect.left() + row_layout::TEXT_LEFT;
    let right = rect.right() - row_layout::RIGHT_INSET;
    let unread = head.unread;
    let muted = head.muted;
    let stamp_color = if unread && !muted {
        palette.accent
    } else {
        palette.dim
    };
    let stamp = if head.last_activity > 0 {
        crate::util::chat_stamp(locale, head.last_activity)
    } else {
        String::new()
    };
    let stamp_galley =
        ui.painter()
            .layout_no_wrap(stamp, theme::regular(row_layout::STAMP_SIZE), stamp_color);
    let name_top = rect.top() + row_layout::NAME_TOP;
    ui.painter().galley(
        pos2(right - stamp_galley.size().x, name_top + 1.0),
        stamp_galley.clone(),
        stamp_color,
    );
    let name_font = if unread {
        theme::semibold(row_layout::NAME_SIZE)
    } else {
        theme::regular(row_layout::NAME_SIZE)
    };
    let mut name_right = right - stamp_galley.size().x - 8.0;
    // A community's chat says which community, or Announcements, on a small
    // badge at the name line's end, so the row keeps its height.
    if let Some((badge, color)) = head.community {
        let line_height = ui
            .painter()
            .layout_no_wrap("A".to_owned(), name_font.clone(), palette.text)
            .size()
            .y;
        // At most half the room, so the chat's own name stays readable.
        let width = paint_card_badge(
            ui,
            palette,
            badge,
            color,
            (name_right - left) * 0.5,
            name_right,
            name_top + line_height / 2.0,
        );
        if width > 0.0 {
            name_right -= width + 6.0;
        }
    }
    let name_width = (name_right - left).max(0.0);
    let name = widgets::line(ui, head.title, name_font, palette.text, name_width, 1);
    name.paint(ui, pos2(left, name_top), palette.text);

    // Leave room for badges beside the latest-message preview.
    let mut badge_right = right;
    let line_y = rect.top() + row_layout::LINE_TOP;
    if unread {
        let width = widgets::unread_indicator(
            ui,
            palette,
            pos2(badge_right - 10.0, line_y + 8.0),
            head.count,
            head.marked_unread,
            muted,
        );
        badge_right -= width + 6.0;
    }
    if head.mention {
        let width = widgets::mention_badge(ui, palette, pos2(badge_right - 10.0, line_y + 8.0));
        badge_right -= width + 6.0;
    }
    if muted {
        let icon_rect =
            Rect::from_center_size(pos2(badge_right - 8.0, line_y + 8.0), Vec2::splat(15.0));
        Icon::VolumeX
            .image(palette.dim, 15.0)
            .paint_at(ui, icon_rect);
        badge_right -= 20.0;
    }
    if head.pinned {
        let icon_rect =
            Rect::from_center_size(pos2(badge_right - 8.0, line_y + 8.0), Vec2::splat(14.0));
        Icon::Pin.image(palette.dim, 14.0).paint_at(ui, icon_rect);
        badge_right -= 20.0;
    }
    // The labels the chat wears, as AppKit's row draws them: before the
    // preview, which gives up the room.
    if !head.dots.is_empty() {
        let shown = head.dots.len().min(3);
        let more = head.dots.len() - shown;
        let more_galley = (more > 0).then(|| {
            ui.painter()
                .layout_no_wrap(format!("+{more}"), theme::medium(10.5), palette.dim)
        });
        let width = shown as f32 * 8.0
            + (shown - 1) as f32 * 4.0
            + more_galley
                .as_ref()
                .map_or(0.0, |galley| 4.0 + galley.size().x);
        let mut x = badge_right - width;
        for color in &head.dots[..shown] {
            ui.painter()
                .circle_filled(pos2(x + 4.0, line_y + 8.0), 4.0, *color);
            x += 12.0;
        }
        if let Some(galley) = more_galley {
            let y = line_y + 8.0 - galley.size().y / 2.0;
            ui.painter().galley(pos2(x, y), galley, palette.dim);
        }
        badge_right -= width + 8.0;
    }
    let preview_color = if unread && !muted {
        palette.secondary
    } else {
        palette.dim
    };
    RowLine {
        left,
        line_y,
        badge_right,
        preview_color,
    }
}

/// A chat row's avatar, centred in the row's height.
fn row_avatar(rect: Rect) -> Rect {
    Rect::from_center_size(
        pos2(rect.left() + row_layout::AVATAR_CENTER, rect.center().y),
        Vec2::splat(row_layout::AVATAR),
    )
}

/// Where a chat row puts its parts, from the row's left and top edges. Other
/// lists beside the rail (Updates) lay their rows out the same way, so their
/// avatars and lines sit where the chats' do.
pub(crate) mod row_layout {
    /// The avatar's side, and its centre's distance from the row's left.
    pub const AVATAR: f32 = 48.0;
    pub const AVATAR_CENTER: f32 = 38.0;
    /// Where the name and the line under it start.
    pub const TEXT_LEFT: f32 = 76.0;
    /// The room right of the time and the badges.
    pub const RIGHT_INSET: f32 = 14.0;
    /// The top of the name, and of the line under it.
    pub const NAME_TOP: f32 = 14.0;
    pub const LINE_TOP: f32 = 38.0;
    /// Font sizes for the name and time.
    pub const NAME_SIZE: f32 = 13.5;
    pub const STAMP_SIZE: f32 = 11.5;
}

/// The widest a chat row's full-message tooltip grows before it wraps.
const FULL_PREVIEW_WIDTH: f32 = 360.0;
/// Lines a full-message tooltip shows before it ends in an ellipsis.
const FULL_PREVIEW_ROWS: usize = 12;
/// Characters of a message the tooltip lays out: far more than its rows
/// hold, so a very long message costs no more than a long one.
const FULL_PREVIEW_CHARS: usize = 2_000;

/// Where a chat row's latest-message preview sits, for hover tests.
pub fn preview_id(chat: &str) -> egui::Id {
    egui::Id::unique(("chat-preview", chat))
}

/// Shows the whole last message while the pointer rests on a chat row's
/// cut-short preview, as WhatsApp Web does. It keeps out of the way of an
/// open menu and of a drag.
fn full_preview_tooltip(
    app: &App,
    ui: &egui::Ui,
    chat: &str,
    area: Rect,
    prefix: &str,
    full: &str,
) {
    let hover = ui.interact(area, preview_id(chat), Sense::hover());
    if crate::macos::chat_list::tracking_menu()
        || egui::Popup::is_any_open(ui.ctx())
        || ui.ctx().dragged_id().is_some()
    {
        return;
    }
    egui::Tooltip::for_enabled(&hover)
        .width(FULL_PREVIEW_WIDTH)
        .show(|ui| {
            let full: String = full.chars().take(FULL_PREVIEW_CHARS).collect();
            let text = format!(
                "{prefix}{}",
                crate::markup::plain(&app.resolve_mention_tokens(&full), &[])
            );
            let color = ui.visuals().text_color();
            let line = widgets::line(
                ui,
                text.trim_end(),
                theme::regular(13.0),
                color,
                FULL_PREVIEW_WIDTH,
                FULL_PREVIEW_ROWS,
            );
            let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
            line.paint(ui, rect.min, color);
        });
}

/// What a screen reader reads out for a chat's unread state. A chat marked
/// unread by hand has no count to read, so it must not announce zero.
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

/// A chat's own notification sound, overriding Settings for this chat.
#[cfg(test)]
mod tests {
    use super::*;

    /// The list's title is asked for by itself, in the reader's language: a
    /// name chosen first and translated after is one the template never
    /// hears of, so no catalog can translate it.
    #[test]
    fn the_lists_title_is_translated() {
        let (_directory, mut app, _ids, _ctx) = chat_list_app(1);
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
    fn alt_navigation_scrolls_the_destination_chat_into_view() {
        let root = std::env::temp_dir().join(format!(
            "fs-whats-chat-list-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let (mut app, _events) = App::headless(AppDirs::under(&root), Settings::default());
        let mut first = String::new();
        let mut last = String::new();
        for index in 0..24 {
            let id = format!("49170000{index:04}@s.whatsapp.net");
            let mut chat = Chat::new(id.clone(), format!("Chat {index:02}"));
            chat.last_activity = 100 - i64::from(index);
            if index == 0 {
                first.clone_from(&id);
            }
            last.clone_from(&id);
            app.chats.push(chat);
        }
        app.open_chat = Some(first);

        let ctx = egui::Context::default();
        app.attach(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 240.0))),
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::ALT,
            }],
            ..Default::default()
        };
        let mut offset = 0.0;
        let mut output = ctx.run_ui(input, |ui| {
            super::super::keys::handle(&mut app, ui.ctx());
            let scroll_id = ui.make_persistent_id(egui::IdSalt::new("chat-list"));
            list(&mut app, ui);
            offset = egui::scroll_area::State::load(ui.ctx(), scroll_id)
                .expect("chat-list scroll state")
                .clamped_offset()
                .y;
        });
        output.textures_delta.clear();

        assert!(
            app.actions.contains(&Action::OpenChat(last)),
            "Alt+Up wraps to the last visible chat"
        );
        assert!(app.scroll_chat_into_view.is_none(), "reveal was consumed");
        assert!(offset > 0.0, "the list moved down to reveal the last row");
    }

    /// Moves a drawn list (`id` names where its scroll area's id was kept)
    /// to `offset`, as a reader's scrolling would.
    fn scroll_list_to(ctx: &egui::Context, id: egui::Id, offset: f32) {
        let id = ctx
            .data(|data| data.get_temp::<egui::Id>(id))
            .expect("the list was drawn");
        widgets::scroll_offset_later(ctx, id, vec2(0.0, offset));
    }

    /// A send follows its chat to the top only from a list that is within a
    /// row of the top; further down, the reader keeps their place.
    #[test]
    fn a_sent_message_scrolls_the_chat_list_to_the_top_only_from_near_it() {
        let (_directory, mut app, ids, ctx) = chat_list_app(24);
        let frame = |app: &mut App| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 240.0))),
                    ..Default::default()
                },
                |ui| list(app, ui),
            );
            output.textures_delta.clear();
            ctx.data(|data| data.get_temp::<f32>(list_offset_id()))
                .expect("chat-list offset")
        };
        app.scroll_chat_into_view = ids.last().cloned();
        let scrolled = frame(&mut app);
        assert!(scrolled > theme::ROW_HEIGHT, "the list starts far down");
        app.scroll_chats_to_top = true;
        assert_eq!(
            frame(&mut app),
            scrolled,
            "a reader far down keeps their place"
        );
        assert!(!app.scroll_chats_to_top, "the request was consumed");

        // Just over a row down still counts as working down the list.
        scroll_list_to(&ctx, list_offset_id().with("id"), theme::ROW_HEIGHT + 1.0);
        assert_eq!(frame(&mut app), theme::ROW_HEIGHT + 1.0);
        app.scroll_chats_to_top = true;
        assert_eq!(frame(&mut app), theme::ROW_HEIGHT + 1.0);

        scroll_list_to(&ctx, list_offset_id().with("id"), theme::ROW_HEIGHT / 2.0);
        assert_eq!(frame(&mut app), theme::ROW_HEIGHT / 2.0);
        app.scroll_chats_to_top = true;
        assert_eq!(frame(&mut app), 0.0, "the list is back at the top");
        assert_eq!(frame(&mut app), 0.0, "the list stays at the top");
    }

    #[test]
    fn a_send_while_search_results_show_does_not_move_the_list_later() {
        let (_directory, mut app, ids, ctx) = chat_list_app(24);
        let frame = |app: &mut App| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 240.0))),
                    ..Default::default()
                },
                |ui| list(app, ui),
            );
            output.textures_delta.clear();
            ctx.data(|data| data.get_temp::<f32>(list_offset_id()))
                .expect("chat-list offset")
        };
        app.scroll_chat_into_view = ids.last().cloned();
        let scrolled = frame(&mut app);
        assert!(scrolled > 0.0, "the list starts scrolled down");

        app.search = "Chat".into();
        app.scroll_chats_to_top = true;
        frame(&mut app);
        assert!(!app.scroll_chats_to_top, "the request was dropped");
        app.search.clear();
        assert_eq!(frame(&mut app), scrolled, "the list keeps its place");
    }

    #[test]
    fn numbered_shortcuts_reveal_locked_chats_and_consume_the_scroll_request() {
        let (_directory, mut app, ids, ctx) = chat_list_app(24);
        for chat in &mut app.chats {
            chat.locked = true;
        }
        app.page = Page::Chats;
        app.settings.set_chat_lock_code(Some("fixture-code"));
        app.actions
            .push(Action::UnlockLockedFolder("fixture-code".into()));
        app.background_frame(&ctx);
        assert!(app.locked_folder_open());

        let mut frame = |key: Option<Key>| {
            let mut offset = 0.0;
            let mut height = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 240.0))),
                    events: key
                        .into_iter()
                        .map(|key| egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::COMMAND,
                        })
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    super::super::keys::handle(&mut app, ui.ctx());
                    let scroll_id = ui.make_persistent_id(egui::IdSalt::new("locked-chats"));
                    height = ui.available_height();
                    list(&mut app, ui);
                    offset = egui::scroll_area::State::load(ui.ctx(), scroll_id)
                        .expect("locked-chats scroll state")
                        .clamped_offset()
                        .y;
                },
            );
            output.textures_delta.clear();
            (offset, height)
        };
        assert_eq!(frame(None).0, 0.0);
        let (offset, height) = frame(Some(Key::Num9));
        assert!(offset > 0.0, "the ninth locked chat starts off screen");
        assert!(8.0 * theme::ROW_HEIGHT >= offset);
        assert!(9.0 * theme::ROW_HEIGHT <= offset + height + 0.5);
        let (offset, _) = frame(Some(Key::Num1));
        assert_eq!(offset, 0.0, "navigating back reveals the first row");
        assert!(app.actions.contains(&Action::OpenChat(ids[8].clone())));
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
        assert!(app.scroll_chat_into_view.is_none(), "reveal was consumed");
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

    /// Both chip rows overflow in a narrow window (#444). Neither draws a
    /// scroll bar, at rest or hovered: a plain vertical wheel scrolls the row.
    #[test]
    fn narrow_chip_rows_draw_no_scroll_bar_and_follow_the_wheel() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = (0..8)
            .map(|index| crate::model::Label {
                id: index.to_string(),
                name: format!("Label {index}"),
                color_hex: "#25d366".into(),
                created_at: 0,
            })
            .collect();
        let ctx = egui::Context::default();
        app.attach(&ctx);
        // Narrow enough that both rows scroll.
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(220.0, 400.0))),
                    events,
                    ..Default::default()
                },
                |ui| filter_chips(&mut app, ui),
            );
            output.textures_delta.clear();
            output.shapes
        };
        frame(vec![]);
        let all = |ctx: &egui::Context| {
            ctx.data(|data| data.get_temp::<Rect>(filter_chip_id(ChatFilter::All)))
                .expect("the filter chips are drawn")
        };
        let first_label = ctx
            .data(|data| data.get_temp::<Rect>(super::chip_id("0")))
            .expect("the first label chip is drawn");

        /// Collects every visible thin rectangle in `shape` into `bars`. A
        /// scroll bar is a thin rectangle; chips are taller.
        fn thin_rects(shape: &egui::Shape, bars: &mut Vec<Rect>) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| thin_rects(shape, bars));
                }
                egui::Shape::Rect(rect)
                    if rect.rect.height() < 12.0
                        && rect.rect.width() > 12.0
                        && rect.fill.a() > 0 =>
                {
                    bars.push(rect.rect);
                }
                _ => {}
            }
        }
        let bars = |shapes: &[egui::epaint::ClippedShape]| {
            let mut bars = Vec::new();
            for clipped in shapes {
                thin_rects(&clipped.shape, &mut bars);
            }
            bars
        };

        // At rest, away from the rows, neither shows a bar.
        let mut shapes = Vec::new();
        for _ in 0..5 {
            shapes = frame(vec![egui::Event::PointerMoved(egui::pos2(110.0, 380.0))]);
        }
        let resting = bars(&shapes);
        assert!(
            resting.is_empty(),
            "the chip rows show bars at rest: {resting:?}"
        );

        for pointer in [all(&ctx).center(), first_label.center()] {
            let mut shapes = Vec::new();
            for _ in 0..5 {
                shapes = frame(vec![egui::Event::PointerMoved(pointer)]);
            }
            let shown = bars(&shapes);
            assert!(shown.is_empty(), "a hovered chip row drew {shown:?}");
        }

        let before = all(&ctx).left();
        // The middle of the row.
        let pointer = egui::pos2(110.0, all(&ctx).center().y);
        frame(vec![
            egui::Event::PointerMoved(pointer),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            },
        ]);
        frame(vec![egui::Event::PointerMoved(pointer)]);
        assert!(
            all(&ctx).left() < before - 1.0,
            "a vertical wheel left the filter chips at {before}, now {}",
            all(&ctx).left()
        );
    }
    /// An app with `count` chats, newest first, and a context to draw it in.
    /// AppKit's row says what the egui row says: the same title, the same
    /// VoiceOver text, the same marks and colours.
    #[test]
    fn the_native_row_carries_what_the_egui_row_paints() {
        use crate::macos::chat_list::flag;
        let (_directory, mut app, ids, _ctx) = chat_list_app(3);
        let now = crate::util::now();
        app.chats[0].unread = 120;
        app.chats[0].unread_mention = Some("m1".into());
        app.chats[0].pinned = true;
        app.chats[1].marked_unread = true;
        app.chats[1].muted_until = Some(0);
        let palette = app.palette;
        let rgba = |color: egui::Color32| color.to_srgba_unmultiplied();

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

    /// The preview line keeps its parts in the egui row's order and weights:
    /// ticks for what we sent, the sender of a group's message, then the text
    /// with its lines run together.
    #[test]
    fn the_native_preview_follows_the_egui_rows_parts() {
        use crate::macos::chat_list::flag;
        let (_directory, mut app, _ids, _ctx) = chat_list_app(2);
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

        // A draft waits in the accent, as in the egui row.
        let drafted = app.chats[1].id.clone();
        app.drafts.insert(drafted, "hola".into());
        let chat = app.chats[1].clone();
        let row = native_row(&mut app, &chat, now);
        let weights: Vec<_> = row.runs.iter().map(|run| run.weight).collect();
        assert_eq!(weights, [1, 0]);
        assert_eq!(row.runs[0].rgba, palette.accent.to_srgba_unmultiplied());
        assert_eq!(row.runs[1].text, "hola");
    }

    #[test]
    fn native_new_chat_matches_the_original_header_slot() {
        let (_dir, mut app, _, ctx) = chat_list_app(1);
        theme::apply(&ctx, &app.palette);
        let mut original = None;
        for native in [false, true] {
            app.window_attached = native;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let response = new_chat_button(&mut app, ui, "New chat (⌘N)");
                    if native {
                        let layout = app.new_chat_button.as_ref().unwrap();
                        assert_eq!(Some(layout.rect), original);
                        assert_eq!(layout.size, 18.0);
                        assert_eq!(layout.tooltip, "New chat (⌘N)");
                    } else {
                        original = Some(crate::ui::bounds(response.rect));
                    }
                });
            });
            out.textures_delta.clear();
        }
    }

    /// Without a live window the egui rows draw the list: the headless
    /// layouts and every test that finds a row by its id keep working.
    #[test]
    fn headless_windows_keep_the_egui_rows() {
        let (_directory, mut app, ids, ctx) = chat_list_app(4);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| show(&mut app, ui));
        output.textures_delta.clear();
        assert!(!app.window_attached);
        assert!(
            ctx.data(|data| data.get_temp::<egui::Rect>(chat_row_id(&ids[0])))
                .is_some()
        );
    }

    fn chat_list_app(count: usize) -> (tempfile::TempDir, App, Vec<String>, egui::Context) {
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
        let ctx = egui::Context::default();
        app.attach(&ctx);
        (directory, app, ids, ctx)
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

    /// Draws the label chips once, so their rects are recorded.
    fn draw(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420.0, 240.0))),
            events,
            ..Default::default()
        };

        let mut output = ctx.run_ui(input, |ui| {
            if !app.labels.is_empty() {
                chip_row(app, ui, Chips::Labels);
            }
        });
        output.textures_delta.clear();
    }

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn a_label_chip_picks_its_label_and_a_second_click_shows_all() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = vec![label("label-1", "Work")];
        let ctx = egui::Context::default();
        app.attach(&ctx);
        draw(&mut app, &ctx, Vec::new());
        let rect = ctx
            .data(|data| data.get_temp::<Rect>(chip_id("label-1")))
            .expect("the label chip is drawn");
        let pos = rect.center();
        draw(&mut app, &ctx, click(pos));
        assert!(
            app.actions
                .contains(&Action::SelectLabel(Some("label-1".into()))),
            "a click picks the label"
        );
        app.actions.clear();
        app.label_filter = Some("label-1".into());
        draw(&mut app, &ctx, Vec::new());
        draw(&mut app, &ctx, click(pos));
        assert!(
            app.actions.contains(&Action::SelectLabel(None)),
            "a second click on the active chip shows every chat"
        );
    }

    #[test]
    fn the_label_row_appears_with_the_first_label() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        let ctx = egui::Context::default();
        app.attach(&ctx);
        draw(&mut app, &ctx, Vec::new());
        let drawn = |ctx: &egui::Context, id| ctx.data(|data| data.get_temp::<Rect>(id)).is_some();
        assert!(
            !drawn(&ctx, chip_row_id()),
            "no label row before there is a label"
        );
        app.labels = vec![label("label-1", "Work")];
        draw(&mut app, &ctx, Vec::new());
        assert!(drawn(&ctx, chip_row_id()), "the row appears with a label");
        assert!(
            drawn(&ctx, chip_id("label-1")),
            "each label gets its own chip"
        );
    }
}

#[cfg(test)]
mod call_table_tests {
    use super::super::calls::tests::{ADA, GRACE, call, group_entry};
    use super::{call_list as list, call_row_id as row_id};
    use crate::app::App;
    use crate::model::{Action, CallStatus, Content};
    use egui::{Rect, vec2};

    fn calls_app() -> (tempfile::TempDir, App, egui::Context) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.page = crate::model::Page::Calls;
        app.call_log = vec![
            call(ADA, "1", false, 60, CallStatus::Missed),
            call(GRACE, "2", true, 30, CallStatus::Answered),
        ];
        app.call_log_loaded = true;
        let ctx = egui::Context::default();
        app.attach(&ctx);
        (directory, app, ctx)
    }

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| list(app, ui),
        );
        output.textures_delta.clear();
    }

    fn click(at: egui::Pos2) -> Vec<egui::Event> {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(at), press(true), press(false)]
    }

    #[test]
    fn a_history_row_opens_its_chat_and_its_button_calls_back() {
        let (_directory, mut app, ctx) = calls_app();
        frame(&mut app, &ctx, vec![]);
        let row = ctx.read_response(row_id(ADA, "1")).unwrap().rect;
        frame(&mut app, &ctx, click(row.left_center() + vec2(40.0, 0.0)));
        frame(&mut app, &ctx, vec![]);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::PickCall { chat, message }] if chat == ADA && message == "1"
        ));
        app.actions.clear();
        // The call-back button sits at the row's right end.
        frame(&mut app, &ctx, click(row.right_center() - vec2(30.0, 0.0)));
        frame(&mut app, &ctx, vec![]);
        assert!(
            matches!(app.actions.as_slice(), [Action::StartCall(chat)] if chat == ADA),
            "{:?}",
            app.actions
        );
    }

    /// A group's call is called back in its group, as its chat's header
    /// starts one, while group calls are on.
    #[test]
    fn a_groups_call_is_called_back_in_the_group() {
        let _on = crate::calls::override_group_calls(true);
        let group = "120363000000000009@g.us";
        let actions = press_a_groups_call_back(group);
        assert!(
            matches!(actions.as_slice(), [Action::StartCall(chat)] if chat == group),
            "{actions:?}"
        );
    }

    /// With group calls off, a group's row has no button to call it back.
    #[test]
    fn with_group_calls_off_a_groups_call_is_not_called_back() {
        let _off = crate::calls::override_group_calls(false);
        let actions = press_a_groups_call_back("120363000000000009@g.us");
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::StartCall(_) | Action::StartVideoCall(_))),
            "{actions:?}"
        );
    }

    /// Presses where a group call's row has its call-back button, and returns what that did.
    fn press_a_groups_call_back(group: &str) -> Vec<Action> {
        let (_directory, mut app, ctx) = calls_app();
        let mut entry = call(group, "8", true, 60, CallStatus::Answered);
        if let Content::Call { group, .. } = &mut entry.content {
            *group = true;
        }
        app.call_log.insert(0, entry);
        frame(&mut app, &ctx, vec![]);
        let row = ctx
            .read_response(row_id(group, "8"))
            .expect("the group's call is listed")
            .rect;
        frame(&mut app, &ctx, click(row.right_center() - vec2(30.0, 0.0)));
        frame(&mut app, &ctx, vec![]);
        std::mem::take(&mut app.actions)
    }

    /// A call joined through a link is listed as "Call link", with nothing
    /// to open and nobody to call back: a click on it does nothing.
    #[test]
    fn a_call_link_row_only_records_the_call() {
        let (_directory, mut app, ctx) = calls_app();
        let link = crate::model::CALL_LINK_CHAT;
        app.call_log
            .insert(0, call(link, "9", true, 90, CallStatus::Answered));
        app.calls_search = "call link".to_owned();
        frame(&mut app, &ctx, vec![]);
        let row = ctx
            .read_response(row_id(link, "9"))
            .expect("the row is listed and found by its name")
            .rect;
        frame(&mut app, &ctx, click(row.left_center() + vec2(40.0, 0.0)));
        frame(&mut app, &ctx, click(row.right_center() - vec2(30.0, 0.0)));
        frame(&mut app, &ctx, vec![]);
        assert!(app.actions.is_empty(), "{:?}", app.actions);
    }

    #[test]
    fn a_call_from_the_new_call_list_closes_it() {
        let (_directory, mut app, ctx) = calls_app();
        app.new_call = true;
        app.chats.push(crate::model::Chat::new(
            GRACE.to_owned(),
            "Grace".to_owned(),
        ));
        frame(&mut app, &ctx, vec![]);
        // The voice button is the second from the right on each row: the
        // first one a click down the list meets calls.
        let mut found = None;
        for y in (0..600).step_by(4) {
            let at = egui::pos2(400.0 - 12.0 - 30.0 - 4.0 - 15.0, y as f32);
            app.actions.clear();
            frame(&mut app, &ctx, click(at));
            frame(&mut app, &ctx, vec![]);
            if !app.actions.is_empty() {
                found = Some(app.actions.clone());
                break;
            }
        }
        let actions = found.expect("a voice button answers a click");
        assert!(
            matches!(
                actions.as_slice(),
                [Action::StartCall(_), Action::ShowNewCall(false)]
            ),
            "{actions:?}"
        );
    }

    /// Every word one frame of the history drew, in a list 400 points wide.
    fn drawn_rows(app: &mut App, ctx: &egui::Context) -> Vec<String> {
        drawn_lines(app, ctx, 400.0)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// Every line one frame of the history drew, in a list `width` points
    /// wide, each with the width it was drawn at. A galley keeps its whole
    /// text when its end is cut off, so a line's width is what tells.
    fn drawn_lines(app: &mut App, ctx: &egui::Context, width: f32) -> Vec<(String, f32)> {
        fn texts(shape: &egui::Shape, out: &mut Vec<(String, f32)>) {
            match shape {
                egui::Shape::Text(text) => {
                    out.push((text.galley.text().to_owned(), text.galley.size().x));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
                _ => {}
            }
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.0))),
                ..Default::default()
            },
            |ui| list(app, ui),
        );
        output.textures_delta.clear();
        let mut out = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut out);
        }
        out
    }

    /// How wide `text` is in a history row's font, laid out whole.
    fn whole_width(ctx: &egui::Context, text: &str) -> f32 {
        let mut width = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            width = ui
                .painter()
                .layout_no_wrap(
                    text.to_owned(),
                    crate::theme::regular(13.0),
                    egui::Color32::WHITE,
                )
                .size()
                .x;
        });
        output.textures_delta.clear();
        width
    }

    /// A group call's history row says how many people were on it, as the rest of the summary
    /// is, and a one-to-one row says nothing of the kind. The 400-point list has no room for
    /// the whole line, so the count comes after a kind cut short.
    #[test]
    fn a_groups_history_row_says_how_many_were_on_the_call() {
        let (_directory, mut app, ctx) = calls_app();
        let group = "120363000000000009@g.us";
        app.call_log.insert(0, group_entry(group, "g", Some(4)));
        frame(&mut app, &ctx, vec![]);
        let drawn = drawn_rows(&mut app, &ctx);
        let counted: Vec<&String> = drawn
            .iter()
            .filter(|text| text.contains("participant"))
            .collect();
        assert_eq!(
            counted,
            ["· 12 min 34 s · 4 participants"],
            "only the group's row is counted: {drawn:?}"
        );
        // The one-to-one rows the same list holds keep to what they said before.
        assert!(
            drawn.iter().any(|text| text == "Missed voice call"),
            "{drawn:?}"
        );
        assert!(drawn.iter().any(|text| text == "Voice call"), "{drawn:?}");
    }

    /// A row too narrow for its whole summary cuts the kind of call short and keeps how long the
    /// call was, with everyone on it, whole (#1162).
    #[test]
    fn a_narrow_history_row_keeps_how_long_the_call_was() {
        let (_directory, mut app, ctx) = calls_app();
        let group = "120363000000000009@g.us";
        app.call_log.insert(0, group_entry(group, "g", Some(4)));
        frame(&mut app, &ctx, vec![]);
        let drawn = drawn_lines(&mut app, &ctx, 400.0);
        let drawn_width = |text: &str| {
            drawn
                .iter()
                .find(|(drawn, _)| drawn == text)
                .map(|(_, width)| *width)
        };
        let rest = "· 12 min 34 s · 4 participants";
        let rest_width = drawn_width(rest).expect("the length and the count are drawn");
        assert!(
            (rest_width - whole_width(&ctx, rest)).abs() < 0.5,
            "they are drawn whole, {rest_width} of {}: {drawn:?}",
            whole_width(&ctx, rest)
        );
        let kind = drawn_width("Group video call").expect("the kind is drawn");
        assert!(
            kind < whole_width(&ctx, "Group video call") - 1.0,
            "the kind of call gives way: {drawn:?}"
        );
    }
}
