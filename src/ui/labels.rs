//! Label chips, the label menu, and the label manager.
//!
//! Labels are local to this computer: a name, a colour, and the chats that
//! wear them. They are not WhatsApp Business labels or WhatsApp lists, and
//! nothing here reaches the phone or the protocol.

use fs_whats_core::labels::Action as Edit;
use std::borrow::Cow;

use egui::{Color32, Rect, Sense, pos2, vec2};

use crate::app::App;
use crate::i18n::{Locale, gettext, pgettext};
use crate::macos::label_manager;
use crate::macos::labels as native;
use crate::model::{Action, Chat, Dialog};
use crate::theme::{self, Icon, Palette};

use super::focus::{Stop, TabStop};
use super::widgets;

fn queue(app: &mut App, action: Edit) {
    let account = app.core.id.clone();
    app.actions.push(Action::Labels { account, action });
}

/// Colours offered when a label is made or edited: the ones Finder offers its
/// tags, as the system draws them in the light appearance. Anything else comes
/// from the system colour panel, and labels made before keep their colours.
pub const PRESET_COLORS: [&str; 7] = [
    "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#007aff", "#af52de", "#8e8e93",
];

/// A chip's height and the row spacing under it: the native view's height.
pub(super) const CHIP_ROW_HEIGHT: f32 = 34.0;

/// Stable label-chip id used by interaction tests.
pub fn chip_id(label: &str) -> egui::Id {
    egui::Id::unique(("label-chip", label))
}

/// Stable id for the label chip row, used by interaction tests.
pub fn chip_row_id() -> egui::Id {
    egui::Id::unique("label-chip-row")
}

/// Reads a `#rrggbb` colour, falling back to the theme accent.
pub fn color_of(palette: &Palette, hex: &str) -> Color32 {
    let digits = hex.trim_start_matches('#');
    if digits.len() != 6 {
        return palette.accent;
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    match (channel(0), channel(2), channel(4)) {
        (Some(red), Some(green), Some(blue)) => Color32::from_rgb(red, green, blue),
        _ => palette.accent,
    }
}

/// The spoken name of a preset colour, for screen readers.
pub(crate) fn color_name(locale: Locale, hex: &str) -> Cow<'static, str> {
    match hex {
        "#ff3b30" => pgettext(locale, "label colour", "Red"),
        "#ff9500" => pgettext(locale, "label colour", "Orange"),
        "#ffcc00" => pgettext(locale, "label colour", "Yellow"),
        "#34c759" => pgettext(locale, "label colour", "Green"),
        "#007aff" => pgettext(locale, "label colour", "Blue"),
        "#af52de" => pgettext(locale, "label colour", "Purple"),
        "#8e8e93" => pgettext(locale, "label colour", "Grey"),
        _ => pgettext(locale, "label colour", "Colour"),
    }
}

/// The label the chip rows show as chosen. Chips read as unchosen in the
/// archive and the locked folder, which the label filter does not reach.
fn active_label(app: &App) -> Option<&str> {
    if app.show_archived || app.locked_folder_open() {
        return None;
    }
    app.label_filter.as_deref()
}

/// Whether AppKit's view draws the chips now, not egui: it exists, and no
/// popup or dialog of egui's would be covered by it.
pub(super) fn native_live(ctx: &egui::Context, app: &App, row: native::Row) -> bool {
    native::hosted(ctx)
        && native::ready(row)
        && !egui::Popup::is_any_open(ctx)
        && app.dialog.is_none()
        && !app.call_screen_up()
}

/// The colours AppKit's view paints chips with: what `unread_chip` uses.
pub(super) fn native_style(palette: &Palette) -> native::Style {
    let rgba = |color: Color32| color.to_srgba_unmultiplied();
    let (hover, edge) = if palette.vibrant() {
        (
            palette.tint(theme::TINT_HOVER),
            palette.tint(theme::TINT_SELECTED + theme::TINT_HOVER),
        )
    } else {
        (palette.surface, palette.surface_active)
    };
    native::Style {
        text: rgba(palette.text),
        secondary: rgba(palette.secondary),
        accent: rgba(palette.accent),
        selected_fill: rgba(palette.accent.gamma_multiply(0.18)),
        hover_fill: rgba(hover),
        edge: rgba(edge),
    }
}

