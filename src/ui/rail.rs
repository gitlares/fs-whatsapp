//! The navigation rail on the left of the chat list, as WhatsApp's desktop
//! clients have it: Chats, Calls, Updates and Communities at the top;
//! Starred, Archived and Locked chats (while there are any), Settings and our
//! own avatar (the account switcher) at the bottom.

use egui::{Color32, Frame, Margin, Rect, Sense, Vec2, vec2};

use crate::app::App;
use crate::i18n::gettext;
use crate::macos::rail as native;
use crate::model::{Action, Page};
use crate::theme::{self, Icon, Palette};

use super::focus::{Stop, TabStop};
use super::widgets;

/// Width of the rail, on every platform.
pub const WIDTH: f32 = 52.0;
/// The lit square behind a destination's icon.
const PLATE: f32 = 36.0;
/// A destination's icon.
const ICON: f32 = 20.0;
/// Our avatar at the foot of the rail.
const AVATAR: f32 = 32.0;
/// Room around every plate: above the first, between each and the next, below
/// the avatar, and beside each (the rail is a plate and twice this wide), so a
/// plate sits as far from the window's top and bottom as from its side.
const GAP: f32 = 8.0;
/// The least room between a destination's count and the rail's right edge.
const BADGE_MARGIN: f32 = 2.0;
/// The left margin of the chat list's and the conversation's headers.
const HEADER_MARGIN: f32 = 14.0;

/// Where the rail was laid out, for layout tests.
pub(crate) fn rect_id() -> egui::Id {
    egui::Id::unique("nav-rail")
}

/// Stable id of a destination's button, for tests and the demo.
pub fn destination_id(destination: Destination) -> egui::Id {
    egui::Id::unique(("nav-rail-destination", destination as u8))
}

/// How far the macOS traffic lights reach past the rail: what a header
/// beside the rail leaves free at its left. Zero elsewhere and in full
/// screen.
pub fn lights_overhang(ctx: &egui::Context) -> f32 {
    lights_past(ctx, WIDTH)
}

/// How far the macOS traffic lights reach into a header that starts `left`
/// points from the window's edge, past the header's own margin. Their
/// footprint already ends AppKit's gap after the zoom button, so the margin
/// is not added to it.
pub(crate) fn lights_past(ctx: &egui::Context, left: f32) -> f32 {
    (theme::traffic_light_inset(ctx) - left - HEADER_MARGIN).max(0.0)
}

/// Where a destination's count was drawn, for layout tests.
pub(crate) fn badge_rect_id(destination: Destination) -> egui::Id {
    egui::Id::unique(("nav-rail-badge", destination as u8))
}

/// The height of the window buttons' row over the rail's top. The first
/// plate starts [`GAP`] under it, as far as every plate sits from the rail's
/// side. Beside the list the row is the title bar the buttons share with the
/// headers.
fn buttons_row(ctx: &egui::Context) -> f32 {
    if theme::traffic_light_inset(ctx) <= 0.0 {
        0.0
    } else {
        theme::TOP_BAR_HEIGHT
    }
}

/// A place the rail leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Chats,
    Calls,
    Updates,
    Communities,
    /// The unread chats of every account, with a second account linked.
    AllUnread,
    Starred,
    Archived,
    Locked,
    Settings,
}

impl Destination {
    /// Every destination, top group first, in the order the rail draws them.
    pub const TOP: [Self; 4] = [Self::Chats, Self::Calls, Self::Updates, Self::Communities];
    /// The bottom group, above our avatar; each only while it is offered.
    pub const BOTTOM: [Self; 5] = [
        Self::AllUnread,
        Self::Starred,
        Self::Archived,
        Self::Locked,
        Self::Settings,
    ];

    /// The id AppKit's view reports a click under.
    pub fn id(self) -> u8 {
        self as u8
    }

    /// The destination a click's id names.
    pub fn from_id(id: u8) -> Option<Self> {
        Self::TOP
            .into_iter()
            .chain(Self::BOTTOM)
            .find(|destination| destination.id() == id)
    }

