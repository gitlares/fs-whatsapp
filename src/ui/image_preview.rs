//! The media viewer: a full-window photo and video view with the chat's
//! album along the bottom, in the shape WhatsApp's own viewer uses, and the
//! card a sticker is shown on by itself.

use egui::{CornerRadius, Frame, Margin, Rect, Stroke, Vec2};
use std::path::Path;

use crate::app::App;
use crate::image_preview::PreviewState;
use crate::model::{Action, MediaItem};
use crate::theme::{self, Icon};

#[cfg(any(not(feature = "swift"), test, feature = "demo"))]
mod legacy;

/// The viewer's `Modal`, the layer it is drawn on.
pub(crate) fn modal_id() -> egui::Id {
    egui::Id::unique("image-preview")
}

/// Draws the open viewer for this frame: the header, the stage with the
/// picture or clip, the album strip along the bottom, and the clicks that
/// move between items or close it.
pub fn show(app: &mut App, ctx: &egui::Context) {
    // Keep the existing modal focus boundary while AppKit owns the entire
    // media viewer. Do not run the legacy image loader or build its controls.
    #[cfg(feature = "swift")]
    if crate::macos::photo_viewer::reserve(app, ctx) {
        egui::Modal::new(modal_id())
            .frame(egui::Frame::NONE)
            .backdrop_color(egui::Color32::TRANSPARENT)
            .show(ctx, |_| {});
        #[cfg(any(test, feature = "demo"))]
        return;
    }
    #[cfg(any(not(feature = "swift"), test, feature = "demo"))]
    legacy::show(app, ctx);
}

fn viewer_title(chat_title: String, sender: Option<&str>, group: bool) -> String {
    match sender.filter(|name| !name.is_empty()) {
        Some(name) if group => format!("{name} · {chat_title}"),
        _ => chat_title,
    }
}

pub(crate) fn photo_title(app: &App, preview: &PreviewState, item: Option<&MediaItem>) -> String {
    let chat = preview.chat();
    // The chat's name is the useful title once the viewer browses an album;
    // the file name is all there is for a picture opened on its own.
    let title = app
        .chat(chat)
        .map(|known| app.chat_title(known))
        .unwrap_or_else(|| {
            preview
                .path()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .map_or_else(
                    || crate::i18n::gettext(app.locale, "Image").into_owned(),
                    str::to_owned,
                )
        });
    // Prefer the sender carried by the album item, which is available even
    // when the message is no longer loaded in memory; fall back to the live
    // conversation row, then to nothing. Our own id resolves to the localized
    // "You" label instead of relying on display_name_or's hardcoded one.
    let sender = item
        .map(|item| {
            if app.me.as_deref() == Some(item.sender.as_str()) {
                crate::i18n::gettext(app.locale, "You").into_owned()
            } else {
                app.display_name_or(&item.sender, item.sender_name.as_deref())
            }
        })
        .or_else(|| {
            app.conversations
                .get(chat)
                .and_then(|conversation| conversation.message(preview.message()))
                .map(|row| {
                    if app.me.as_deref() == Some(row.sender.as_str()) {
                        crate::i18n::gettext(app.locale, "You").into_owned()
                    } else {
                        app.display_name_or(&row.sender, row.sender_name.as_deref())
                    }
                })
        });
    viewer_title(
        title,
        sender.as_deref(),
        app.chat(chat).is_some_and(|known| known.is_group()),
    )
}

/// Height kept below a sticker for its favorite button and the card margins.
const STICKER_BUTTON_ROOM: f32 = 110.0;
/// Height kept for each line naming the sticker's pack or publisher, the gap
/// after them included.
const STICKER_LINE_ROOM: f32 = 26.0;
/// The smallest side a sticker is shrunk to on a short window.
const STICKER_MIN_SIDE: f32 = 64.0;
/// Space between the pack's lines and the favorite button.
const STICKER_LABEL_GAP: f32 = 12.0;
/// A sticker's side in the viewer, as in WhatsApp's: a card, not the window.
/// Animated frames are decoded at most 320 pixels wide, so this stays sharp.
const STICKER_VIEW_SIDE: f32 = 300.0;

