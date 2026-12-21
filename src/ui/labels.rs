//! Label chips, the label menu, and the label manager.
//!
//! Labels are local to this computer: a name, a colour, and the chats that
//! wear them. They are not WhatsApp Business labels or WhatsApp lists, and
//! nothing here reaches the phone or the protocol.

use fs_whats_core::labels::Action as Edit;
use std::borrow::Cow;

use crate::app::App;
use crate::i18n::{Locale, gettext, pgettext};
use crate::macos::label_manager;
use crate::macos::labels as native;
use crate::model::{Action, Chat, Dialog};
use crate::theme::{self, Palette};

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

/// Reads a `#rrggbb` colour, falling back to the theme accent.
pub fn color_of(palette: &Palette, hex: &str) -> [u8; 4] {
    let digits = hex.trim_start_matches('#');
    if digits.len() != 6 || !digits.is_ascii() {
        return palette.accent.to_srgba_unmultiplied();
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    match (channel(0), channel(2), channel(4)) {
        (Some(red), Some(green), Some(blue)) => [red, green, blue, 255],
        _ => palette.accent.to_srgba_unmultiplied(),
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
pub(super) fn active_label(app: &App) -> Option<&str> {
    if app.show_archived || app.locked_folder_open() {
        return None;
    }
    app.label_filter.as_deref()
}

/// The colours AppKit's view paints chips with: what `unread_chip` uses.
pub(super) fn native_style(palette: &Palette) -> native::Style {
    let (hover, edge) = if palette.vibrant() {
        (
            palette.tint(theme::TINT_HOVER),
            palette.tint(theme::TINT_SELECTED + theme::TINT_HOVER),
        )
    } else {
        (palette.surface, palette.surface_active)
    };
    native::Style {
        text: palette.text.to_srgba_unmultiplied(),
        secondary: palette.secondary.to_srgba_unmultiplied(),
        accent: palette.accent.to_srgba_unmultiplied(),
        selected_fill: palette.accent.gamma_multiply(0.18).to_srgba_unmultiplied(),
        hover_fill: hover.to_srgba_unmultiplied(),
        edge: edge.to_srgba_unmultiplied(),
    }
}

pub(super) fn select(app: &mut App, id: String) {
    if app.labels.iter().any(|label| label.id == id) {
        let selected = active_label(app) == Some(id.as_str());
        app.actions
            .push(Action::SelectLabel((!selected).then_some(id)));
    }
}

/// What AppKit's chips, chat menu and colour panel sent since the last frame,
/// applied as the egui chips and menu rows apply their own clicks.
pub fn apply_native(app: &mut App) {
    for click in native::take_clicks() {
        match click {
            native::Click::Chip(id) => select(app, id),
            native::Click::Filter(id) => super::chats::apply_native_filter(app, &id),
            native::Click::Manage => app.actions.push(Action::ShowDialog(Dialog::Labels)),
        }
    }
    if let Some((chat, choice)) = native::take_choice(&app.core.id) {
        match choice {
            native::LabelMenuChoice::Toggle { label } => {
                toggle_label(app, chat, &label);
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

/// Re-read membership on selection so concurrent changes to other labels survive.
pub(super) fn toggle_label(app: &mut App, chat: String, label: &str) {
    if let Some(row) = app.chat(&chat)
        && app.labels.iter().any(|item| item.id == label)
    {
        let labels = toggled(&row.labels, label);
        queue(app, Edit::Assign { chat, labels });
    }
}

/// Whether the chat's labels can open as AppKit's menu.
pub fn native_menu_available(app: &App) -> bool {
    app.window_attached && native::ready(native::Row::Labels)
}

pub(super) fn menu_items(app: &App, chat: &Chat) -> Vec<native::LabelMenuItem> {
    app.labels
        .iter()
        .map(|label| native::LabelMenuItem {
            id: label.id.clone(),
            name: label.name.clone(),
            rgba: u32::from_be_bytes(color_of(&app.palette, &label.color_hex)),
            worn: app.chat_wears(chat, &label.id),
        })
        .collect()
}

/// Direct access from the label chips in the conversation header.
pub fn open_native_menu(app: &App, chat: &Chat) {
    let labels = menu_items(app, chat);
    native::open_menu(
        &app.core.id,
        &chat.id,
        labels,
        gettext(app.locale, "New label…").into_owned(),
        gettext(app.locale, "Manage labels…").into_owned(),
    );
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
        assert_eq!(color_of(&palette, "#22c55e"), [34, 197, 94, 255]);
        assert_eq!(color_of(&palette, "22c55e"), [34, 197, 94, 255]);
        assert_eq!(
            color_of(&palette, "green"),
            palette.accent.to_srgba_unmultiplied()
        );
        assert_eq!(
            color_of(&palette, "#12345"),
            palette.accent.to_srgba_unmultiplied()
        );
    }

    #[test]
    fn every_preset_colour_has_a_name() {
        for hex in PRESET_COLORS {
            assert_ne!(color_name(Locale::English, hex), "Colour", "{hex}");
        }
    }
}