    /// Whether the window shows this destination now: its icon is lit.
    pub fn lit(self, app: &App) -> bool {
        let every = app.page == Page::Chats && app.show_all_unread;
        let chats = app.page == Page::Chats && !app.show_starred && !every;
        match self {
            Self::Chats => chats && !app.show_archived && !app.locked_folder_open(),
            Self::Calls => app.page == Page::Calls,
            Self::Updates => app.page == Page::Updates,
            Self::Communities => app.page == Page::Communities,
            Self::AllUnread => every,
            Self::Starred => app.page == Page::Chats && app.show_starred && !every,
            Self::Archived => chats && app.show_archived,
            Self::Locked => chats && app.locked_folder_open(),
            Self::Settings => matches!(app.page, Page::Settings | Page::Wallpaper),
        }
    }

    /// Whether the rail offers this destination: Archived while chats are
    /// archived and Locked while chats are locked, as their chips used to.
    pub fn offered(self, app: &App) -> bool {
        match self {
            Self::AllUnread => app.offers_all_unread(),
            Self::Archived => app.archived_count() > 0 || app.show_archived,
            Self::Locked => app.locked_count() > 0 || app.locked_folder_open(),
            _ => true,
        }
    }

    /// The actions that bring the window here. None of the destinations is
    /// a toggle but Settings, whose button closes it again as Escape does.
    pub fn actions(self, app: &App) -> Vec<Action> {
        let mut actions = Vec::new();
        // Every other destination but Settings leaves every account's
        // unread chats, which are not a toggle either.
        if app.show_all_unread && !matches!(self, Self::AllUnread | Self::Settings) {
            actions.push(Action::ShowAllUnread(false));
        }
        let to_chats = |actions: &mut Vec<Action>| {
            if app.page != Page::Chats {
                actions.push(Action::Open(Page::Chats));
            }
            if app.show_starred {
                actions.push(Action::ToggleStarred);
            }
        };
        match self {
            Self::Chats => {
                to_chats(&mut actions);
                if app.show_archived {
                    actions.push(Action::ShowArchived(false));
                }
                if app.locked_folder {
                    actions.push(Action::CloseLockedFolder);
                }
            }
            Self::Calls => {
                if app.page != Page::Calls {
                    actions.push(Action::Open(Page::Calls));
                }
            }
            Self::Updates => {
                if app.page != Page::Updates {
                    actions.push(Action::Open(Page::Updates));
                }
            }
            Self::Communities => {
                if app.page != Page::Communities {
                    actions.push(Action::Open(Page::Communities));
                }
            }
            Self::AllUnread => {
                if !self.lit(app) {
                    actions.push(Action::ShowAllUnread(true));
                }
            }
            Self::Starred => {
                if app.page != Page::Chats {
                    actions.push(Action::Open(Page::Chats));
                }
                if !app.show_starred {
                    actions.push(Action::ToggleStarred);
                }
            }
            Self::Archived => {
                if !self.lit(app) {
                    to_chats(&mut actions);
                    actions.push(Action::ShowArchived(true));
                }
            }
            Self::Locked => {
                if !self.lit(app) {
                    to_chats(&mut actions);
                    actions.push(Action::OpenLockedFolder);
                }
            }
            Self::Settings => actions.push(Action::ToggleSettings),
        }
        actions
    }
}