/// A row of label chips under the built-in ones, once there is a label.
///
/// The row has no All chip of its own: a label is one more choice beside the
/// built-in chips, so picking it lets go of them, picking one of them lets go
/// of it, and All above shows every chat again.
pub fn chip_row(app: &mut App, ui: &mut egui::Ui, palette: &Palette) {
    // The row appears with the labels, not before them.
    if app.labels.is_empty() {
        return;
    }
    let hosted = native::hosted(ui.ctx());
    let live = native_live(ui.ctx(), app, native::Row::Labels);
    let mut items: Vec<native::Item> = Vec::new();
    ui.add_space(2.0);
    let row = widgets::chip_scroll_row(ui, "label-chips", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
            label_chips(app, ui, palette, live, &mut items);
            ui.add_space(4.0);
        });
    });
    let hidden = row.content_size.x - row.state.clamped_offset().x - row.inner_rect.width();
    let scrolls_on = hidden > 0.5;
    if scrolls_on && !live {
        widgets::fade_right(ui, row.inner_rect, super::chats::CHIP_FADE, palette.panel);
    }
    if hosted {
        // The scroll area's rectangle can run on down the column: the view
        // covers the chips' own height only.
        let mut view = row.inner_rect;
        view.max.y = view.max.y.min(view.min.y + CHIP_ROW_HEIGHT);
        native::submit(native::Frame {
            row: native::Row::Labels,
            rect: view,
            hidden: !live,
            fade: scrolls_on.then_some(super::chats::CHIP_FADE),
            fade_left: (row.state.clamped_offset().x > 0.5).then_some(super::chats::CHIP_FADE),
            items,
            style: native_style(palette),
        });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(chip_row_id(), row.inner_rect));
}

fn label_chips(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    live: bool,
    items: &mut Vec<native::Item>,
) {
    let hosted = native::hosted(ui.ctx());
    let active = active_label(app);
    let rows = fs_whats_core::labels::unread_rows(&app.core);
    let mut pick: Option<Option<String>> = None;
    for (index, row) in rows.into_iter().enumerate() {
        let (id, name, count) = (row.id, row.name, row.chats);
        let color = color_of(palette, row.color_hex);
        let selected = active == Some(id);
        let chip = widgets::unread_chip_painting(
            ui,
            app.locale,
            palette,
            Some(color),
            name,
            count,
            selected,
            !live,
        )
        .tab_stop(Stop::Label(u8::try_from(index).unwrap_or(u8::MAX)));
        ui.ctx()
            .data_mut(|data| data.insert_temp(chip_id(id), chip.rect));
        if hosted {
            items.push(native::Item {
                id: id.to_owned(),
                manage: false,
                selected,
                focus: chip.has_focus(),
                rect: native::pack(chip.rect),
                dot: Some(color.to_srgba_unmultiplied()),
                name: name.to_owned(),
                count: if count > 0 {
                    count.to_string()
                } else {
                    String::new()
                },
                tooltip: String::new(),
                access: widgets::unread_chats_label(app.locale, name, count),
                icon: &[],
            });
        }
        if chip.clicked() {
            // A second click on the active chip returns to every chat, the
            // way the other chips behave.
            pick = Some((!selected).then(|| id.to_owned()));
        }
    }
    let locale = app.locale;
    let manage = gettext(locale, "Manage labels");
    // AppKit draws the plus; egui keeps its room, focus and name.
    let ink = |color: Color32| if live { Color32::TRANSPARENT } else { color };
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
            rect: native::pack(button.rect),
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
    if let Some(label) = pick {
        app.actions.push(Action::SelectLabel(label));
    }
}