/// Shows a sticker on a square card over the chat. A click on the sticker,
/// the backdrop, or Escape closes it.
pub fn show_sticker(app: &mut App, ctx: &egui::Context) {
    let Some(preview) = app.sticker_view.clone() else {
        return;
    };
    let palette = app.palette;
    let favorite = preview.favorite(&app.stickers_saved).cloned();
    // The pack's name and publisher, as WhatsApp shows them under a sticker.
    let mut labels: Vec<_> = [
        preview
            .pack_name()
            .map(|text| (text, theme::medium(14.5), palette.text)),
        preview
            .publisher()
            .map(|text| (text, theme::regular(13.0), palette.secondary)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let viewport = ctx.content_rect().size();
    // The publisher goes first, then the name, before the button would leave
    // a very short window.
    labels.truncate(sticker_lines(viewport, labels.len()));
    let side = sticker_side(viewport, labels.len());
    let card = Frame::new()
        .fill(palette.overlay)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS + 4))
        .inner_margin(Margin::same(20))
        .shadow(palette.modal_shadow());
    let response = egui::Modal::new(sticker_modal_id())
        .frame(card)
        .backdrop_color(palette.shadow)
        .show(ctx, |ui| {
            ui.set_width(side);
            ui.vertical_centered(|ui| {
                // A click on the sticker closes the card, as Escape does. It
                // only takes clicks: focusable, it would be a nameless first
                // stop, before the favorite button.
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(side), egui::Sense::CLICK);
                if let Some(message) = &preview.sound {
                    super::conversation::sound_in_step(
                        ui.ctx(),
                        sticker_modal_id().with("sound-step"),
                        preview.path(),
                        app.player.status(message).state,
                    );
                }
                paint_sticker(ui, &preview, rect, &palette);
                if let Some(message) = &preview.sound {
                    sticker_sound_badge(ui, app, message, rect);
                }
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    app.actions.push(Action::CloseStickerPreview);
                }
                ui.add_space(16.0);
                for (text, font, color) in &labels {
                    let line = crate::ui::widgets::line(ui, text, font.clone(), *color, side, 1);
                    let (_, rect) = ui.allocate_space(line.size());
                    line.paint(ui, rect.min, *color);
                }
                if !labels.is_empty() {
                    ui.add_space(STICKER_LABEL_GAP);
                }
                // Favorites sync still assumes WebP media. Never advertise
                // it for native .was stickers until that protocol path exists.
                if preview
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "was")
                {
                    return;
                }
                let (icon, label, action) = match favorite {
                    Some(saved) => (
                        Icon::StarOff,
                        "Remove from favorites",
                        Action::ForgetSticker(saved),
                    ),
                    None => (
                        Icon::Star,
                        "Add to favorites",
                        Action::SaveSticker(preview.path().to_owned()),
                    ),
                };
                let label = crate::i18n::gettext(app.locale, label);
                let button = theme::soft_button(ui, &palette, Some(icon), &label, false);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(sticker_favorite_id(), button.rect));
                if button.clicked() {
                    app.actions.push(action);
                }
            });
        });
    if response.should_close() {
        app.actions.push(Action::CloseStickerPreview);
    }
}

/// The speaker over an audio sticker's large view, as on its bubble.
fn sticker_sound_badge(ui: &mut egui::Ui, app: &mut App, message: &str, rect: egui::Rect) {
    let Some(chat) = app.open_chat.clone() else {
        return;
    };
    let Some(audio) = app
        .conversations
        .get(&chat)
        .and_then(|conversation| conversation.message(message))
        .and_then(|row| row.content.sticker_audio())
    else {
        return;
    };
    let state = app.player.status(message).state;
    let id = sticker_modal_id().with("sound");
    let badge = super::conversation::sound_badge(ui, id, rect, state, audio, app.locale);
    if badge.clicked() {
        let action = super::conversation::sound_action(&chat, message, audio, state);
        app.actions.push(action);
    }
}

/// The sticker view's `Modal`, the layer it is drawn on.
pub(crate) fn sticker_modal_id() -> egui::Id {
    egui::Id::unique("sticker-preview")
}

/// Where the sticker preview's favorite button was drawn, for tests.
pub fn sticker_favorite_id() -> egui::Id {
    egui::Id::unique("sticker-preview-favorite")
}

/// Side of the square a sticker is shown in, shrunk only when the window
/// cannot fit the card.
fn sticker_side(viewport: Vec2, lines: usize) -> f32 {
    let room = STICKER_BUTTON_ROOM + lines as f32 * STICKER_LINE_ROOM;
    ((viewport.y - room).min(viewport.x - 48.0)).clamp(STICKER_MIN_SIDE, STICKER_VIEW_SIDE)
}