/// Navigation stays beside the resizable chat list.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // The traffic lights share the header background with the chat list.
    let title_bar = buttons_row(ui.ctx()) > 0.0;
    // Its own panel id: sharing the list's would hand that resizable panel
    // this narrow width, and it would save it as the list's width.
    let panel = egui::Panel::left("chat-rail")
        .resizable(false)
        .exact_size(WIDTH)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(if title_bar {
                    egui::Color32::TRANSPARENT
                } else {
                    palette.rail()
                })
                .inner_margin(Margin::ZERO),
        );
    // A click AppKit's view took last frame, applied as an egui click is.
    for id in native::take_clicks() {
        match id {
            // Our avatar opens the switcher, as the egui click does.
            native::AVATAR_ID => app.account_menu = true,
            native::WHEEL_NEXT | native::WHEEL_BACK if app.has_several_accounts() => {
                let step = if id == native::WHEEL_NEXT { 1 } else { -1 };
                app.actions.push(Action::CycleAccount(step));
            }
            _ => {}
        }
        if let Some(destination) = Destination::from_id(id).filter(|d| d.offered(app)) {
            let actions = destination.actions(app);
            app.actions.extend(actions);
        }
    }
    let hosted = native::hosted(ui.ctx());
    // The view draws the plates once it exists, and while nothing covers
    // them: egui's popups and dialogs would show beneath it.
    let live = native_live(
        hosted,
        native::ready(),
        egui::Popup::is_any_open(ui.ctx()),
        app.dialog.is_some() || app.call_screen_up(),
    );
    let mut items: Vec<native::Item> = Vec::new();
    let mut native_rect = Rect::NOTHING;
    let response = panel.show(ui, |ui| {
        if title_bar {
            // Side by side, never one over the other: a translucent palette
            // would show both.
            let rect = ui.max_rect();
            let (bar, rest) = rect.split_top_bottom_at_y(rect.top() + theme::TOP_BAR_HEIGHT);
            ui.painter().rect_filled(bar, 0.0, palette.sidebar());
            ui.painter().rect_filled(rest, 0.0, palette.rail());
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let above = buttons_row(ui.ctx());
        if above > 0.0 {
            // Match the side gap below the window buttons.
            let (top, _) = ui.allocate_exact_size(vec2(width, above + GAP), Sense::hover());
            super::titlebar_drag(ui, top);
        } else {
            ui.add_space(GAP);
        }
        let bottom: Vec<Destination> = Destination::BOTTOM
            .into_iter()
            .filter(|destination| destination.offered(app))
            .collect();
        let foot = foot_height(bottom.len());
        let top = Destination::TOP;
        let minimum = minimum_height(top.len(), bottom.len());
        // Only a window too short for the rail scrolls it. One that fits
        // holds it still, so a touchpad over it cannot nudge the top plate
        // under the edge.
        let fits = ui.available_height() >= minimum;
        let height = ui.available_height().max(minimum);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("navigation-rail")
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .vscroll(!fits);
        if fits {
            area = area.vertical_scroll_offset(0.0);
        }
        let mut paint = Paint {
            hosted,
            live,
            items: &mut items,
        };
        area.show(ui, |ui| {
            // Keep the usual spacing in a tall window. In a short one
            // the content keeps its minimum height and scrolls instead
            // of leaving the bottom buttons beyond the window.
            ui.set_height(height);
            for (index, destination) in top.into_iter().enumerate() {
                if index > 0 {
                    ui.add_space(GAP);
                }
                destination_button(app, ui, &palette, destination, &mut paint);
            }
            let rest = (ui.available_height() - foot).max(0.0);
            ui.add_space(rest);
            for destination in bottom {
                ui.add_space(GAP);
                destination_button(app, ui, &palette, destination, &mut paint);
            }
            ui.add_space(GAP);
            ui.vertical_centered(|ui| {
                let (button, avatar, tooltip, access) =
                    super::accounts::avatar_button_painting(app, ui, AVATAR, !live);
                let button = button.tab_stop(Stop::Profile);
                if hosted {
                    paint.items.push(native::Item {
                        id: native::AVATAR_ID,
                        lit: false,
                        focus: false,
                        plate: native::pack(button.rect),
                        badge: None,
                        tooltip,
                        access,
                        icon: super::accounts::avatar_glyph(app),
                        avatar: Some(avatar),
                    });
                }
            });
            native_rect = ui.clip_rect();
        });
    });
    if hosted {
        native::submit(native::Frame {
            rect: native_rect,
            hidden: !live,
            items,
            style: native_style(&palette),
        });
    }
    let rect = response.response.rect;
    ui.ctx().data_mut(|data| data.insert_temp(rect_id(), rect));
}

