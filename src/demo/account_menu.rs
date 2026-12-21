//! Headless account picker for keyboard and accessibility fixtures.
use super::*;
use crate::theme::{self, Icon};
use crate::ui::widgets;
use egui::{CornerRadius, Rect, Sense, Vec2, pos2, vec2};
/// Width of the switcher menu.
const MENU_WIDTH: f32 = 280.0;
/// Height of one account row in it.
const ROW: f32 = 48.0;
/// Avatar size in an account row.
const ROW_AVATAR: f32 = 32.0;
/// Side of the notifications button at the end of an account row.
const BELL: f32 = 28.0;

pub(crate) fn menu(app: &mut App, button: &egui::Response) {
    let palette = app.palette;
    let popup_id = button.id.with("popup");
    if app.account_menu {
        app.account_menu = false;
        egui::Popup::open_id(&button.ctx, popup_id);
    }
    let entries = entries(app);
    egui::Popup::menu(button)
        .id(popup_id)
        .width(MENU_WIDTH)
        .frame(widgets::menu_frame(&palette))
        // Rows and items close the menu themselves; the bell leaves it open,
        // so it shows what changed.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for entry in &entries {
                match account_row(app, ui, entry) {
                    Some(RowClick::Bell) => app.actions.push(Action::SetAccountNotifications(
                        entry.id.clone(),
                        entry.muted,
                    )),
                    Some(RowClick::Row) => {
                        if !entry.current {
                            app.actions.push(Action::SwitchAccount(entry.id.clone()));
                        }
                        ui.close();
                    }
                    None => {}
                }
            }
            widgets::menu_separator(ui, &palette);
            if widgets::menu_item(
                ui,
                &palette,
                Some(Icon::Plus),
                &gettext(app.locale, "Add account"),
            ) {
                app.actions.push(Action::AddAccount);
            }
        });
}

/// What was clicked in an account row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowClick {
    /// The row itself, which shows the account.
    Row,
    /// Its bell, which turns the account's notifications off or on.
    Bell,
}

/// One account in the switcher: its picture, name and number, its unread
/// chats, a check on the one on screen, and a bell that mutes its
/// notifications. The bell shows while the account is muted, or while the
/// row is pointed at or the bell has the keyboard focus.
fn account_row(app: &App, ui: &mut egui::Ui, entry: &Entry) -> Option<RowClick> {
    let palette = app.palette;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
    // Registered after the row, so it takes the clicks over it.
    let bell_rect = Rect::from_center_size(
        pos2(rect.right() - 6.0 - BELL / 2.0, rect.center().y),
        Vec2::splat(BELL),
    );
    let bell = ui.interact(bell_rect, response.id.with("bell"), Sense::click());
    #[cfg(any(test, feature = "demo"))]
    crate::ui::focus::name_button(ui.ctx(), &bell_label(app, entry), bell.id);
    theme::reveal_focus(&bell);
    bell.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            ui.is_enabled(),
            entry.muted,
            gettext(app.locale, "Mute notifications"),
        )
    });
    theme::reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            ui.is_enabled(),
            entry.current,
            row_label(app, entry),
        )
    });
    if ui.is_rect_visible(rect) {
        if response.hovered() || entry.current {
            let fill = if entry.current && !response.hovered() {
                palette.surface
            } else {
                palette.surface_hover
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        }
        let avatar = Rect::from_center_size(
            pos2(rect.left() + 8.0 + ROW_AVATAR / 2.0, rect.center().y),
            Vec2::splat(ROW_AVATAR),
        );
        widgets::paint_avatar(
            ui,
            &palette,
            avatar,
            &entry.name,
            if entry.me.is_empty() {
                entry.id.as_str()
            } else {
                &entry.me
            },
            entry.picture.as_deref(),
        );
        if entry.muted || ui.rect_contains_pointer(rect) || bell.has_focus() {
            if bell.hovered() {
                ui.painter()
                    .circle_filled(bell_rect.center(), BELL / 2.0, palette.surface_hover);
            }
            let (icon, color) = if entry.muted {
                (Icon::BellOff, palette.dim)
            } else {
                (Icon::Bell, palette.secondary)
            };
            icon.image(color, 16.0).paint_at(
                ui,
                Rect::from_center_size(bell_rect.center(), Vec2::splat(16.0)),
            );
        }
        // Room on the right for the bell, then the check or the unread count.
        let right = bell_rect.left() - 4.0;
        let mut text_right = right;
        if entry.current {
            let check =
                Rect::from_center_size(pos2(right - 8.0, rect.center().y), Vec2::splat(16.0));
            Icon::Check.image(palette.accent, 16.0).paint_at(ui, check);
            text_right -= 24.0;
        } else if entry.unread > 0 {
            let width = widgets::badge(
                ui,
                &palette,
                pos2(right - 12.0, rect.center().y),
                entry.unread,
                entry.muted,
            );
            text_right -= width.max(24.0) + 4.0;
        }
        let x = avatar.right() + 10.0;
        let max_width = (text_right - x).max(0.0);
        let name = single_line(
            ui,
            &entry.name,
            theme::semibold(13.5),
            palette.text,
            max_width,
        );
        let detail = (!entry.detail.is_empty()).then(|| {
            single_line(
                ui,
                &entry.detail,
                theme::regular(12.0),
                palette.secondary,
                max_width,
            )
        });
        let height = name.size().y + detail.as_ref().map_or(0.0, |detail| detail.size().y + 1.0);
        let mut y = rect.center().y - height / 2.0;
        let name_height = name.size().y;
        ui.painter().galley(pos2(x, y), name, palette.text);
        y += name_height + 1.0;
        if let Some(detail) = detail {
            ui.painter().galley(pos2(x, y), detail, palette.secondary);
        }
    }
    let bell_clicked = bell.clicked();
    bell.on_hover_text(bell_label(app, entry))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = response.clicked();
    if !entry.current {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if bell_clicked {
        Some(RowClick::Bell)
    } else if clicked {
        Some(RowClick::Row)
    } else {
        None
    }
}

fn single_line(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    fastframe_ui::bidi::layout_job(ui, job)
}