/// How many of `wanted` lines naming the pack fit above the favorite button
/// while the sticker keeps its smallest side. A small window at a large
/// interface zoom leaves too little height for all of them, and the card
/// cannot scroll, so lines go rather than the button.
fn sticker_lines(viewport: Vec2, wanted: usize) -> usize {
    (0..=wanted)
        .rev()
        .find(|&lines| {
            viewport.y >= STICKER_MIN_SIDE + STICKER_BUTTON_ROOM + lines as f32 * STICKER_LINE_ROOM
        })
        .unwrap_or(0)
}

fn paint_sticker(
    ui: &mut egui::Ui,
    preview: &crate::image_preview::StickerPreview,
    rect: Rect,
    palette: &crate::theme::Palette,
) {
    let full = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let loaded = if preview.animated() {
        match crate::animation::frame(ui, preview.path(), rect, true) {
            crate::animation::Frame::Ready(texture) => {
                ui.painter().image(
                    texture.id(),
                    fit_within(texture.resolution_vec2(), rect),
                    full,
                    egui::Color32::WHITE,
                );
                Some(true)
            }
            crate::animation::Frame::Pending => None,
            crate::animation::Frame::Unavailable => Some(false),
        }
    } else {
        let image = crate::ui::widgets::file_image(ui, preview.path());
        match image.load_for_size(ui.ctx(), rect.size()) {
            Ok(egui::load::TexturePoll::Ready { texture }) => {
                image.paint_at(ui, fit_within(texture.size, rect));
                Some(true)
            }
            Ok(egui::load::TexturePoll::Pending { .. }) => None,
            Err(_) => Some(false),
        }
    };
    match loaded {
        Some(true) => {}
        Some(false) => theme::paint_icon(ui, Icon::Sticker, rect, 64.0, palette.secondary),
        None => theme::paint_spinner(ui, rect, 28.0, palette.accent),
    }
}

/// Fit a poster or sticker into its available rectangle without changing its aspect ratio.
fn fit_within(size: Vec2, rect: Rect) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return rect;
    }
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    Rect::from_center_size(rect.center(), size * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn stickers_show_on_a_card_that_fits_small_windows() {
        assert_eq!(sticker_side(vec2(1180.0, 780.0), 0), STICKER_VIEW_SIDE);
        assert_eq!(sticker_side(vec2(1180.0, 780.0), 2), STICKER_VIEW_SIDE);
        assert_eq!(
            sticker_side(vec2(1180.0, 300.0), 0),
            300.0 - STICKER_BUTTON_ROOM
        );
        // The pack's name and publisher take their room from the sticker.
        assert_eq!(
            sticker_side(vec2(1180.0, 300.0), 2),
            300.0 - STICKER_BUTTON_ROOM - 2.0 * STICKER_LINE_ROOM
        );
        assert_eq!(sticker_side(vec2(10.0, 10.0), 2), 64.0);
        // A window too short for every line (the smallest window at a large
        // interface zoom) drops the publisher, then the name, so the card
        // never grows past what fitted without them.
        assert_eq!(sticker_lines(vec2(1180.0, 780.0), 2), 2);
        assert_eq!(sticker_lines(vec2(1180.0, 226.0), 2), 2);
        assert_eq!(sticker_lines(vec2(1180.0, 225.0), 2), 1);
        assert_eq!(sticker_lines(vec2(1180.0, 200.0), 2), 1);
        assert_eq!(sticker_lines(vec2(1180.0, 199.0), 2), 0);
        assert_eq!(sticker_lines(vec2(1180.0, 174.0), 1), 0);
        assert_eq!(sticker_lines(vec2(1180.0, 100.0), 2), 0);
        for height in [150.0, 174.0, 180.0, 200.0, 226.0, 300.0] {
            let viewport = vec2(1180.0, height);
            let lines = sticker_lines(viewport, 2);
            let card = sticker_side(viewport, lines)
                + STICKER_BUTTON_ROOM
                + lines as f32 * STICKER_LINE_ROOM;
            let without = sticker_side(viewport, 0) + STICKER_BUTTON_ROOM;
            assert!(card <= height.max(without), "{height}: {card}");
        }
        let square = Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(600.0));
        assert_eq!(fit_within(vec2(512.0, 512.0), square), square);
        assert_eq!(
            fit_within(vec2(512.0, 256.0), square),
            Rect::from_min_max(egui::pos2(0.0, 150.0), egui::pos2(600.0, 450.0))
        );
        assert_eq!(fit_within(Vec2::ZERO, square), square);
    }
}