/// One destination: its icon on a rounded plate, lit as the selected chat
/// row is while the window shows it, with its name and shortcut in the
/// tooltip, in a cell `height` points tall.
fn destination_button(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    destination: Destination,
    paint: &mut Paint,
) {
    let height = PLATE;
    let lit = destination.lit(app);
    let mut badge = 0;
    let (icon, stop, label) = match destination {
        Destination::Chats => (
            Icon::MessageCircle,
            Stop::Chats,
            format!(
                "{} ({})",
                gettext(app.locale, "Chats"),
                super::keys::label("Ctrl+Shift+1")
            ),
        ),
        Destination::Calls => (
            Icon::Phone,
            Stop::Calls,
            format!(
                "{} ({})",
                gettext(app.locale, "Calls"),
                super::keys::label("Ctrl+Shift+2")
            ),
        ),
        Destination::Updates => (
            Icon::CircleDashed,
            Stop::Updates,
            format!(
                "{} ({})",
                gettext(app.locale, "Updates"),
                super::keys::label("Ctrl+Shift+3")
            ),
        ),
        Destination::Communities => {
            badge = app
                .communities
                .iter()
                .map(|c| app.community_unread(c))
                .sum::<usize>() as u32;
            (
                Icon::Users,
                Stop::Communities,
                format!(
                    "{} ({})",
                    gettext(app.locale, "Communities"),
                    super::keys::label("Ctrl+Shift+4")
                ),
            )
        }
        Destination::AllUnread => {
            // As the app icon counts them: a muted number's chats stay out.
            badge = app.unread_chat_count_everywhere();
            (
                Icon::Inbox,
                Stop::AllUnread,
                gettext(app.locale, "Unread in every account").into_owned(),
            )
        }
        Destination::Starred => (
            Icon::Star,
            Stop::Starred,
            gettext(app.locale, "Starred messages").into_owned(),
        ),
        Destination::Archived => {
            // The count the Archived chip carried: archived chats unread.
            badge = app.archived_unread() as u32;
            (
                Icon::Archive,
                Stop::Archived,
                gettext(app.locale, "Archived").into_owned(),
            )
        }
        Destination::Locked => (
            Icon::Lock,
            Stop::Locked,
            gettext(app.locale, "Locked").into_owned(),
        ),
        // Same as before the rail: the label says what the click does now.
        Destination::Settings => {
            let text = if lit {
                crate::i18n::gettext(app.locale, "Close settings (Ctrl+,)")
            } else {
                crate::i18n::gettext(app.locale, "Settings (Ctrl+,)")
            };
            (Icon::Settings, Stop::Settings, super::keys::label(&text))
        }
    };
    let (cell, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plate = Rect::from_center_size(cell.center(), Vec2::splat(PLATE));
    // While AppKit's view draws and answers the pointer, egui keeps only the
    // keyboard: the tab stop, the focus and Enter or Space.
    let egui_paints = !paint.live;
    let mut response = ui.interact(plate, destination_id(destination), Sense::click());
    if egui_paints {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    theme::reveal_focus(&response);
    let spoken = spoken(&label, badge);
    if egui_paints {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), lit, spoken.as_str())
        });
    }
    if paint.hosted {
        let badge_info = (badge > 0).then(|| {
            let text = badge_text(badge);
            let width = ui
                .painter()
                .layout_no_wrap(text.clone(), theme::semibold(9.0), palette.on_accent)
                .size()
                .x;
            let (pill, outer) = badge_geometry(
                width,
                Rect::from_center_size(plate.center(), Vec2::splat(ICON)),
                cell.right() - BADGE_MARGIN,
            );
            ui.ctx()
                .data_mut(|data| data.insert_temp(badge_rect_id(destination), outer));
            native::Badge {
                text,
                pill: native::pack(pill),
                outer: native::pack(outer),
                ring_rest: ring(palette.rail(), false),
                ring_hover: ring(palette.surface_hover, palette.vibrant()),
                ring_lit: ring(palette.surface_active, palette.vibrant()),
            }
        });
        paint.items.push(native::Item {
            id: destination.id(),
            lit,
            focus: response.has_focus(),
            plate: native::pack(plate),
            badge: badge_info,
            tooltip: label.clone(),
            access: spoken.clone(),
            icon: icon.bytes(),
            avatar: None,
        });
    }
    if egui_paints && ui.is_rect_visible(plate) {
        let hovered = response.hovered() || response.has_focus();
        if lit {
            widgets::highlight_card(ui, palette, plate, palette.surface_active);
        } else if hovered {
            widgets::highlight_card(ui, palette, plate, palette.surface_hover);
        }
        let tint = if lit || hovered {
            palette.text
        } else {
            palette.secondary
        };
        let scale = if response.is_pointer_button_down_on() {
            0.92
        } else {
            1.0
        };
        theme::paint_icon(ui, icon, plate, ICON * scale, tint);
        if badge > 0 {
            // Ringed in what lies behind it, mostly the plate when it is
            // lit. A vibrant window's tint, or a translucent rail, would
            // paint that colour a second time, so the badge has no ring there.
            let behind = if lit {
                palette.surface_active
            } else if hovered {
                palette.surface_hover
            } else {
                palette.rail()
            };
            let ring =
                (behind.is_opaque() && !(palette.vibrant() && (lit || hovered))).then_some(behind);
            // Inside the rail however wide the count.
            let drawn = widgets::icon_badge(
                ui,
                palette,
                Rect::from_center_size(plate.center(), Vec2::splat(ICON)),
                badge,
                ring,
                cell.right() - BADGE_MARGIN,
            );
            ui.ctx()
                .data_mut(|data| data.insert_temp(badge_rect_id(destination), drawn));
        }
    }
    let response = if egui_paints {
        response.on_hover_text(label)
    } else {
        response
    };
    let response = response.tab_stop(stop);
    if response.clicked() {
        let actions = destination.actions(app);
        app.actions.extend(actions);
    }
}