/// What AppKit's chips, chat menu and colour panel sent since the last frame,
/// applied as the egui chips and menu rows apply their own clicks.
pub fn apply_native(app: &mut App) {
    for click in native::take_clicks() {
        match click {
            native::Click::Chip(id) => {
                if app.labels.iter().any(|label| label.id == id) {
                    let selected = active_label(app) == Some(id.as_str());
                    app.actions
                        .push(Action::SelectLabel((!selected).then_some(id)));
                }
            }
            native::Click::Filter(id) => super::chats::apply_native_filter(app, &id),
            native::Click::Manage => app.actions.push(Action::ShowDialog(Dialog::Labels)),
        }
    }
    if let Some((chat, choice)) = native::take_choice(&app.core.id) {
        match choice {
            native::LabelMenuChoice::Toggle { label } => {
                if let Some(row) = app.chat(&chat)
                    && app.labels.iter().any(|item| item.id == label)
                {
                    let labels = toggled(&row.labels, &label);
                    queue(app, Edit::Assign { chat, labels });
                }
            }
            native::LabelMenuChoice::New | native::LabelMenuChoice::Manage => {
                app.actions.push(Action::ShowDialog(Dialog::Labels));
            }
        }
    }
    for event in label_manager::take_events(&app.core.id) {
        match event {
            label_manager::Event::Create { name, hex } => {
                app.label_color = format!("#{hex}");
                queue(
                    app,
                    Edit::Create {
                        name,
                        color_hex: format!("#{hex}"),
                    },
                );
            }
            label_manager::Event::Update { id, name, hex } => {
                if app.labels.iter().any(|label| label.id == id) {
                    queue(
                        app,
                        Edit::Update {
                            id,
                            name,
                            color_hex: format!("#{hex}"),
                        },
                    );
                }
            }
            label_manager::Event::Delete(id) => queue(app, Edit::Delete(id)),
            label_manager::Event::Close => {
                if matches!(app.dialog, Some(Dialog::Labels)) {
                    app.actions.push(Action::CloseDialog);
                }
            }
        }
    }
}

/// The labels a chat wears after one is switched on or off.
fn toggled(worn: &[String], label: &str) -> Vec<String> {
    let mut next: Vec<String> = worn.to_vec();
    if worn.iter().any(|id| id == label) {
        next.retain(|id| id != label);
    } else {
        next.push(label.to_owned());
    }
    next
}

/// The labels a chat wears, as a submenu of the chat's context menu. In a
/// live window the row opens AppKit's own menu at the pointer: each label with
/// its colour dot, a check on the ones the chat wears, and New label.
pub fn chat_menu(app: &mut App, ui: &mut fastframe_ui::MenuUi<'_>, chat: &Chat) {
    let locale = app.locale;
    if native_menu_available(ui.ui().ctx()) {
        let title = gettext(locale, "Labels…");
        if super::menu::item(ui, Some(Icon::Tag), &title) {
            open_native_menu(app, chat);
        }
        return;
    }
    legacy_menu(app, ui, chat);
}

/// Whether the chat's labels can open as AppKit's menu.
pub fn native_menu_available(ctx: &egui::Context) -> bool {
    native::hosted(ctx) && native::ready(native::Row::Labels)
}

/// Pops AppKit's labels menu for `chat` at the pointer.
pub fn open_native_menu(app: &App, chat: &Chat) {
    let labels = app
        .labels
        .iter()
        .map(|label| native::LabelMenuItem {
            id: label.id.clone(),
            name: label.name.clone(),
            rgba: u32::from_be_bytes(
                color_of(&app.palette, &label.color_hex).to_srgba_unmultiplied(),
            ),
            worn: app.chat_wears(chat, &label.id),
        })
        .collect();
    native::open_menu(
        &app.core.id,
        &chat.id,
        labels,
        gettext(app.locale, "New label…").into_owned(),
        gettext(app.locale, "Manage labels…").into_owned(),
    );
}

