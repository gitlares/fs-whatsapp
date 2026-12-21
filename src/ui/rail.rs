//! The navigation rail on the left of the chat list, as WhatsApp's desktop
//! clients have it: Chats, Calls, Updates and Communities at the top;
//! Starred, Archived and Locked chats (while there are any), Settings and our
//! own avatar (the account switcher) at the bottom.

use crate::app::App;
use crate::i18n::gettext;
use crate::macos::rail as native;
use crate::model::{Action, Page};
use crate::theme::{self, Icon, Palette};

use super::focus::Stop;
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
pub(super) const GAP: f32 = 8.0;
/// The least room between a destination's count and the rail's right edge.
const BADGE_MARGIN: f32 = 2.0;
/// The left margin of the chat list's and the conversation's headers.
const HEADER_MARGIN: f32 = 14.0;

#[cfg(test)]
pub(crate) use super::{badge_rect_id, destination_id, rect_id};

/// How far the macOS traffic lights reach past the rail: what a header
/// beside the rail leaves free at its left. Zero elsewhere and in full
/// screen.
pub fn lights_overhang(inset: f32) -> f32 {
    lights_past(inset, WIDTH)
}

/// How far the macOS traffic lights reach into a header that starts `left`
/// points from the window's edge, past the header's own margin. Their
/// footprint already ends AppKit's gap after the zoom button, so the margin
/// is not added to it.
pub(crate) fn lights_past(inset: f32, left: f32) -> f32 {
    (inset - left - HEADER_MARGIN).max(0.0)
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

/// Only the window owns the shared focus order. The native item snapshot
/// determines layout, pointer hit targets, and the keyboard slots.
pub(super) fn minimum(app: &App) -> f32 {
    let count = Destination::BOTTOM
        .into_iter()
        .filter(|d| d.offered(app))
        .count();
    minimum_height(Destination::TOP.len(), count)
}

fn enabled(popup: bool, dialog: bool) -> bool {
    !popup && !dialog
}

pub(super) fn show(
    app: &mut App,
    content: [f32; 4],
    clip: [f32; 4],
    popup: bool,
    mut slot: impl FnMut(&mut App, [f32; 4], Stop, &native::Item) -> (bool, bool),
) {
    let palette = app.palette;
    let active = enabled(popup, app.dialog.is_some() || app.call_screen_up());
    for id in native::take_clicks().into_iter().filter(|_| active) {
        match id {
            native::AVATAR_ID => app.account_menu = true,
            native::WHEEL_NEXT | native::WHEEL_BACK
                if app.has_several_accounts() && !app.scroll_route.busy() =>
            {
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
    let bottom: Vec<Destination> = Destination::BOTTOM
        .into_iter()
        .filter(|destination| destination.offered(app))
        .collect();
    let [x, top, width, height] = content;
    let mut items = Vec::with_capacity(Destination::TOP.len() + bottom.len() + 1);
    let mut y = top;
    for destination in Destination::TOP.into_iter().chain(bottom.iter().copied()) {
        if bottom.first() == Some(&destination) {
            y = top + height - foot_height(bottom.len()) + GAP;
        }
        let plate = [x + (width - PLATE) / 2.0, y, PLATE, PLATE];
        y += PLATE + GAP;
        let (mut item, stop) = destination_item(app, destination, plate, x + width - BADGE_MARGIN);
        let (focus, clicked) = slot(app, plate, stop, &item);
        item.focus = focus;
        items.push(item);
        if active && clicked {
            let actions = destination.actions(app);
            app.actions.extend(actions);
        }
    }
    let plate = [
        x + (width - AVATAR) / 2.0,
        top + height - GAP - AVATAR,
        AVATAR,
        AVATAR,
    ];
    let mut profile = avatar_item(app, plate);
    let (focus, clicked) = slot(app, plate, Stop::Profile, &profile);
    profile.focus = focus;
    items.push(profile);
    if app.window_attached {
        super::accounts::update(app, plate, active && clicked);
        native::submit(native::Frame {
            rect: clip,
            disabled: !active,
            items,
            style: native_style(&palette),
        });
    }
}

fn avatar_item(app: &mut App, plate: [f32; 4]) -> native::Item {
    let palette = app.palette;
    let me = app.me.clone().unwrap_or_default();
    let name = app
        .me_name
        .clone()
        .unwrap_or_else(|| gettext(app.locale, "You").into_owned());
    let picture = app.avatar(&me);
    let label = gettext(app.locale, "Switch account");
    let elsewhere = app.unread_chat_count_elsewhere();
    let tooltip = match (&app.me_about, app.has_several_accounts()) {
        (_, true) => app.account().display_label(app.locale),
        (Some(about), false) => format!("{name}\n{about}"),
        (None, false) => name.clone(),
    };
    let (initials, glyph): (String, &'static [u8]) = match widgets::placeholder(&name, &me) {
        widgets::Placeholder::Initials(initials) => (initials, &[]),
        widgets::Placeholder::Icon(icon) => (String::new(), icon.bytes()),
    };
    let facts = native::Avatar {
        picture: picture
            .as_deref()
            .and_then(|path| path.to_str())
            .map(str::to_owned),
        initials,
        fill: palette
            .avatar(crate::util::hue(&me))
            .to_srgba_unmultiplied(),
        ring: palette.panel.to_srgba_unmultiplied(),
        dot: elsewhere > 0,
    };
    native::Item {
        id: native::AVATAR_ID,
        lit: false,
        focus: false,
        plate: crate::macos::pack(plate),
        badge: None,
        tooltip,
        access: label.into_owned(),
        icon: glyph,
        avatar: Some(facts),
    }
}

fn destination_item(
    app: &App,
    destination: Destination,
    plate: [f32; 4],
    edge: f32,
) -> (native::Item, Stop) {
    let palette = app.palette;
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
    let access = spoken(&label, badge);
    let badge = (badge > 0).then(|| {
        let text = badge_text(badge);
        // Reserve one tabular digit per character, including the plus in 99+.
        let (pill, outer) = badge_geometry(6.0 * text.len() as f32, plate, edge);
        native::Badge {
            text,
            pill: crate::macos::pack(pill),
            outer: crate::macos::pack(outer),
            ring_rest: ring(palette.rail().to_srgba_unmultiplied(), false),
            ring_hover: ring(
                palette.surface_hover.to_srgba_unmultiplied(),
                palette.vibrant(),
            ),
            ring_lit: ring(
                palette.surface_active.to_srgba_unmultiplied(),
                palette.vibrant(),
            ),
        }
    });
    (
        native::Item {
            id: destination.id(),
            lit,
            focus: false,
            plate: crate::macos::pack(plate),
            badge,
            tooltip: label,
            access,
            icon: icon.bytes(),
            avatar: None,
        },
        stop,
    )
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

/// Anchor the count over the icon's corner and keep the outer ring in the rail.
fn badge_geometry(text_width: f32, plate: [f32; 4], max_right: f32) -> ([f32; 4], [f32; 4]) {
    let [x, y, w, h] = plate;
    let height = widgets::ICON_BADGE_HEIGHT;
    let ring = widgets::ICON_BADGE_RING;
    let width = (text_width + 8.0).max(height);
    let left = (x + (w + ICON - width) / 2.0).min(max_right - ring - width);
    let top = y + (h - ICON - height) / 2.0 - 1.0;
    (
        [left, top, width, height],
        [
            left - ring,
            top - ring,
            width + 2.0 * ring,
            height + 2.0 * ring,
        ],
    )
}

/// The ring colour over `behind`, none (zero alpha) where that colour cannot
/// be painted twice: a translucent one, or a plate tint over vibrancy.
fn ring(behind: [u8; 4], vibrant_plate: bool) -> [u8; 4] {
    if behind[3] == 255 && !vibrant_plate {
        behind
    } else {
        [0; 4]
    }
}

/// The colours AppKit's view paints with: what `highlight_card` and the
/// icons use.
fn native_style(palette: &Palette) -> native::Style {
    let (selected, hover) = if palette.vibrant() {
        (
            palette.tint(theme::TINT_SELECTED),
            palette.tint(theme::TINT_HOVER),
        )
    } else {
        (palette.surface_active, palette.surface_hover)
    };
    native::Style {
        text: palette.text.to_srgba_unmultiplied(),
        secondary: palette.secondary.to_srgba_unmultiplied(),
        accent: palette.accent.to_srgba_unmultiplied(),
        on_accent: palette.on_accent.to_srgba_unmultiplied(),
        selected_fill: selected.to_srgba_unmultiplied(),
        hover_fill: hover.to_srgba_unmultiplied(),
        selected_edge: palette
            .raised_edge(palette.surface_active)
            .to_srgba_unmultiplied(),
        hover_edge: palette
            .raised_edge(palette.surface_hover)
            .to_srgba_unmultiplied(),
        shadow: palette
            .bubble_shadow()
            .color
            .gamma_multiply(0.6)
            .to_srgba_unmultiplied(),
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
    fn panels_disable_the_native_rail() {
        assert!(enabled(false, false));
        assert!(!enabled(true, false));
        assert!(!enabled(false, true));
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
        let plate = [8.0, 8.0, PLATE, PLATE];
        let max_right = WIDTH - BADGE_MARGIN;
        let (pill, outer) = badge_geometry(5.0, plate, max_right);
        assert_eq!(pill[3], widgets::ICON_BADGE_HEIGHT);
        assert!(pill[2] >= pill[3]);
        assert_eq!(outer[2], pill[2] + 2.0 * widgets::ICON_BADGE_RING);
        assert!(outer[0] + outer[2] <= max_right);
        let (wide, outer) = badge_geometry(16.0, plate, max_right);
        assert!(wide[2] > pill[2]);
        assert!(outer[0] + outer[2] <= max_right);
        assert_eq!(pill[1] + pill[3] / 2.0, 26.0 - ICON / 2.0 - 1.0);
    }

    #[test]
    fn a_ring_is_only_painted_where_it_is_opaque_and_not_doubled() {
        let solid = [10, 20, 30, 255];
        assert_eq!(ring(solid, false), [10, 20, 30, 255]);
        assert_eq!(ring(solid, true), [0; 4]);
        assert_eq!(ring([10, 20, 30, 90], false)[3], 0);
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