/// How a frame draws the destinations: egui itself, or AppKit's view, which
/// is handed each destination as plain data.
struct Paint<'a> {
    /// The window can host the view.
    hosted: bool,
    /// The view draws the plates now, not egui.
    live: bool,
    items: &'a mut Vec<native::Item>,
}

/// Whether AppKit's view draws the plates this frame: it exists, and no
/// popup or dialog of egui's would be covered by it.
fn native_live(hosted: bool, ready: bool, popup: bool, dialog: bool) -> bool {
    hosted && ready && !popup && !dialog
}

/// What a screen reader says: the name, then the count when there is one.
fn spoken(label: &str, badge: u32) -> String {
    if badge > 0 {
        format!("{label}, {badge}")
    } else {
        label.to_owned()
    }
}

/// A count as the badge writes it.
fn badge_text(count: u32) -> String {
    if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    }
}

/// The room below the top plates: the bottom group, its gaps, the avatar.
fn foot_height(bottom: usize) -> f32 {
    bottom as f32 * (PLATE + GAP) + GAP + AVATAR + GAP
}

/// The least height that shows every plate and the avatar.
fn minimum_height(top: usize, bottom: usize) -> f32 {
    top as f32 * PLATE + (top.max(1) - 1) as f32 * GAP + foot_height(bottom)
}

/// A count's pill and the ring around it, on an icon's top-right corner, as
/// `widgets::icon_badge` lays them out: `text_width` is the count's width. A
/// wide count moves left rather than past `max_right`.
fn badge_geometry(text_width: f32, icon: Rect, max_right: f32) -> (Rect, Rect) {
    let size = vec2(
        (text_width + 8.0).max(widgets::ICON_BADGE_HEIGHT),
        widgets::ICON_BADGE_HEIGHT,
    );
    let mut center = egui::pos2(icon.right(), icon.top() - 1.0);
    center.x = center
        .x
        .min(max_right - widgets::ICON_BADGE_RING - size.x / 2.0);
    let pill = Rect::from_center_size(center, size);
    (pill, pill.expand(widgets::ICON_BADGE_RING))
}

/// The ring colour over `behind`, none (zero alpha) where that colour cannot
/// be painted twice: a translucent one, or a plate tint over vibrancy.
fn ring(behind: Color32, vibrant_plate: bool) -> [u8; 4] {
    if behind.is_opaque() && !vibrant_plate {
        behind.to_srgba_unmultiplied()
    } else {
        [0; 4]
    }
}