/// egui's own submenu, for windows that cannot host AppKit's.
fn legacy_menu(app: &mut App, ui: &mut fastframe_ui::MenuUi<'_>, chat: &Chat) {
    let locale = app.locale;
    let manage = gettext(locale, "Manage labels…");
    super::menu::submenu(ui, Icon::Tag, &gettext(locale, "Labels"), |ui| {
        let labels: Vec<(String, String, bool)> = app
            .labels
            .iter()
            .map(|label| {
                (
                    label.id.clone(),
                    label.name.clone(),
                    app.chat_wears(chat, &label.id),
                )
            })
            .collect();
        for (id, name, worn) in labels {
            let icon = if worn { Some(Icon::Check) } else { None };
            if super::menu::item(ui, icon, &name) {
                queue(
                    app,
                    Edit::Assign {
                        chat: chat.id.clone(),
                        labels: toggled(&chat.labels, &id),
                    },
                );
            }
        }
        if !app.labels.is_empty() {
            ui.separator();
        }
        if super::menu::item(ui, Some(Icon::Pencil), &manage) {
            app.actions.push(Action::ShowDialog(Dialog::Labels));
        }
    });
}

/// The header's status line after `subtitle`: the chat's labels as a colour dot
/// and a name each, two at most and then "+N". Returns the line's rectangle and
/// the labels' own, which the header makes one button.
pub fn header_line(
    ui: &mut egui::Ui,
    palette: &Palette,
    font: egui::FontId,
    subtitle: &str,
    color: Color32,
    dots: &[(String, Color32)],
    max_width: f32,
) -> (Rect, Rect) {
    // One allocation of the status line's own height, so the name above it
    // and the glass around both keep the places they have without labels.
    const GAP: f32 = 8.0;
    const DOT: f32 = 12.0;
    let ink = palette.secondary;
    let mut height: f32 = 0.0;
    let mut x = 0.0;
    let mut pieces = Vec::new();
    if !subtitle.is_empty() {
        let line = widgets::line(ui, subtitle, font.clone(), color, max_width, 1);
        height = height.max(line.size().y);
        x += line.size().x;
        pieces.push((0.0, line, None));
    }
    let first = x;
    let shown = dots.len().min(2);
    for (name, dot) in &dots[..shown] {
        if x > 0.0 {
            x += GAP;
        }
        let room = (max_width - x - DOT).clamp(24.0, 110.0);
        let line = widgets::line(ui, name, font.clone(), ink, room, 1);
        height = height.max(line.size().y);
        pieces.push((x, line, Some(*dot)));
        x += DOT + pieces.last().map_or(0.0, |piece| piece.1.size().x);
    }
    if dots.len() > shown {
        if x > 0.0 {
            x += GAP;
        }
        let line = widgets::line(ui, &format!("+{}", dots.len() - shown), font, ink, 40.0, 1);
        height = height.max(line.size().y);
        let width = line.size().x;
        pieces.push((x, line, None));
        x += width;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(x, height), Sense::hover());
    let mut labels = Rect::NOTHING;
    for (at, line, dot) in &pieces {
        let origin = pos2(rect.left() + at, rect.top());
        match dot {
            Some(dot) => {
                let center = pos2(origin.x + 4.0, rect.center().y);
                ui.painter().circle_filled(center, 4.0, *dot);
                line.paint(ui, pos2(origin.x + DOT, origin.y), ink);
            }
            None => line.paint(
                ui,
                origin,
                if *at == 0.0 && !subtitle.is_empty() {
                    color
                } else {
                    ink
                },
            ),
        }
    }
    if x > first {
        let start = if subtitle.is_empty() {
            0.0
        } else {
            first + GAP
        };
        labels = Rect::from_min_max(pos2(rect.left() + start, rect.top()), rect.right_bottom());
    }
    (rect, labels)
}