/// The colours AppKit's view paints with: what `highlight_card` and the
/// icons use.
fn native_style(palette: &Palette) -> native::Style {
    let rgba = |color: Color32| color.to_srgba_unmultiplied();
    let (selected, hover) = if palette.vibrant() {
        (
            palette.tint(theme::TINT_SELECTED),
            palette.tint(theme::TINT_HOVER),
        )
    } else {
        (palette.surface_active, palette.surface_hover)
    };
    native::Style {
        text: rgba(palette.text),
        secondary: rgba(palette.secondary),
        accent: rgba(palette.accent),
        on_accent: rgba(palette.on_accent),
        selected_fill: rgba(selected),
        hover_fill: rgba(hover),
        selected_edge: rgba(palette.raised_edge(palette.surface_active)),
        hover_edge: rgba(palette.raised_edge(palette.surface_hover)),
        shadow: rgba(palette.bubble_shadow().color.gamma_multiply(0.6)),
        vibrant: u8::from(palette.vibrant()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        (root, app)
    }

    #[test]
    fn one_destination_is_lit_at_a_time() {
        let (_root, mut app) = app();
        let lit = |app: &App| {
            [
                Destination::Chats,
                Destination::Calls,
                Destination::Updates,
                Destination::Communities,
                Destination::AllUnread,
                Destination::Starred,
                Destination::Archived,
                Destination::Locked,
                Destination::Settings,
            ]
            .into_iter()
            .filter(|destination| destination.lit(app))
            .collect::<Vec<_>>()
        };
        assert_eq!(lit(&app), [Destination::Chats]);
        app.show_archived = true;
        assert_eq!(lit(&app), [Destination::Archived]);
        app.show_archived = false;
        app.show_starred = true;
        assert_eq!(lit(&app), [Destination::Starred]);
        app.page = Page::Calls;
        assert_eq!(lit(&app), [Destination::Calls]);
        app.page = Page::Wallpaper;
        assert_eq!(lit(&app), [Destination::Settings]);
    }

    #[test]
    fn calls_and_starred_are_left_through_chats_not_toggled() {
        let (_root, mut app) = app();
        app.page = Page::Calls;
        assert!(
            Destination::Calls.actions(&app).is_empty(),
            "Calls is not a toggle"
        );
        assert!(matches!(
            Destination::Chats.actions(&app).as_slice(),
            [Action::Open(Page::Chats)]
        ));
        assert!(matches!(
            Destination::Starred.actions(&app).as_slice(),
            [Action::Open(Page::Chats), Action::ToggleStarred]
        ));
        app.page = Page::Chats;
        app.show_starred = true;
        assert!(Destination::Starred.actions(&app).is_empty());
        assert!(matches!(
            Destination::Chats.actions(&app).as_slice(),
            [Action::ToggleStarred]
        ));
    }

    /// Every account's unread chats are offered once a second account is
    /// linked, lit alone while shown, and left through any other
    /// destination but Settings.
    #[test]
    fn every_accounts_unread_needs_a_second_account() {
        let (root, mut app) = app();
        assert!(!Destination::AllUnread.offered(&app));
        let mut second = crate::account::Account::detached(
            &crate::paths::AppDirs::under(root.path()),
            crate::model::AccountId::parse("2").unwrap(),
            crate::settings::AccountSettings::default(),
        )
        .unwrap()
        .0;
        second.link = crate::backend::LinkStatus::Connected;
        app.accounts[0].link = crate::backend::LinkStatus::Connected;
        app.accounts.push(second);
        assert!(Destination::AllUnread.offered(&app));
        assert!(matches!(
            Destination::AllUnread.actions(&app).as_slice(),
            [Action::ShowAllUnread(true)]
        ));
        app.show_all_unread = true;
        assert!(Destination::AllUnread.lit(&app));
        assert!(!Destination::Chats.lit(&app));
        assert!(Destination::AllUnread.actions(&app).is_empty());
        assert!(matches!(
            Destination::Chats.actions(&app).as_slice(),
            [Action::ShowAllUnread(false)]
        ));
        assert!(matches!(
            Destination::Calls.actions(&app).as_slice(),
            [Action::ShowAllUnread(false), Action::Open(Page::Calls)]
        ));
        assert!(matches!(
            Destination::Settings.actions(&app).as_slice(),
            [Action::ToggleSettings]
        ));
    }

    /// Archived opens the archive in the list column, bringing a hidden
    /// list back, and Chats leaves it; it is offered only while chats are
    /// archived.
    #[test]
    fn archived_opens_in_the_list_and_chats_leaves_it() {
        let (_root, mut app) = app();
        assert!(!Destination::Archived.offered(&app));
        assert!(!Destination::Locked.offered(&app));
        let mut chat = crate::model::Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        chat.archived = true;
        chat.last_activity = 1;
        app.chats.push(chat);
        assert!(Destination::Archived.offered(&app));
        assert!(matches!(
            Destination::Archived.actions(&app).as_slice(),
            [Action::ShowArchived(true)]
        ));
        app.show_archived = true;
        assert!(Destination::Archived.actions(&app).is_empty());
        assert!(matches!(
            Destination::Chats.actions(&app).as_slice(),
            [Action::ShowArchived(false)]
        ));
    }

    #[test]
    fn a_click_id_names_one_destination_and_only_that_one() {
        let all: Vec<_> = Destination::TOP
            .into_iter()
            .chain(Destination::BOTTOM)
            .collect();
        assert_eq!(all.len(), 9);
        for destination in &all {
            assert_eq!(Destination::from_id(destination.id()), Some(*destination));
        }
        let mut ids: Vec<_> = all.iter().map(|d| d.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 9, "every destination has its own id");
        assert_eq!(Destination::from_id(200), None);
    }

    #[test]
    fn the_bottom_group_offers_only_what_exists_in_the_rails_order() {
        let (_root, mut app) = app();
        let offered = |app: &App| {
            Destination::BOTTOM
                .into_iter()
                .filter(|d| d.offered(app))
                .collect::<Vec<_>>()
        };
        assert_eq!(offered(&app), [Destination::Starred, Destination::Settings]);
        let mut chat = crate::model::Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        chat.archived = true;
        chat.last_activity = 1;
        app.chats.push(chat);
        assert_eq!(
            offered(&app),
            [
                Destination::Starred,
                Destination::Archived,
                Destination::Settings
            ]
        );
    }

    #[test]
    fn appkit_draws_only_when_it_exists_and_nothing_covers_it() {
        assert!(native_live(true, true, false, false));
        assert!(!native_live(false, true, false, false), "headless");
        assert!(!native_live(true, false, false, false), "not created yet");
        assert!(!native_live(true, true, true, false), "a popup is open");
        assert!(!native_live(true, true, false, true), "a dialog is open");
    }

    #[test]
    fn a_screen_reader_hears_the_name_then_the_count() {
        assert_eq!(spoken("Archived", 0), "Archived");
        assert_eq!(spoken("Archived", 3), "Archived, 3");
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(99), "99");
        assert_eq!(badge_text(100), "99+");
    }

    #[test]
    fn the_rail_needs_the_height_it_always_did() {
        // Four top plates, three gaps, then the foot: a gap, each bottom
        // plate and its gap, the avatar and a gap.
        assert_eq!(
            minimum_height(4, 0),
            4.0 * 36.0 + 3.0 * 8.0 + 8.0 + 32.0 + 8.0
        );
        assert_eq!(
            minimum_height(4, 5) - minimum_height(4, 0),
            5.0 * (PLATE + GAP)
        );
    }

    #[test]
    fn a_wide_count_moves_left_and_stays_inside_the_rail() {
        let icon = Rect::from_center_size(egui::pos2(26.0, 26.0), Vec2::splat(ICON));
        let max_right = WIDTH - BADGE_MARGIN;
        let (pill, outer) = badge_geometry(5.0, icon, max_right);
        assert_eq!(pill.height(), widgets::ICON_BADGE_HEIGHT);
        assert!(pill.width() >= pill.height());
        assert_eq!(outer, pill.expand(widgets::ICON_BADGE_RING));
        assert!(outer.right() <= max_right);
        let (wide, outer) = badge_geometry(16.0, icon, max_right);
        assert!(wide.width() > pill.width());
        assert!(outer.right() <= max_right, "inside the rail however wide");
        // A narrow count sits on the icon's corner.
        assert_eq!(pill.center().y, icon.top() - 1.0);
    }

    #[test]
    fn a_ring_is_only_painted_where_it_is_opaque_and_not_doubled() {
        let solid = Color32::from_rgb(10, 20, 30);
        assert_eq!(ring(solid, false), [10, 20, 30, 255]);
        assert_eq!(ring(solid, true), [0; 4]);
        assert_eq!(
            ring(Color32::from_rgba_unmultiplied(10, 20, 30, 90), false)[3],
            0
        );
    }

    #[test]
    fn the_native_colours_follow_the_palette() {
        for palette in [Palette::light(), Palette::dark()] {
            let style = native_style(&palette);
            assert_eq!(style.text, palette.text.to_srgba_unmultiplied());
            assert_eq!(style.secondary, palette.secondary.to_srgba_unmultiplied());
            assert_eq!(style.vibrant, u8::from(palette.vibrant()));
        }
    }
}