/// Stable id of the header's labels button.
pub fn header_labels_id(chat: &str) -> egui::Id {
    egui::Id::unique(("header-labels", chat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::model::Label;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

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
        let palette = app.palette;
        let mut output = ctx.run_ui(input, |ui| {
            chip_row(app, ui, &palette);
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
    fn label_menu_toggles_only_live_labels_on_the_requested_chat() {
        use native::LabelMenuChoice;
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = vec![label("work", "Work"), label("home", "Home")];
        let mut chat = Chat::new("chat".into(), "Sample".into());
        chat.labels = vec!["work".into()];
        app.chats = vec![chat];
        let account = app.core.id.clone();
        let mut choose = |chat: &str, choice| {
            let token = native::begin_menu(&account, chat);
            native::finish_menu(token, Some(choice));
            apply_native(&mut app);
            app.actions.pop()
        };
        let toggle = |id: &str| LabelMenuChoice::Toggle { label: id.into() };
        let assign = |labels| {
            Some(Action::Labels {
                account: account.clone(),
                action: Edit::Assign {
                    chat: "chat".into(),
                    labels,
                },
            })
        };
        assert_eq!(choose("chat", toggle("work")), assign(vec![]));
        assert_eq!(
            choose("chat", toggle("home")),
            assign(vec!["work".into(), "home".into()])
        );
        assert_eq!(choose("chat", toggle("gone")), None);
        assert_eq!(choose("gone", toggle("work")), None);
        for choice in [LabelMenuChoice::New, LabelMenuChoice::Manage] {
            assert_eq!(
                choose("chat", choice),
                Some(Action::ShowDialog(Dialog::Labels))
            );
        }
    }

    #[test]
    fn swift_label_clicks_toggle_ignore_removed_labels_and_open_the_manager() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = vec![label("label-1", "Work")];
        crate::swift_bridge::label_row_select(Some("label-1".into()));
        apply_native(&mut app);
        assert_eq!(
            app.actions.pop(),
            Some(Action::SelectLabel(Some("label-1".into())))
        );

        app.label_filter = Some("label-1".into());
        crate::swift_bridge::label_row_select(Some("label-1".into()));
        crate::swift_bridge::label_row_select(Some("removed".into()));
        crate::swift_bridge::label_row_select(None);
        apply_native(&mut app);
        assert_eq!(
            app.actions,
            vec![
                Action::SelectLabel(None),
                Action::ShowDialog(Dialog::Labels)
            ]
        );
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

    #[test]
    fn what_the_native_sheet_sends_becomes_the_dialog_actions() {
        use crate::macos::label_manager::{Event, inject};
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.labels = vec![label("label-1", "Work")];
        app.dialog = Some(Dialog::Labels);
        inject(Event::Create {
            name: "Home".into(),
            hex: "ff3b30".into(),
        });
        inject(Event::Update {
            id: "label-1".into(),
            name: "Office".into(),
            hex: "007aff".into(),
        });
        inject(Event::Update {
            id: "gone".into(),
            name: "Ghost".into(),
            hex: "007aff".into(),
        });
        inject(Event::Delete("label-1".into()));
        inject(Event::Close);
        apply_native(&mut app);
        assert_eq!(
            app.actions,
            vec![
                Action::Labels {
                    account: app.core.id.clone(),
                    action: Edit::Create {
                        name: "Home".into(),
                        color_hex: "#ff3b30".into()
                    }
                },
                Action::Labels {
                    account: app.core.id.clone(),
                    action: Edit::Update {
                        id: "label-1".into(),
                        name: "Office".into(),
                        color_hex: "#007aff".into()
                    }
                },
                Action::Labels {
                    account: app.core.id.clone(),
                    action: Edit::Delete("label-1".into())
                },
                Action::CloseDialog
            ],
            "a label that is gone is not updated"
        );
        // Closing a sheet whose dialog already went does nothing.
        app.actions.clear();
        app.dialog = None;
        inject(Event::Close);
        apply_native(&mut app);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn the_manager_waits_for_a_window_to_host_it() {
        assert!(!crate::macos::label_manager::live());
    }

    #[test]
    fn a_colour_falls_back_when_it_is_not_hex() {
        let palette = Palette::dark();
        assert_eq!(
            color_of(&palette, "#22c55e"),
            Color32::from_rgb(34, 197, 94)
        );
        assert_eq!(color_of(&palette, "22c55e"), Color32::from_rgb(34, 197, 94));
        assert_eq!(color_of(&palette, "green"), palette.accent);
        assert_eq!(color_of(&palette, "#12345"), palette.accent);
    }

    #[test]
    fn every_preset_colour_has_a_name() {
        for hex in PRESET_COLORS {
            assert_ne!(color_name(Locale::English, hex), "Colour", "{hex}");
        }
    }
}
