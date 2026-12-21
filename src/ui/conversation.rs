//! The open chat: its header, the messages, and the composer.

#[cfg(test)]
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::time::Duration;

use egui::emath::GuiRounding;
use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers,
    Rect, Sense, Stroke, Vec2, pos2, vec2,
};

#[cfg(test)]
use crate::animation;
use crate::app::{App, Conversation, LinkPreviewState};
#[cfg(test)]
use crate::app::{JumpHighlight, KeyScroll, RowHeight};
#[cfg(test)]
use crate::geo::Spot;
use crate::markup;
use crate::model::{
    Action, Chat, ChatActivity, ChatId, Content, Delivery, Dialog, LinkPreview, MediaState,
    Message, PickerTab,
};
#[cfg(test)]
use crate::model::{Media, Scroll};
#[cfg(test)]
use crate::shared_card::{self, SharedContact, shared_contact_details, shared_contact_number};
use crate::theme::{self, Icon, Palette};

#[cfg(test)]
use super::focus;
use super::focus::{Stop, TabStop};
use super::widgets;

/// Playback still uses the window clock. AppKit decides which surface owns it.
pub fn plan_history(app: &mut App, ctx: &egui::Context) {
    crate::macos::history::decide(app, |delay| ctx.request_repaint_after(delay));
}

pub fn sync_history(app: &mut App, ctx: &egui::Context, host: crate::macos::WindowHost<'_>) {
    use crate::macos::history;
    let visible = *app.selection_view.lock().unwrap_or_else(|p| p.into_inner());
    let cutouts = visible.map_or_else(Vec::new, |rect| {
        foreground_rects(ctx, rect.expand2(vec2(0., history::bleed(rect.bottom()))))
    });
    let modal = ctx.graphics(|g| {
        g.get(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("dialog"),
        ))
        .is_some_and(|list| list.all_entries().next().is_some())
    });
    let viewport = history::Viewport {
        visible: visible.map(super::bounds),
        composer_top: ctx
            .data(|data| data.get_temp::<Rect>(super::composer_rect_id()))
            .map(|panel| panel.top()),
        pixels_per_point: ctx.pixels_per_point(),
        zoom: ctx.zoom_factor(),
        popup: egui::Popup::is_any_open(ctx),
        modal,
        cutouts,
    };
    history::sync(app, viewport, host, |delay| {
        ctx.request_repaint_after(delay)
    });
}

// Only cut through for floating surfaces painted in this pass. The previous
// frame's area list also contains menus that were just dismissed.
fn foreground_rects(ctx: &egui::Context, bounds: egui::Rect) -> Vec<[f64; 4]> {
    let areas: Vec<_> = ctx.memory(|m| {
        m.layer_ids()
            .filter(|layer| {
                matches!(layer.order, egui::Order::Foreground | egui::Order::Tooltip)
                    && m.areas().is_visible(layer)
            })
            .filter_map(|layer| Some((layer, m.area_rect(layer.id)?)))
            .collect()
    });
    areas
        .into_iter()
        .filter_map(|(layer, rect)| {
            let rect = ctx.layer_transform_to_global(layer).unwrap_or_default() * rect;
            if !rect.is_positive() || !bounds.intersects(rect) {
                return None;
            }
            ctx.graphics(|g| {
                g.get(layer).is_some_and(|list| {
                    list.all_entries()
                        .any(|entry| !matches!(entry.shape, egui::Shape::Noop))
                })
            })
            .then(|| super::bounds(rect).map(f64::from))
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn transcript_fixture(app: &mut App) -> impl Fn(&mut App, bool) + use<> {
    let ctx = egui::Context::default();
    app.attach(&ctx);
    move |app: &mut App, keyboard: bool| {
        if keyboard {
            ctx.data_mut(|data| data.insert_temp(crate::theme::keyboard_focus_id(), true));
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1096., 781.),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.frame_ui(ui));
        output.textures_delta.clear();
    }
}

// The editor needs extra height for fallback glyphs in multiline drafts.
const COMPOSER_SIZE: f32 = 14.5;

/// The header's status line after `subtitle`: the chat's labels as a colour dot
/// and a name each, two at most and then "+N". Returns the line's rectangle and
/// the labels' own, which the header makes one button.
fn header_line(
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
fn header_labels_id(chat: &str) -> egui::Id {
    egui::Id::unique(("header-labels", chat))
}

fn voice_bar(app: &mut App, ui: &mut egui::Ui) {
    if app.voice_elsewhere().is_some() {
        let (bar, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), super::voice_bar::HEIGHT),
            Sense::hover(),
        );
        app.voice_bar = Some(super::bounds(bar));
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let Some(chat) = app.current_chat().cloned() else {
        super::banner(app, ui);
        voice_bar(app, ui);
        empty(app, ui);
        return;
    };
    super::paint_wallpaper(app, ui, ui.max_rect());
    // On a vibrant window the messages scroll on under the header, as in
    // Messages: the header and any banner go on a layer above them.
    if app.palette.vibrant() {
        let layer = egui::LayerId::new(egui::Order::Middle, ui.scope_id().with("chat-header"));
        let bar = ui
            .scope_builder(egui::UiBuilder::new().layer_id(layer), |ui| {
                // Beneath the header: the messages under it, frosted, and a
                // veil of the chat's colour that keeps the title readable.
                let veil = ui.painter().add(egui::Shape::Noop);
                header(app, ui, &chat);
                super::banner(app, ui);
                voice_bar(app, ui);
                let bar = ui.min_rect();
                // Strongest at the top, both ease off from within the bar to
                // a little below it, so where they start never shows.
                let frosted = bar.with_max_y(bar.bottom() + HEADER_TAIL);
                let ease = HEADER_TAIL + bar.height() * HEADER_EASE;
                // The native history frosts and veils the messages under the
                // header itself, with the same band and ease.
                let native_band = crate::macos::history::covering();
                if native_band {
                    crate::macos::history::band(crate::macos::history::Band {
                        rect: super::bounds(frosted),
                        ease,
                        veil: app
                            .palette
                            .vibrant_header(app.palette.chat)
                            .to_srgba_unmultiplied(),
                    });
                } else {
                    ui.painter()
                        .set(veil, header_veil(&app.palette, frosted, ease));
                }
                bar
            })
            .inner;
        let review = attachment_review(app, ui, &chat);
        let field_bottom = composer(app, ui, &chat, review);
        if review.is_some() {
            review_stage(app, ui);
            return;
        }
        let list = ui.available_rect_before_wrap().with_min_y(bar.top());
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            messages(app, ui, &chat, bar.height(), field_bottom);
        });
        // A vibrant window is flat, as Messages is: no shadows over the chat.
        return;
    }
    let header = header(app, ui, &chat);
    super::banner(app, ui);
    voice_bar(app, ui);
    pin_banner(app, ui, &chat);
    let review = attachment_review(app, ui, &chat);
    let field_bottom = composer(app, ui, &chat, review);
    if review.is_some() {
        review_stage(app, ui);
    } else {
        messages(app, ui, &chat, 0.0, field_bottom);
    }
    // Over the messages, which scroll under the header.
    widgets::paint_shadow_below(
        ui,
        &app.palette,
        header.left(),
        header.right(),
        header.bottom(),
    );
    // The chat list, or its rail of avatars, stands at the header's level
    // beside the conversation: it casts the same shadow across it, from
    // under the header down.
    widgets::paint_shadow_beside(
        ui,
        &app.palette,
        header.left(),
        header.bottom(),
        ui.max_rect().bottom(),
    );
}

/// Height of the pinned-message line under the header. It is one line
/// whatever the number of pins, as on WhatsApp: it shows one pin at a time.
const PIN_ROW_HEIGHT: f32 = 44.0;
/// Gap between the banner edge and the pin count bar, and the icon's own box.
const PIN_ROW_INSET: f32 = 12.0;
const PIN_ICON: f32 = 16.0;
/// The bar at the line's left edge: one segment per pin, the shown one lit.
const PIN_BAR_WIDTH: f32 = 3.0;
const PIN_BAR_GAP: f32 = 2.0;

/// Which pin the line shows: the one it showed last, or the newest pin when
/// that one is gone. `rows` is newest first.
fn shown_pin(rows: &[crate::archive::Pinned], cursor: Option<&str>) -> usize {
    cursor
        .and_then(|id| rows.iter().position(|row| row.id == id))
        .unwrap_or(0)
}

/// The pin a click leaves on the line: the next older one, back to the
/// newest after the oldest, so repeated clicks walk every pin.
fn next_pin(rows: usize, shown: usize) -> usize {
    if rows == 0 { 0 } else { (shown + 1) % rows }
}

/// Where each segment of the pin count bar goes, top to bottom, for `count`
/// pins in a bar `height` tall. The newest pin is the bottom segment, as on
/// WhatsApp.
fn pin_bar_segments(top: f32, height: f32, count: usize) -> Vec<(f32, f32)> {
    let count = count.max(1);
    let gaps = PIN_BAR_GAP * (count - 1) as f32;
    let segment = ((height - gaps) / count as f32).max(1.0);
    (0..count)
        .map(|index| {
            let start = top + (segment + PIN_BAR_GAP) * index as f32;
            (start, start + segment)
        })
        .collect()
}

/// The chat's pinned messages under its header, one line like WhatsApp's: it
/// shows one pin, the newest first, with the message's own words cut off with
/// an ellipsis when they do not fit. Clicking it opens that message and moves
/// the line on to the next pin, so repeated clicks walk the chat's pins. A bar
/// at its left has a segment per pin and lights the one shown.
fn pin_banner(app: &mut App, ui: &mut egui::Ui, chat: &Chat) {
    let now = crate::util::now();
    if let Some(wait) = app.chat_pins.get(&chat.id).and_then(|rows| {
        rows.iter()
            .filter(|row| row.expires_at > now)
            .map(|row| row.expires_at)
            .min()
    }) {
        let left = wait.saturating_sub(now).clamp(0, 86_400) as u64;
        ui.ctx()
            .request_repaint_after(Duration::from_secs(left.saturating_add(1)));
    }
    let rows = live_pins(
        app.chat_pins.get(&chat.id).map_or(&[][..], Vec::as_slice),
        now,
    );
    if rows.is_empty() {
        return;
    }
    // Which pin is shown is the view's own state, kept per chat.
    let cursor_id = pin_cursor_id(&chat.id);
    let cursor = ui.ctx().data(|data| data.get_temp::<String>(cursor_id));
    let shown = shown_pin(&rows, cursor.as_deref());
    let row = &rows[shown];
    let palette = app.palette;
    let (bar, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), PIN_ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        bar,
        0.0,
        if response.hovered() {
            palette.surface_hover
        } else {
            palette.panel
        },
    );
    // Newest pin at the bottom, so the bar fills upward as pins are added.
    let segments = pin_bar_segments(bar.top() + 8.0, bar.height() - 16.0, rows.len());
    let left = bar.left() + PIN_ROW_INSET;
    for (index, (top, bottom)) in segments.iter().enumerate() {
        let pin = rows.len() - 1 - index;
        let colour = if pin == shown {
            palette.accent
        } else {
            palette.dim
        };
        ui.painter().rect_filled(
            Rect::from_x_y_ranges(left..=left + PIN_BAR_WIDTH, *top..=*bottom),
            PIN_BAR_WIDTH / 2.0,
            colour,
        );
    }
    let icon_left = left + PIN_BAR_WIDTH + 10.0;
    let icon = Rect::from_center_size(
        pos2(icon_left + PIN_ICON / 2.0, bar.center().y),
        Vec2::splat(PIN_ICON),
    );
    theme::paint_icon(ui, Icon::Pin, icon, 14.0, palette.accent);
    let text_left = icon_left + PIN_ICON + 8.0;
    let text_width = (bar.right() - PIN_ROW_INSET - text_left).max(1.0);
    let label = widgets::line(
        ui,
        &crate::markup::plain(&app.resolve_mention_tokens(&row.text), &[]),
        theme::regular(13.0),
        palette.text,
        text_width,
        1,
    );
    label.paint(
        ui,
        pos2(text_left, bar.center().y - label.size().y / 2.0),
        palette.text,
    );
    theme::reveal_focus(&response);
    let described = crate::i18n::gettext(app.locale, "Pinned message {index} of {count}: {text}")
        .replace("{index}", &(shown + 1).to_string())
        .replace("{count}", &rows.len().to_string())
        .replace("{text}", &row.text);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &described));
    if response.clicked() {
        app.actions.push(Action::OpenMessage {
            chat: chat.id.clone(),
            message: row.id.clone(),
        });
        let next = rows[next_pin(rows.len(), shown)].id.clone();
        ui.ctx().data_mut(|data| data.insert_temp(cursor_id, next));
    }
}

/// Where the pin line keeps the id of the pin it shows, per chat.
fn pin_cursor_id(chat: &str) -> egui::Id {
    egui::Id::unique(("pin-cursor", chat))
}

fn empty(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let rect = ui.max_rect();
    let center = rect.center() - vec2(0.0, 30.0);
    theme::logo(
        ui,
        center - vec2(0.0, 60.0),
        72.0,
        palette.dim.gamma_multiply(0.38),
    );
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        "FS Whats",
        theme::bold(24.0),
        palette.text,
    );
    ui.painter().text(
        center + vec2(0.0, 30.0),
        Align2::CENTER_CENTER,
        if app.chats.is_empty() {
            crate::i18n::gettext(app.locale, "Your chats appear on the left as they load.")
        } else {
            crate::i18n::gettext(app.locale, "Select a chat on the left.")
        },
        theme::regular(14.0),
        palette.secondary,
    );
    if app.settings.show_shortcut_hints {
        ui.painter().text(
            center + vec2(0.0, 56.0),
            Align2::CENTER_CENTER,
            super::keys::label(
                crate::i18n::gettext(app.locale, "Ctrl+K to search · ? for keyboard shortcuts")
                    .as_ref(),
            ),
            theme::regular(12.5),
            palette.dim,
        );
    }
}

/// The share of a vibrant header, from its bottom, over which its frost and
/// veil begin to ease off.
const HEADER_EASE: f32 = 0.35;
/// How far below a vibrant header its frost and veil carry on, easing off.
const HEADER_TAIL: f32 = 24.0;
/// Rows of the veil's ease, enough for its curve to look smooth.
const VEIL_STEPS: usize = 8;

/// The veil over a vibrant header's frost: the palette's at the top, then
/// easing to nothing over the bottom `ease` points of `rect` along the same
/// curve as the frost, so the messages under it never stop at a line.
fn header_veil(palette: &Palette, rect: Rect, ease: f32) -> egui::Shape {
    let top = palette.vibrant_header(palette.chat);
    let start = rect.bottom() - ease;
    let mut mesh = egui::Mesh::default();
    let mut row = |y: f32, color: Color32| {
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
    };
    row(rect.top(), top);
    for step in 0..=VEIL_STEPS {
        let t = step as f32 / VEIL_STEPS as f32;
        // smoothstep, as the frost's shader eases.
        let strength = 1.0 - t * t * (3.0 - 2.0 * t);
        row(start + ease * t, top.gamma_multiply(strength));
    }
    let rows = mesh.vertices.len() as u32 / 2;
    for row in 0..rows - 1 {
        let at = row * 2;
        mesh.add_triangle(at, at + 1, at + 3);
        mesh.add_triangle(at, at + 3, at + 2);
    }
    egui::Shape::mesh(mesh)
}

/// How round the glass under a vibrant header's name is: straight-sided,
/// leaving room around the text, rather than a capsule.
const NAME_GLASS_RADIUS: f32 = 12.0;
/// The room around the name and status on their glass: wide at the sides,
/// and little above, so the glass keeps clear of the window's top edge.
const NAME_GLASS_PADDING: Vec2 = vec2(14.0, 3.5);
/// The room above and below a name alone on its glass.
const NAME_GLASS_SINGLE: f32 = 7.0;
/// How tall the name and status stand together on glass: less than the
/// avatar, so the two lines sit a little closer around its middle.
const NAME_GLASS_LINES: f32 = 32.0;
/// How wide the round glass under each of a vibrant header's buttons is.
const BUTTON_GLASS: f32 = crate::macos::header::GLASS;
/// How wide `buttons` of the chat header are together.
fn controls_width(buttons: f32, vibrant: bool) -> f32 {
    if vibrant {
        buttons * 36.0 + (buttons - 0.5) * BUTTON_GAP + (BUTTON_GLASS - 30.0)
    } else {
        // Each button and the spacing beside it.
        buttons * 44.0
    }
}

/// Whether a header `width` wide holds the avatar, a readable name and
/// `buttons`.
fn header_fits(width: f32, buttons: f32, vibrant: bool) -> bool {
    const AVATAR: f32 = 40.0 + 14.0;
    const NAME: f32 = 140.0;
    width >= AVATAR + NAME + controls_width(buttons, vibrant)
}

/// The space between two of a vibrant header's buttons, beyond their glass.
const BUTTON_GAP: f32 = 10.0;

/// The right inset and breathing room before Search belong to the name,
/// even if a group's member list could fill the entire window.
fn name_width(available: f32) -> f32 {
    (available - NAME_GLASS_PADDING.x - BUTTON_GAP).clamp(1.0, 320.0)
}

/// The round glass under one of a vibrant header's buttons.
pub(super) fn glass_button(palette: &Palette, button: Rect) -> egui::Shape {
    glass(
        palette,
        Rect::from_center_size(button.center(), Vec2::splat(BUTTON_GLASS)),
        BUTTON_GLASS / 2.0,
    )
}

/// The name, toolbar buttons and composer share one tint over the Metal blur.
fn chat_glass_fill(palette: &Palette) -> Color32 {
    if palette.dark {
        palette.overlay.gamma_multiply(0.65)
    } else {
        Color32::from_white_alpha(166)
    }
}

fn chat_glass_shadow(palette: &Palette, rect: Rect, radius: CornerRadius) -> egui::Shape {
    let mut lift = palette.float_shadow();
    lift.offset = [0, 2];
    lift.blur = 10;
    lift.color = lift.color.gamma_multiply(0.55);
    egui::Shape::Rect(lift.as_shape(rect, radius))
}

fn glass(palette: &Palette, rect: Rect, radius: f32) -> egui::Shape {
    let radius = CornerRadius::from(radius);
    egui::Shape::Vec(vec![
        chat_glass_shadow(palette, rect, radius),
        egui::Shape::rect_filled(rect, radius, chat_glass_fill(palette)),
    ])
}

fn toggle_chat_media(app: &mut App, chat: &Chat, active: bool) {
    if active {
        app.actions.push(Action::CloseInfo);
    } else {
        // Both actions run after this frame. Reuse the panel and its listing
        // without ever drawing the overview or loading a second album.
        app.actions.push(Action::OpenInfo(chat.id.clone()));
        app.actions
            .push(Action::ShowInfo(crate::model::InfoView::Media(
                crate::model::MediaTab::Media,
            )));
    }
}

use crate::macos::header::{self as native_header, Kind};

fn header_menu_id(kind: Kind) -> egui::Id {
    egui::Id::unique("chat-header-menu").with(kind)
}

/// More and Community open below the strip. Other popups may cover it.
pub fn header_covered(ctx: &egui::Context) -> bool {
    egui::Popup::is_any_open(ctx)
        && ![Kind::More, Kind::Community].into_iter().any(|kind| {
            ctx.data(|data| data.get_temp::<egui::Id>(header_menu_id(kind)))
                .is_some_and(|id| egui::Popup::is_id_open(ctx, id))
        })
}

struct HeaderButton {
    response: egui::Response,
    native: bool,
    pressed: bool,
}

impl HeaderButton {
    fn clicked(&self) -> bool {
        self.pressed || self.response.clicked()
    }

    fn toggle_menu(&self) {
        if self.pressed {
            egui::Popup::toggle_id(&self.response.ctx, self.response.id.with("popup"));
        }
    }
}

/// Keep the existing Tab order and popup anchors until the window takes over
/// keyboard traversal. The AppKit strip takes clicks directly from NSButton.
fn header_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    kind: Kind,
    icon: Icon,
    color: Color32,
    tooltip: &str,
) -> HeaderButton {
    let size = native_header::ICON;
    let native = palette.vibrant()
        && ui.is_enabled()
        && native_header::available()
        && !header_covered(ui.ctx());
    let button = if native {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::splat(size + theme::ICON_BUTTON_PAD), Sense::click());
        theme::reveal_focus(&response);
        theme::focus_outline(ui, response.id, Rect::NOTHING, 0.0);
        #[cfg(any(test, feature = "demo"))]
        crate::ui::focus::name_button(ui.ctx(), tooltip, response.id);
        // A sliding panel may clip the slot. Never leave a native hit target
        // over the adjacent pane while the button is only partly visible.
        let visible = ui.clip_rect().contains_rect(rect);
        let pressed = if visible {
            let keyboard = ui.ctx().data(|data| {
                data.get_temp::<bool>(theme::keyboard_focus_id())
                    .unwrap_or(false)
            });
            native_header::place(native_header::Button {
                kind,
                rect: super::bounds(rect),
                focus: keyboard && ui.ctx().memory(|m| m.has_focus(response.id)),
                color: color.to_srgba_unmultiplied(),
                hover: palette.text.to_srgba_unmultiplied(),
                tooltip: tooltip.to_owned(),
                icon: icon.bytes(),
            })
        } else {
            theme::paint_icon(ui, icon, rect, size, color);
            false
        };
        HeaderButton {
            response,
            native: visible,
            pressed,
        }
    } else {
        HeaderButton {
            response: theme::icon_button(ui, icon, size, color, palette.text, tooltip),
            native: false,
            pressed: false,
        }
    };
    if matches!(kind, Kind::More | Kind::Community) {
        ui.ctx().data_mut(|data| {
            data.insert_temp(header_menu_id(kind), button.response.id.with("popup"));
        });
    }
    button
}

fn header(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> Rect {
    let palette = app.palette;
    let title = app.chat_title(chat);
    if crate::macos::history::covering() {
        crate::macos::history::list_label(crate::a11y::messages_list_label(
            app.locale,
            &title,
            chat.is_group(),
        ));
    }
    let rect = egui::Panel::top("chat-header")
        .show_separator_line(false)
        .frame(
            Frame::new()
                // On a vibrant window the messages scroll on under it,
                // frosted, with the veil drawn beneath the header instead.
                .fill(if palette.vibrant() {
                    Color32::TRANSPARENT
                } else {
                    palette.panel
                })
                .inner_margin(Margin::symmetric(14, 8)),
        )
        .show(ui, |ui| {
            // The chat list clears the traffic lights.
            super::titlebar_drag(ui, ui.max_rect());
            let row = ui.horizontal(|ui| {
                // Give both rows a fixed height so their contents align.
                ui.set_min_height(HEADER_ROW);
                let picture = app.avatar(&chat.id);
                let (mut subtitle, color) = subtitle(app, chat);
                if subtitle == title {
                    subtitle.clear();
                }
                // The labels the chat wears share the status line.
                let dots = super::chats::label_dots(app, chat);
                let second_line = !subtitle.is_empty() || !dots.is_empty();
                let mut labels_rect = Rect::NOTHING;
                let call_here = app.call_live_here(&chat.id);
                // More and Search, and the call
                // buttons in a person's or a group's chat, each on its own
                // glass with room around it on a vibrant window.
                let call_buttons = if callable(chat, app.me.as_deref())
                    && (call_here || !app.blocklist.contains(&chat.id))
                {
                    if call_here { 1.0 } else { 2.0 }
                } else {
                    0.0
                };
                let community = app.community_of_chat(chat).cloned();
                let community_button = if community.is_some() { 1.0 } else { 0.0 };
                let buttons = 2.0 + call_buttons + community_button;
                // In a narrow pane, or on vibrant glass, which takes more room,
                // Search and the call buttons go into More rather than push
                // the name under them.
                let folded =
                    !header_fits(ui.available_width(), buttons, palette.vibrant()) && !call_here;
                let (buttons, call_buttons) = if folded {
                    (buttons - call_buttons - community_button - 1.0, 0.0)
                } else {
                    (buttons, call_buttons)
                };
                let show_media =
                    header_fits(ui.available_width(), buttons + 1.0, palette.vibrant());
                let buttons = buttons + f32::from(show_media);
                let show_notes =
                    header_fits(ui.available_width(), buttons + 1.0, palette.vibrant());
                let buttons = buttons + f32::from(show_notes);
                let notes_active = app.info.as_ref().is_some_and(|info| {
                    info.chat == chat.id && info.view == crate::model::InfoView::Notes
                });
                let notes_action = || {
                    if notes_active {
                        Action::CloseInfo
                    } else {
                        Action::OpenNotes {
                            chat: chat.id.clone(),
                            message: None,
                        }
                    }
                };
                let media_active = app.info.as_ref().is_some_and(|info| {
                    info.chat == chat.id && matches!(info.view, crate::model::InfoView::Media(_))
                });
                let right_controls = controls_width(buttons, palette.vibrant());
                // On a vibrant window the name and the buttons sit on glass
                // pills, drawn beneath them once they are measured.
                let name_pill = ui.painter().add(egui::Shape::Noop);
                let mut text = Rect::NOTHING;
                let mut avatar = Rect::NOTHING;
                // Treat the avatar, name, and subtitle as one info button.
                let block = ui
                    .scope(|ui| {
                        // The native history draws the title chip itself (glass over
                        // the messages): egui only lays it out.
                        if palette.vibrant() && crate::macos::history::covering() {
                            ui.set_invisible();
                        }
                        // Fix the child height before centering its contents.
                        ui.allocate_ui_with_layout(
                            vec2(
                                (ui.available_width() - right_controls).max(80.0),
                                HEADER_ROW,
                            ),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let avatar_response = widgets::avatar(
                                    ui,
                                    &palette,
                                    &title,
                                    &chat.id,
                                    40.0,
                                    picture.as_deref(),
                                );
                                avatar = avatar_response.rect;
                                if chat.disappearing_timer().is_some() {
                                    widgets::paint_disappearing_badge(
                                        ui,
                                        &palette,
                                        avatar_response.rect,
                                    );
                                }
                                // Room for the name's glass pill to clear the avatar.
                                ui.add_space(if palette.vibrant() { 14.0 } else { 4.0 });
                                ui.vertical(|ui| {
                                    let width = if palette.vibrant() {
                                        name_width(ui.available_width())
                                    } else {
                                        ui.available_width().max(80.0)
                                    };
                                    ui.set_max_width(width);
                                    // On glass the lines centre on the avatar: the
                                    // column starts at the row's top otherwise.
                                    if palette.vibrant() {
                                        let column =
                                            if !second_line { 40.0 } else { NAME_GLASS_LINES };
                                        let top = avatar.center().y - column / 2.0;
                                        ui.add_space((top - ui.cursor().top()).max(0.0));
                                    }
                                    if !second_line {
                                        // Center the name on the avatar.
                                        ui.allocate_ui_with_layout(
                                            vec2(width, 40.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                text = widgets::rich_text(
                                                    ui,
                                                    &title,
                                                    // Lighter on glass, as Apple's.
                                                    if palette.vibrant() {
                                                        theme::semibold(15.0)
                                                    } else {
                                                        theme::semibold(17.0)
                                                    },
                                                    palette.text,
                                                )
                                                .rect;
                                            },
                                        );
                                    } else {
                                        // Align the name and subtitle with the avatar edges,
                                        // or on glass a little closer, around its middle.
                                        ui.allocate_ui_with_layout(
                                            vec2(
                                                width,
                                                if palette.vibrant() {
                                                    NAME_GLASS_LINES
                                                } else {
                                                    40.0
                                                },
                                            ),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                text = widgets::rich_text(
                                                    ui,
                                                    &title,
                                                    theme::semibold(if palette.vibrant() {
                                                        14.0
                                                    } else {
                                                        15.0
                                                    }),
                                                    palette.text,
                                                )
                                                .rect;
                                                ui.with_layout(
                                                    Layout::bottom_up(Align::Min),
                                                    |ui| {
                                                        let (line, labels) = header_line(
                                                            ui,
                                                            &palette,
                                                            theme::regular(if palette.vibrant() {
                                                                11.5
                                                            } else {
                                                                12.5
                                                            }),
                                                            &subtitle,
                                                            color,
                                                            &dots,
                                                            width,
                                                        );
                                                        labels_rect = labels;
                                                        text = text.union(line);
                                                    },
                                                );
                                            },
                                        );
                                    }
                                });
                            },
                        );
                    })
                    .response;
                if palette.vibrant() && text.is_positive() {
                    // A lone name gets Apple's roomier padding.
                    let padding = vec2(
                        NAME_GLASS_PADDING.x,
                        if !second_line {
                            NAME_GLASS_SINGLE
                        } else {
                            NAME_GLASS_PADDING.y
                        },
                    );
                    // Centred on the avatar, whatever room the lines leave
                    // above and below their glyphs.
                    let glass_rect = Rect::from_center_size(
                        pos2(text.center().x, avatar.center().y),
                        text.size() + 2.0 * padding,
                    );
                    let native = crate::macos::history::covering();
                    if native {
                        crate::macos::history::chip(crate::macos::history::Chip {
                            glass: super::bounds(glass_rect),
                            avatar: super::bounds(avatar),
                            title: title.clone(),
                            subtitle: subtitle.clone(),
                            picture: picture.as_ref().map(|path| path.display().to_string()),
                            initials: title.chars().next().map(String::from).unwrap_or_default(),
                            fill: palette
                                .avatar(crate::util::hue(&chat.id))
                                .to_srgba_unmultiplied(),
                            text: palette.text.to_srgba_unmultiplied(),
                            sub: color.to_srgba_unmultiplied(),
                            radius: NAME_GLASS_RADIUS,
                            two_lines: second_line,
                            badge: chat.disappearing_timer().is_some(),
                            dots: dots
                                .iter()
                                .take(3)
                                .map(|(_, color)| color.to_srgba_unmultiplied())
                                .collect(),
                        });
                    } else {
                        ui.painter()
                            .set(name_pill, glass(&palette, glass_rect, NAME_GLASS_RADIUS));
                    }
                }
                let block = ui
                    .interact(
                        block.rect,
                        ui.scope_id().with("chat-header-info"),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if block.clicked() {
                    app.actions.push(Action::OpenInfo(chat.id.clone()));
                }
                // The labels on the status line are a button of their own, on
                // top of the info block: a click opens the labels menu.
                if labels_rect.is_positive() {
                    let names: Vec<&str> = dots.iter().map(|(name, _)| name.as_str()).collect();
                    let all = names.join(", ");
                    let spoken = crate::i18n::gettext(app.locale, "Labels: {names}")
                        .replace("{names}", &all);
                    let button = ui
                        .interact(
                            labels_rect.expand2(vec2(2.0, 2.0)),
                            header_labels_id(&chat.id),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, spoken.as_str())
                    });
                    if button.clicked() {
                        if super::labels::native_menu_available(app) {
                            super::labels::open_native_menu(app, chat);
                        } else {
                            app.actions
                                .push(Action::ShowDialog(crate::model::Dialog::Labels));
                        }
                    }
                    button.on_hover_text(all);
                }
                // The item and the width that has to hold it are measured from
                // the same localized label: a translation wider than the
                // English one would otherwise be clipped.
                let leave_label = if chat.is_channel() {
                    crate::i18n::gettext(app.locale, "Leave channel")
                } else {
                    crate::i18n::gettext(app.locale, "Leave group")
                };
                let select_messages_label = crate::i18n::gettext(app.locale, "Select messages");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Each button on a vibrant window floats on its own glass,
                    // with room around it.
                    if palette.vibrant() {
                        ui.add_space(BUTTON_GAP / 2.0);
                    }
                    let more_glass = ui.painter().add(egui::Shape::Noop);
                    let more_button = header_button(
                        ui,
                        &palette,
                        Kind::More,
                        Icon::Ellipsis,
                        palette.secondary,
                        &crate::i18n::gettext(app.locale, "More"),
                    );
                    if palette.vibrant() && !more_button.native {
                        ui.painter().set(
                            more_glass,
                            glass_button(&palette, more_button.response.rect),
                        );
                    }
                    // AppKit's click is not egui's: open the menu from it.
                    more_button.toggle_menu();
                    let more = more_button.response;
                    let notes_label = crate::i18n::gettext(app.locale, "Private notes");
                    let media_label = crate::i18n::gettext(app.locale, "Media, links and docs");
                    let info_label = crate::i18n::gettext(app.locale, "Info");
                    let pin_label = if chat.pinned {
                        crate::i18n::gettext(app.locale, "Unpin")
                    } else {
                        crate::i18n::gettext(app.locale, "Pin to top")
                    };
                    let archive_label = if chat.archived {
                        crate::i18n::gettext(app.locale, "Unarchive")
                    } else {
                        crate::i18n::gettext(app.locale, "Archive")
                    };
                    let export_label = crate::i18n::gettext(app.locale, "Export chat…");
                    let clear_label = crate::i18n::gettext(app.locale, "Clear chat");
                    let copy_number_label = crate::i18n::gettext(app.locale, "Copy number");
                    let close_label = crate::i18n::gettext(app.locale, "Close chat");
                    let search_label = crate::i18n::gettext(app.locale, "Search messages");
                    let voice_call_label = crate::i18n::gettext(app.locale, "Voice call");
                    let video_call_label = crate::i18n::gettext(app.locale, "Video call");
                    // Demo/test: hold this menu open for a screenshot.
                    #[cfg(any(test, feature = "demo"))]
                    if app.open_header_menu.as_deref() == Some(chat.id.as_str()) {
                        egui::Popup::open_id(ui.ctx(), more.id.with("popup"));
                    }
                    fastframe_ui::Menu::new()
                        .id(more.id.with("popup"))
                        .show(&more, |ui| {
                            if !show_notes
                                && super::menu::item(ui, Some(Icon::StickyNote), &notes_label)
                            {
                                app.actions.push(notes_action());
                            }
                            if !show_media && super::menu::item(ui, Some(Icon::Image), &media_label)
                            {
                                toggle_chat_media(app, chat, media_active);
                            }
                            if folded {
                                if super::menu::item(ui, Some(Icon::Search), search_label.as_ref())
                                {
                                    app.actions.push(
                                        if super::right::search_active(app, &more.ctx) {
                                            Action::CloseChatSearch
                                        } else {
                                            Action::OpenChatSearch
                                        },
                                    );
                                }
                                if callable(chat, app.me.as_deref()) {
                                    if super::menu::item(
                                        ui,
                                        Some(Icon::Phone),
                                        voice_call_label.as_ref(),
                                    ) {
                                        app.actions.push(Action::StartCall(chat.id.clone()));
                                    }
                                    if super::menu::item(
                                        ui,
                                        Some(Icon::Video),
                                        video_call_label.as_ref(),
                                    ) {
                                        app.actions.push(Action::StartVideoCall(chat.id.clone()));
                                    }
                                }
                                if let Some(ref comm) = community
                                    && super::menu::item(
                                        ui,
                                        Some(Icon::Users),
                                        crate::i18n::gettext(app.locale, "View community").as_ref(),
                                    )
                                {
                                    app.actions.push(Action::OpenCommunity(comm.id.clone()));
                                }
                                ui.separator();
                            }
                            if super::menu::item(ui, Some(Icon::Info), info_label.as_ref()) {
                                app.actions.push(Action::OpenInfo(chat.id.clone()));
                            }
                            if super::menu::item(
                                ui,
                                Some(Icon::Check),
                                select_messages_label.as_ref(),
                            ) {
                                app.actions.push(Action::StartSelection);
                            }
                            if super::menu::item(
                                ui,
                                Some(if chat.pinned { Icon::PinOff } else { Icon::Pin }),
                                pin_label.as_ref(),
                            ) {
                                app.actions
                                    .push(Action::SetPinned(chat.id.clone(), !chat.pinned));
                            }
                            if super::menu::item(ui, Some(Icon::Archive), archive_label.as_ref()) {
                                app.actions
                                    .push(Action::SetArchived(chat.id.clone(), !chat.archived));
                            }
                            if super::menu::item_enabled(
                                ui,
                                Some(Icon::Download),
                                export_label.as_ref(),
                                !chat.locked && app.chat_export.is_none(),
                            ) {
                                app.actions.push(Action::ShowDialog(Dialog::ExportChat {
                                    chat: chat.id.clone(),
                                    include_media: false,
                                }));
                            }
                            if let Some(control) = super::blocking::control(app, &chat.id)
                                && super::menu::item_enabled(
                                    ui,
                                    Some(Icon::Ban),
                                    &control.text,
                                    control.enabled,
                                )
                            {
                                app.actions.push(control.action);
                            }
                            // Clearing reaches the phone, so it waits for a
                            // connection, as deleting does in the chat list.
                            if super::menu::item_enabled(
                                ui,
                                Some(Icon::Eraser),
                                clear_label.as_ref(),
                                app.is_connected(),
                            ) {
                                app.actions
                                    .push(Action::ShowDialog(Dialog::ConfirmClearChat(
                                        chat.id.clone(),
                                    )));
                            }
                            ui.separator();
                            if chat.can_leave(&app.our_ids())
                                && super::menu::item(ui, Some(Icon::LogOut), leave_label.as_ref())
                            {
                                app.actions
                                    .push(Action::ShowDialog(Dialog::ConfirmLeaveGroup(
                                        chat.id.clone(),
                                    )));
                            }
                            if let Some(phone) = chat.phone()
                                && super::menu::item(
                                    ui,
                                    Some(Icon::Copy),
                                    copy_number_label.as_ref(),
                                )
                            {
                                app.actions.push(Action::CopyText(format!("+{phone}")));
                            }
                            if super::menu::item(ui, Some(Icon::X), close_label.as_ref()) {
                                app.actions.push(Action::CloseChat);
                            }
                        });
                    // A person's chat calls them and a group's starts a call
                    // in the group; a channel, a broadcast list and the chat
                    // with ourselves have no call button. While this chat has
                    // the call, the button ends it.
                    if call_buttons > 0.0 {
                        let (call_tooltip, call_icon, call_fill, call) = if call_here {
                            (
                                crate::i18n::gettext(app.locale, "Hang up").into_owned(),
                                Icon::PhoneOff,
                                palette.danger,
                                Action::HangupCall,
                            )
                        } else {
                            (
                                crate::i18n::gettext(app.locale, "Voice call").into_owned(),
                                Icon::Phone,
                                palette.secondary,
                                Action::StartCall(chat.id.clone()),
                            )
                        };
                        // On a vibrant window each sits on its own glass, as
                        // Search and More do.
                        if palette.vibrant() {
                            ui.add_space(BUTTON_GAP);
                        }
                        let call_glass = ui.painter().add(egui::Shape::Noop);
                        let call_button = header_button(
                            ui,
                            &palette,
                            Kind::Call,
                            call_icon,
                            call_fill,
                            &call_tooltip,
                        );
                        if palette.vibrant() && !call_button.native {
                            ui.painter().set(
                                call_glass,
                                glass_button(&palette, call_button.response.rect),
                            );
                        }
                        if call_button.clicked() {
                            app.actions.push(call);
                        }
                        if !call_here {
                            let tip = crate::i18n::gettext(app.locale, "Video call");
                            if palette.vibrant() {
                                ui.add_space(BUTTON_GAP);
                            }
                            let video_glass = ui.painter().add(egui::Shape::Noop);
                            let video = header_button(
                                ui,
                                &palette,
                                Kind::Video,
                                Icon::Video,
                                palette.secondary,
                                &tip,
                            );
                            if palette.vibrant() && !video.native {
                                ui.painter()
                                    .set(video_glass, glass_button(&palette, video.response.rect));
                            }
                            if video.clicked() {
                                app.actions.push(Action::StartVideoCall(chat.id.clone()));
                            }
                        }
                    }
                    let searching = super::right::search_active(app, ui.ctx());
                    if !folded {
                        let tip = format!(
                            "{} ({})",
                            crate::i18n::gettext(app.locale, "Search messages"),
                            super::keys::label("Ctrl+F")
                        );
                        if palette.vibrant() {
                            ui.add_space(BUTTON_GAP);
                        }
                        let search_glass = ui.painter().add(egui::Shape::Noop);
                        let search = header_button(
                            ui,
                            &palette,
                            Kind::Search,
                            Icon::Search,
                            if searching {
                                palette.accent
                            } else {
                                palette.secondary
                            },
                            &tip,
                        );
                        search.response.clone().tab_stop(Stop::ChatSearch);
                        if palette.vibrant() && !search.native {
                            ui.painter()
                                .set(search_glass, glass_button(&palette, search.response.rect));
                        }
                        if search.clicked() {
                            app.actions.push(if searching {
                                Action::CloseChatSearch
                            } else {
                                Action::OpenChatSearch
                            });
                        }
                        if let Some(ref comm) = community {
                            if palette.vibrant() {
                                ui.add_space(BUTTON_GAP);
                            }
                            let comm_glass = ui.painter().add(egui::Shape::Noop);
                            let comm_tip = crate::i18n::gettext(app.locale, "Community: {name}")
                                .replace("{name}", &comm.name);
                            let comm_button = header_button(
                                ui,
                                &palette,
                                Kind::Community,
                                Icon::Users,
                                palette.secondary,
                                &comm_tip,
                            );
                            if palette.vibrant() && !comm_button.native {
                                ui.painter().set(
                                    comm_glass,
                                    glass_button(&palette, comm_button.response.rect),
                                );
                            }
                            if comm_button.clicked() {
                                super::communities::switcher_popup(
                                    app,
                                    comm,
                                    &chat.id,
                                    super::bounds(comm_button.response.rect),
                                );
                            }
                        }
                    }
                    if show_media {
                        if palette.vibrant() {
                            ui.add_space(BUTTON_GAP);
                        }
                        let backdrop = ui.painter().add(egui::Shape::Noop);
                        let media = header_button(
                            ui,
                            &palette,
                            Kind::Media,
                            Icon::Image,
                            if media_active {
                                palette.accent
                            } else {
                                palette.secondary
                            },
                            &media_label,
                        );
                        media.response.clone().tab_stop(Stop::ChatMedia);
                        if palette.vibrant() && !media.native {
                            ui.painter()
                                .set(backdrop, glass_button(&palette, media.response.rect));
                        }
                        if media.clicked() {
                            toggle_chat_media(app, chat, media_active);
                        }
                    }
                    if show_notes {
                        if palette.vibrant() {
                            ui.add_space(BUTTON_GAP);
                        }
                        let backdrop = ui.painter().add(egui::Shape::Noop);
                        let notes = header_button(
                            ui,
                            &palette,
                            Kind::Notes,
                            Icon::StickyNote,
                            if notes_active {
                                palette.accent
                            } else {
                                palette.secondary
                            },
                            &notes_label,
                        );
                        notes.response.clone().tab_stop(Stop::ChatNotes);
                        if palette.vibrant() && !notes.native {
                            ui.painter()
                                .set(backdrop, glass_button(&palette, notes.response.rect));
                        }
                        if notes.clicked() {
                            app.actions.push(notes_action());
                        }
                    }
                });
            });
            ui.ctx()
                .data_mut(|data| data.insert_temp(header_row_id(), row.response.rect));
        })
        .response
        .rect;
    // The info panel beside the chat ends its header where this one ends.
    ui.ctx()
        .data_mut(|data| data.insert_temp(header_rect_id(), rect));
    rect
}

/// Where the chat header was last laid out, for the panes beside it.
pub(crate) fn header_rect_id() -> egui::Id {
    egui::Id::unique("conversation-header")
}

/// Where the conversation header's row was laid out, for layout tests.
pub(crate) fn header_row_id() -> egui::Id {
    egui::Id::unique("conversation-header-row")
}

/// What the header says of `names` doing `activity` in a group. Filled in
/// one pass, so that a name which reads like a placeholder of the sentence
/// goes in as it is.
fn group_activity_line(
    locale: crate::i18n::Locale,
    activity: ChatActivity,
    names: &[&str],
) -> Option<String> {
    match (activity, names) {
        (_, []) => None,
        (ChatActivity::RecordingAudio, [one]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{name} is recording audio…"),
            &[("name", *one)],
        )),
        (ChatActivity::RecordingAudio, [rest @ .., last]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{names} and {last} are recording audio…"),
            &[("names", &rest.join(", ")), ("last", *last)],
        )),
        (_, [one]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{name} is typing…"),
            &[("name", *one)],
        )),
        (_, [rest @ .., last]) => Some(crate::a11y::fill(
            &crate::i18n::gettext(locale, "{names} and {last} are typing…"),
            &[("names", &rest.join(", ")), ("last", *last)],
        )),
    }
}

/// Chat-header subtitle.
fn subtitle(app: &App, chat: &Chat) -> (String, Color32) {
    let palette = app.palette;
    let typing = app.typing_in(&chat.id);
    if !typing.is_empty() {
        let activity = typing[0].2;
        let text = if chat.is_group() {
            let describe = |activity| {
                let names: Vec<&str> = typing
                    .iter()
                    .filter(|(_, _, other)| *other == activity)
                    .map(|(_, name, _)| name.as_str())
                    .collect();
                group_activity_line(app.locale, activity, &names)
            };
            [ChatActivity::Typing, ChatActivity::RecordingAudio]
                .into_iter()
                .filter_map(describe)
                .collect::<Vec<_>>()
                .join(" · ")
        } else if activity == ChatActivity::RecordingAudio {
            crate::i18n::gettext(app.locale, "recording audio…").into_owned()
        } else {
            crate::i18n::gettext(app.locale, "typing…").into_owned()
        };
        return (text, palette.accent);
    }
    if chat.is_group() {
        if app.is_community_announcements(chat) {
            return (
                crate::i18n::gettext(app.locale, "Announcements").into_owned(),
                palette.secondary,
            );
        }
        let names = app.participant_names(chat);
        if let Some(community) = app.community_of_chat(chat) {
            let line = if names.is_empty() {
                community.name.clone()
            } else {
                format!("{} · {names}", community.name)
            };
            return (line, palette.secondary);
        }
        return (
            if names.is_empty() {
                crate::i18n::gettext(app.locale, "Group").into_owned()
            } else {
                names
            },
            palette.secondary,
        );
    }
    if let Some(presence) = app.presence.get(&chat.id) {
        if presence.online {
            return ("online".to_owned(), palette.accent);
        }
        if let Some(seen) = presence.last_seen {
            return (crate::util::last_seen(app.locale, seen), palette.secondary);
        }
    }
    match chat.phone() {
        Some(phone) if !app.is_saved_contact(&chat.id) => {
            (crate::util::phone(phone), palette.secondary)
        }
        _ => (String::new(), palette.secondary),
    }
}

/// Byte position of a freshly typed standalone trigger immediately before
/// the text cursor. Colons inside times and URLs, and `@` inside addresses,
/// remain ordinary text.
fn standalone_trigger(text: &str, cursor: usize, trigger: char) -> Option<usize> {
    let cursor = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let (at, found) = text[..cursor].char_indices().next_back()?;
    if found != trigger {
        return None;
    }
    (at == 0
        || text[..at]
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_alphanumeric()))
    .then_some(at)
}

/// Active mention query from its `@` through the current text cursor.
fn active_mention(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(start.checked_add(1)?..end)?;
    (!query.contains(['@', '\n'])).then_some((end, query))
}

/// Exact typed faces take precedence over shortcode search. Keep lowercase
/// prefixes available to finish names such as :dog or :pizza.
fn typed_face(text: &str, cursor: usize) -> Option<Action> {
    use unicode_segmentation::UnicodeSegmentation;
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    if text[end..].starts_with(char::is_alphanumeric) {
        return None;
    }
    let before = &text[..end];
    let start = before
        .len()
        .checked_sub(3)
        .filter(|&i| before.is_char_boundary(i) && before[i..].starts_with(":-"))
        .or_else(|| before.len().checked_sub(2))?;
    let face = before.get(start..)?;
    let emoji = match face {
        ":D" | ":-D" => "😀",
        ":)" | ":-)" => "🙂",
        ":(" | ":-(" => "🙁",
        ":P" | ":-P" => "😛",
        ":O" | ":-O" => "😮",
        ":*" | ":-*" => "😘",
        _ => return None,
    };
    if let Some(prev) = before[..start].graphemes(true).next_back()
        && !prev.starts_with(char::is_whitespace)
        && crate::emoji::lookup(prev).is_none()
    {
        return None;
    }
    Some(Action::InsertEmojiCompletion {
        emoji: emoji.to_owned(),
        start,
        end,
    })
}

/// A whole shortcode closed by its second colon, such as `:joy:`, becomes its
/// emoji at once, as in the phone's keyboard, without picking it from the
/// suggestions. Times and URLs keep their colons: the name must be a real
/// shortcode and must not follow a letter or digit.
fn closed_shortcode(text: &str, cursor: usize) -> Option<Action> {
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let before = text[..end].strip_suffix(':')?;
    let start = before.rfind(':')?;
    let query = &before[start + 1..];
    if query.is_empty()
        || !query
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        || before[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    {
        return None;
    }
    let emoji =
        crate::emoji::catalogue().find(|emoji| emoji.shortcodes().any(|code| code == query))?;
    Some(Action::InsertEmojiCompletion {
        emoji: emoji.as_str().to_owned(),
        start,
        end,
    })
}

/// Active emoji query from its `:` through the current text cursor. Spaces
/// and punctuation end autocomplete without changing what the user typed.
fn active_emoji(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let after = start.checked_add(1)?;
    if text.get(start..after) != Some(":") {
        return None;
    }
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(after..end)?;
    query
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '+'))
        .then_some((end, query))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmojiSuggestion {
    emoji: &'static str,
    shortcode: String,
    name: &'static str,
}

fn emoji_match_score(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let name = emoji.name();
    let shortcodes = emoji.shortcodes();
    if shortcodes.clone().any(|code| code == query) {
        Some(0)
    } else if shortcodes.clone().any(|code| code.starts_with(query)) {
        Some(1)
    } else if name == query {
        Some(2)
    } else if name.starts_with(query)
        || name
            .split([' ', '-', '_'])
            .any(|word| word.starts_with(query))
    {
        Some(3)
    } else if shortcodes.clone().any(|code| code.contains(query)) {
        Some(4)
    } else if name.contains(query) {
        Some(5)
    } else {
        None
    }
}

fn emoji_suggestion(emoji: &'static emojis::Emoji) -> EmojiSuggestion {
    let shortcode = emoji
        .shortcode()
        .map_or_else(|| emoji.name().replace([' ', '-'], "_"), str::to_owned);
    EmojiSuggestion {
        emoji: emoji.as_str(),
        shortcode: format!(":{shortcode}:"),
        name: emoji.name(),
    }
}

/// Completions for `:query`. `emojis::iter` yields each emoji once, and a
/// skin-tone-capable one such as 👍 reports `Some(SkinTone::Default)`.
fn emoji_candidates(app: &App, query: &str) -> Vec<EmojiSuggestion> {
    const LIMIT: usize = 6;
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    if query.is_empty() {
        let recent = app
            .settings
            .recent_emoji
            .iter()
            .filter_map(|emoji| crate::emoji::lookup(emoji))
            .chain(crate::emoji::catalogue())
            .filter(|emoji| seen.insert(emoji.as_str()))
            .take(LIMIT)
            .map(emoji_suggestion)
            .collect();
        return recent;
    }

    let mut found: Vec<_> = crate::emoji::catalogue()
        .enumerate()
        .filter_map(|(order, emoji)| {
            emoji_match_score(emoji, &query).map(|score| (score, order, emoji))
        })
        .collect();
    found.sort_by_key(|(score, order, _)| (*score, *order));
    found
        .into_iter()
        .filter(|(_, _, emoji)| seen.insert(emoji.as_str()))
        .take(LIMIT)
        .map(|(_, _, emoji)| emoji_suggestion(emoji))
        .collect()
}

fn take_plain_key(ui: &mut egui::Ui, key: Key) -> bool {
    ui.input_mut(|input| {
        let mut taken = false;
        input.events.retain(|event| {
            if taken {
                return true;
            }
            let matches = matches!(
                event,
                egui::Event::Key {
                    key: found,
                    pressed: true,
                    modifiers,
                    ..
                } if *found == key && *modifiers == Modifiers::NONE
            );
            taken |= matches;
            !matches
        });
        taken
    })
}

/// Slack-style emoji suggestions above the composer. The composer keeps
/// focus, so ordinary typing continues refining the query.
fn emoji_suggestions(app: &mut App, ui: &mut egui::Ui, field: egui::Id) {
    let cursor = egui::TextEdit::load_state(ui.ctx(), field)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0)
        .unwrap_or_else(|| app.composer.chars().count());
    let Some((end, query)) = active_emoji(&app.composer, app.emoji_start, cursor) else {
        app.emoji_start = None;
        return;
    };
    let start = app.emoji_start.expect("checked above");
    let candidates = emoji_candidates(app, query);
    if candidates.is_empty() {
        return;
    }
    crate::macos::composer::suggest();

    let down = take_plain_key(ui, Key::ArrowDown);
    let up = take_plain_key(ui, Key::ArrowUp);
    if down {
        app.emoji_selected = (app.emoji_selected + 1) % candidates.len();
    }
    if up {
        app.emoji_selected = (app.emoji_selected + candidates.len() - 1) % candidates.len();
    }
    app.emoji_selected = app.emoji_selected.min(candidates.len() - 1);
    let submit = take_plain_key(ui, Key::Enter) || take_plain_key(ui, Key::Tab);
    let mut picked = submit.then(|| candidates[app.emoji_selected].clone());
    let palette = app.palette;

    let list = widgets::raised(ui, &palette, suggestion_frame(&palette), |ui| {
        let row_height = 36.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, candidate) in candidates.iter().enumerate() {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
            if index == app.emoji_selected {
                ui.painter().rect_filled(
                    rect,
                    SUGGESTION_ROW_RADIUS,
                    palette.accent.gamma_multiply(0.18),
                );
                ui.painter().rect_stroke(
                    rect,
                    SUGGESTION_ROW_RADIUS,
                    Stroke::new(1.0, palette.accent),
                    egui::StrokeKind::Inside,
                );
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, SUGGESTION_ROW_RADIUS, palette.surface_hover);
            }

            let emoji = widgets::line(
                ui,
                candidate.emoji,
                theme::regular(22.0),
                palette.text,
                30.0,
                1,
            );
            emoji.paint(
                ui,
                pos2(rect.left() + 6.0, rect.center().y - emoji.size().y / 2.0),
                palette.text,
            );
            let shortcode = widgets::line(
                ui,
                &candidate.shortcode,
                theme::medium(13.0),
                palette.text,
                (rect.width() * 0.4).max(100.0),
                1,
            );
            let text_x = rect.left() + 42.0;
            shortcode.paint(
                ui,
                pos2(text_x, rect.center().y - shortcode.size().y / 2.0),
                palette.text,
            );
            let name_x = text_x + shortcode.size().x + 12.0;
            let name = widgets::line(
                ui,
                candidate.name,
                theme::regular(12.5),
                palette.secondary,
                (rect.right() - name_x - 8.0).max(0.0),
                1,
            );
            name.paint(
                ui,
                pos2(name_x, rect.center().y - name.size().y / 2.0),
                palette.secondary,
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.emoji_selected = index;
                picked = Some(candidate.clone());
            }
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(suggestion_list_id(), list.response.rect));
    strip_gap(ui);
    if let Some(candidate) = picked {
        app.actions.push(Action::InsertEmojiCompletion {
            emoji: candidate.emoji.to_owned(),
            start,
            end,
        });
    }
}

/// Where the chosen member's row was drawn, for interaction tests.
#[cfg(test)]
pub(crate) fn mention_row_test_id() -> egui::Id {
    egui::Id::unique("mention-selected-row")
}

/// How many members the mention list shows before it scrolls.
const MENTION_ROWS: usize = 5;

/// The scroll offset that brings row `selected` into a list showing `visible`
/// rows of `row_height`, moving as little as it can from `offset`.
fn reveal_row(selected: usize, visible: usize, row_height: f32, offset: f32) -> f32 {
    let top = selected as f32 * row_height;
    let bottom = top + row_height;
    let height = visible as f32 * row_height;
    if top < offset {
        top
    } else if bottom > offset + height {
        bottom - height
    } else {
        offset
    }
}

/// Group-member suggestions above the composer.
fn mention_picker(app: &mut App, ui: &mut egui::Ui, chat: &Chat, field: egui::Id) {
    let cursor = egui::TextEdit::load_state(ui.ctx(), field)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0)
        .unwrap_or_else(|| app.composer.chars().count());
    let Some((end, query)) = active_mention(&app.composer, app.mention_start, cursor) else {
        app.mention_start = None;
        return;
    };
    let start = app.mention_start.expect("checked above");
    let candidates = app.mention_candidates(chat, query);
    if candidates.is_empty() {
        return;
    }
    crate::macos::composer::suggest();
    let down = take_plain_key(ui, Key::ArrowDown);
    let up = take_plain_key(ui, Key::ArrowUp);
    if down {
        app.mention_selected = (app.mention_selected + 1) % candidates.len();
    }
    if up {
        app.mention_selected = (app.mention_selected + candidates.len() - 1) % candidates.len();
    }
    app.mention_selected = app.mention_selected.min(candidates.len() - 1);
    let submit = take_plain_key(ui, Key::Enter) || take_plain_key(ui, Key::Tab);
    let mut picked = submit.then(|| candidates[app.mention_selected].clone());
    let palette = app.palette;
    let everyone_alias = crate::mentions::everyone_alias(app.locale);

    // The list draws only the rows in view, so a row the keys pick off screen
    // cannot scroll itself in: the list scrolls to it instead.
    let offset_id = egui::Id::unique("mention-members-offset");
    let pointer_moved = ui.input(|input| input.pointer.is_moving());

    let list = widgets::raised(ui, &palette, suggestion_frame(&palette), |ui| {
        let row_height = 38.0;
        // `show_rows` places the rows with the spacing from outside its
        // closure: with any gap there, the rows it scrolls to sit lower than
        // the ones it draws.
        ui.spacing_mut().item_spacing.y = 0.0;
        let visible = candidates.len().min(MENTION_ROWS);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("mention-members")
            .max_height(row_height * visible as f32)
            .auto_shrink([false, true]);
        if down || up {
            let offset = ui
                .data(|data| data.get_temp::<f32>(offset_id))
                .unwrap_or(0.0);
            area = area.vertical_scroll_offset(reveal_row(
                app.mention_selected,
                visible,
                row_height,
                offset,
            ));
        }
        let output = area.show_rows(ui, row_height, candidates.len(), |ui, range| {
            for index in range {
                let (id, label) = &candidates[index];
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
                #[cfg(test)]
                if index == app.mention_selected {
                    ui.data_mut(|data| data.insert_temp(mention_row_test_id(), rect));
                }
                if index == app.mention_selected {
                    ui.painter()
                        .rect_filled(rect, SUGGESTION_ROW_RADIUS, palette.surface_hover);
                }
                let avatar = Rect::from_center_size(
                    pos2(rect.left() + 19.0, rect.center().y),
                    Vec2::splat(28.0),
                );
                let everyone = id == crate::mentions::ALL_ID;
                if everyone {
                    ui.painter().circle_filled(
                        avatar.center(),
                        avatar.width() / 2.0,
                        palette.avatar(crate::util::hue(id)),
                    );
                    theme::paint_icon(
                        ui,
                        Icon::Users,
                        avatar,
                        avatar.width() * 0.5,
                        Color32::WHITE,
                    );
                } else {
                    let picture = app.avatar(id);
                    widgets::paint_avatar(
                        ui,
                        &palette,
                        avatar,
                        label.trim_start_matches('~'),
                        id,
                        picture.as_deref(),
                    );
                }
                let detail = if everyone
                    && !everyone_alias.eq_ignore_ascii_case(crate::mentions::ALL_USER)
                {
                    everyone_alias.clone()
                } else {
                    crate::model::phone_of(id)
                        .map(crate::util::phone)
                        .unwrap_or_default()
                };
                let detail = widgets::line(
                    ui,
                    &detail,
                    theme::regular(11.5),
                    palette.secondary,
                    (rect.width() * 0.36).min(150.0),
                    1,
                );
                let name = widgets::line(
                    ui,
                    label,
                    theme::medium(13.5),
                    palette.text,
                    rect.width() - detail.size().x - 62.0,
                    1,
                );
                name.paint(
                    ui,
                    pos2(rect.left() + 40.0, rect.center().y - name.size().y / 2.0),
                    palette.text,
                );
                detail.paint(
                    ui,
                    pos2(
                        rect.right() - detail.size().x - 8.0,
                        rect.center().y - detail.size().y / 2.0,
                    ),
                    palette.secondary,
                );
                // Only a moving pointer takes the choice: one resting
                // over the list would take it back from the keys.
                if response.hovered() && pointer_moved {
                    app.mention_selected = index;
                }
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    picked = Some((id.clone(), label.clone()));
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(offset_id, output.state.clamped_offset().y));
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(suggestion_list_id(), list.response.rect));
    strip_gap(ui);
    if let Some((id, name)) = picked {
        app.actions.push(Action::InsertMention {
            id,
            name,
            start,
            end,
        });
    }
}

/// Review only while the composer can send its staged files.
fn reviewing_attachments(app: &App, chat: &Chat) -> bool {
    !app.pending.is_empty()
        && chat.can_send()
        && app.selection.is_none()
        && app.editing.is_none()
        && app.recording.is_none()
}

fn attachment_review(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> Option<bool> {
    if !reviewing_attachments(app, chat) {
        return None;
    }
    #[cfg(test)]
    if !app.window_attached {
        return Some(super::attachment_preview_fixture::bar(app, ui));
    }
    let panel = egui::Panel::bottom("attachment-review-strip")
        .show_separator_line(false)
        .resizable(false)
        .exact_size(68.)
        .frame(egui::Frame::NONE)
        .show(ui, |_| {});
    Some(super::attachment_preview::bar(
        app,
        super::bounds(panel.response.rect),
        ui.ctx().zoom_factor(),
    ))
}

fn review_stage(app: &mut App, ui: &mut egui::Ui) {
    #[cfg(test)]
    if !app.window_attached {
        return super::attachment_preview_fixture::show(app, ui);
    }
    if !egui::Popup::is_any_open(ui.ctx()) {
        super::attachment_preview::stage(super::bounds(ui.available_rect_before_wrap()), app);
    }
}

/// What the last keystroke typed, for the suggestion triggers.
#[derive(Clone, Copy, Default)]
struct EditKeys {
    typed_colon: bool,
    typed_at: bool,
    face_key: bool,
}

/// What follows an edit of the composer, whichever editor made it: the
/// typing presence, the suggestion triggers (a typed face, a closed
/// shortcode, `:` and `@`) and dropping a trigger the caret has left.
fn after_edit(app: &mut App, chat: &Chat, changed: bool, cursor: usize, keys: EditKeys) {
    let EditKeys {
        typed_colon,
        typed_at,
        face_key,
    } = keys;
    if changed {
        app.actions.push(Action::Composing {
            chat: chat.id.clone(),
            composing: true,
        });
        if face_key && let Some(face) = typed_face(&app.composer, cursor) {
            app.actions.push(face);
        } else if typed_colon && let Some(closed) = closed_shortcode(&app.composer, cursor) {
            app.actions.push(closed);
        } else if typed_colon && let Some(at) = standalone_trigger(&app.composer, cursor, ':') {
            app.picker = None;
            app.emoji_start = Some(at);
            app.emoji_selected = 0;
            app.mention_start = None;
        } else if typed_at
            && chat.is_group()
            && !chat.participants.is_empty()
            && let Some(at) = standalone_trigger(&app.composer, cursor, '@')
        {
            app.emoji_start = None;
            app.mention_start = Some(at);
            app.mention_selected = 0;
        } else if app.emoji_start.is_some() {
            app.emoji_selected = 0;
        }
    }
    if app.emoji_start.is_some() && active_emoji(&app.composer, app.emoji_start, cursor).is_none() {
        app.emoji_start = None;
    }
    if app.mention_start.is_some()
        && active_mention(&app.composer, app.mention_start, cursor).is_none()
    {
        app.mention_start = None;
    }
}

/// Draws the composer and queues sends with the originating account and selected mentions.
fn composer(
    app: &mut App,
    ui: &mut egui::Ui,
    chat: &Chat,
    review_send: Option<bool>,
) -> Option<f32> {
    let mut field = None;
    let palette = app.palette;
    let shown = egui::Panel::bottom("composer")
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 8,
                }),
        )
        .show(ui, |ui| {
            // An upload already under way stays cancellable while messages are
            // selected or if the chat turns read-only.
            upload_strips(app, ui, &chat.id);
            if let Some((selected_chat, selected)) = app.selection.clone()
                && selected_chat == chat.id
            {
                selection_bar(app, ui, &chat.id, &selected);
                return;
            }
            if app.blocklist.contains(&chat.id) {
                if app.recording.is_some() {
                    composer_field(ui, &palette, false, |ui| recording_strip(app, ui));
                }
                ui.vertical_centered(|ui| {
                    theme::text(ui, crate::i18n::gettext(app.locale, "You blocked this contact"), theme::regular(13.5), palette.secondary);
                    if let Some(control) = super::blocking::control(app, &chat.id)
                        && ui.add_enabled_ui(control.enabled, |ui| {
                            theme::soft_button(ui, &app.palette, Some(Icon::Ban), &control.text, false)
                        }).inner.tab_stop(Stop::Composer).clicked() {
                        app.actions.push(control.action);
                    };
                });
                return;
            }
            if !chat.can_send() {
                if chat.kind == crate::model::ChatKind::Broadcast {
                    // A channel we left says so; the rest are only read-only.
                    ui.vertical_centered(|ui| {
                        theme::text(
                            ui,
                            if chat.left {
                                crate::i18n::gettext(app.locale, "You left this channel")
                            } else {
                                crate::i18n::gettext(
                                    app.locale,
                                    "Channels are read-only in FS Whats",
                                )
                            }
                            .as_ref(),
                            theme::regular(13.5),
                            palette.secondary,
                        );
                    });
                    return;
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    // A group we left says so instead of blaming the admins:
                    // either we left it here, or the phone says we are no
                    // longer a member.
                    let ours = app.our_ids();
                    let left = chat.left
                        || (!ours.is_empty()
                            && !chat.participants.is_empty()
                            && !chat.lists_any(&ours));
                    if left {
                        theme::text(
                            ui,
                            crate::i18n::gettext(app.locale, "You left this group"),
                            theme::regular(13.5),
                            palette.secondary,
                        );
                    } else {
                        ui.horizontal(|ui| {
                            let width = 230.0;
                            ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                            // One sentence, so a language puts its words in its
                            // own order; "admins" keeps the accent.
                            let sentence = crate::i18n::gettext(
                                app.locale,
                                "Only {admins} can send messages",
                            );
                            let admins = crate::i18n::gettext(app.locale, "admins");
                            let (before, after) = sentence.split_once("{admins}").map_or(
                                (sentence.as_ref(), ""),
                                |(before, after)| (before, after),
                            );
                            for (part, font, color) in [
                                (before.trim_end(), theme::regular(13.5), palette.secondary),
                                (admins.as_ref(), theme::semibold(13.5), palette.accent),
                                (after.trim_start(), theme::regular(13.5), palette.secondary),
                            ] {
                                if !part.is_empty() {
                                    theme::text(ui, part, font, color);
                                }
                            }
                        });
                    }
                    ui.add_space(8.0);
                });
                return;
            }
            // A refused voice message waits in its own chat only.
            let unsent_voice = app
                .unsent_voice
                .as_ref()
                .filter(|(unsent, _)| *unsent == chat.id)
                .map(|(_, samples)| samples.len());
            if let Some(samples) = unsent_voice
                && app.editing.is_none()
            {
                unsent_voice_strip(app, ui, samples);
            }
            if app.editing.is_some() {
                edit_strip(app, ui);
            } else if let Some(reply_id) = app.reply_to.clone() {
                let quoted = app.reply_preview(&reply_id, &chat.id).cloned();
                match quoted {
                    Some(quoted) => reply_strip(app, ui, &quoted),
                    None if reply_id.chat.is_some() => {
                        // Losing the source page must never silently turn a
                        // private reply into an unquoted send. The worker
                        // resolves the original from the archive on Send.
                        let palette = app.palette;
                        let strip = widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
                            ui.set_width(ui.available_width().max(0.0));
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 40.0).max(0.0));
                                    widgets::rich_text(
                                        ui,
                                        &crate::i18n::gettext(app.locale, "Original group message unavailable"),
                                        theme::regular(12.5),
                                        palette.secondary,
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if theme::icon_button(
                                        ui, Icon::X, 16.0, palette.secondary, palette.text,
                                        crate::i18n::gettext(app.locale, "Cancel reply (Esc)").as_ref(),
                                    ).clicked() {
                                        app.actions.push(Action::CancelReply);
                                    }
                                });
                            });
                        });
                        ui.ctx().data_mut(|data| data.insert_temp(reply_strip_id(), strip.response.rect));
                        strip_gap(ui);
                    }
                    None => app.reply_to = None,
                }
            }
            // Nearest the pill, under a reply. A caption goes without one.
            if app.pending.is_empty() && app.recording.is_none() {
                link_preview_strip(app, ui);
            }
            app.prepare_composer_undo(ui.ctx());
            let id = composer_id();
            // AppKit's text view in a glass capsule, in a live window with
            // nothing over the composer. egui's editor stays the fallback.
            let native = app.recording.is_none() && crate::macos::composer::usable(app, egui::Popup::is_any_open(ui.ctx()));
            let native_edit = if native { native_edit(app, ui.ctx(), id) } else { None };
            let has_focus = ui.memory(|memory| memory.has_focus(id));
            let enter_sends = app.settings.enter_sends;
            let (typed_colon, typed_at, face_key) = ui.input(|input| {
                let typed = |needle: &str| {
                    input
                        .events
                        .iter()
                        .any(|event| matches!(event, egui::Event::Text(text) if text == needle))
                };
                (has_focus && typed(":"), has_focus && typed("@"),
                    has_focus && input.events.iter().any(|e| matches!(e, egui::Event::Text(t)
                        if t.ends_with(['D', ')', '(', 'P', 'O', '*']))))
            });
            let (typed_colon, typed_at, face_key) = native_edit
                .map_or((typed_colon, typed_at, face_key), |(_, keys, _)| {
                    (keys.typed_colon, keys.typed_at, keys.face_key)
                });
            if app.recording.is_some() {
                composer_field(ui, &palette, false, |ui| {
                    recording_strip(app, ui)
                });
                return;
            }
            emoji_suggestions(app, ui, id);
            mention_picker(app, ui, chat, id);
            // `consume_key(NONE, Enter)` also matches Shift+Enter. Check the
            // event modifiers directly. An active suggestion list consumes
            // plain Enter first when it has a selection.
            let send_key = has_focus
                && ui.input_mut(|input| {
                    let mut sent = false;
                    input.events.retain_mut(|event| {
                        // TextEdit accepts one return shortcut. Route both Mac
                        // line breaks through it to preserve selection and undo.
                        if let egui::Event::Key {
                            key: Key::Enter, pressed: true, modifiers, ..
                        } = event
                            && (*modifiers == Modifiers::ALT || *modifiers == Modifiers::SHIFT)
                        {
                            *modifiers = if enter_sends { Modifiers::SHIFT } else { Modifiers::NONE };
                            return true;
                        }
                        if sent {
                            return true;
                        }
                        let is_send = matches!(
                            event,
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.shift && !modifiers.alt
                                && (if enter_sends { !modifiers.command && !modifiers.ctrl } else { modifiers.command })
                        );
                        sent |= is_send;
                        !is_send
                    });
                    sent
                });
            let mut send_click = review_send.unwrap_or(false);
            let line_height = ui
                .painter()
                .layout_no_wrap("x".to_owned(), theme::regular(COMPOSER_SIZE), palette.text)
                .size()
                .y;
            // The native text's own line, once it has laid out.
            let native_metrics = native.then(crate::macos::composer::metrics).flatten();
            let line_height = native_metrics.map_or(line_height, |(_, line)| line);
            // Every control sits in a band as tall as a one-line field at the
            // bottom of the row, centred on it. The field grows to six lines
            // above that band, so the buttons stay beside its last line.
            // A one-line field, like the composer before the rounded field:
            // the text line with padding, the send button as tall as that.
            let line = (line_height + COMPOSER_PADDING)
                .round()
                .max(COMPOSER_CONTROL);
            let button_width = if review_send.is_some() { 0.0 } else { line };
            let view_once = app.editing.is_none()
                && (app.pending_supports_view_once() || app.pending_view_once);
            let view_once_width = if view_once { COMPOSER_CONTROL + ui.spacing().item_spacing.x } else { 0.0 };
            let field_margin = ((line - line_height) / 2.0).round().max(0.0);
            // The text edit is at least one unrounded font row tall, a
            // fraction above the galley's rounded line. Measured in those rows,
            // the scroll area shows its bar only past six lines.
            let min_text_height =
                ui.fonts_mut(|fonts| fonts.row_height(&theme::regular(COMPOSER_SIZE))).max(line_height);
            // Measure this frame's draft at the text column's width, so the
            // field and the panel holding it grow on the keystroke that wraps
            // a line rather than a frame later, which made them jump.
            let wrap_id = id.with("wrap");
            let text_height = if native {
                native_metrics.map_or(line_height, |(used, line)| used.clamp(line, line * 6.0))
            } else {
                ui.ctx()
                .data(|data| data.get_temp::<f32>(wrap_id))
                .map(|wrap| {
                    let format =
                        egui::TextFormat::simple(theme::regular(COMPOSER_SIZE), palette.text);
                    crate::markup::layout_editor(ui, &app.composer, &format, wrap, true)
                        .0
                        .size()
                        .y
                })
                // The text's own height last frame: the editor's box adds its margin.
                .or_else(|| {
                    ui.ctx()
                        .data(|data| data.get_temp::<Rect>(composer_text_id()))
                        .map(|painted| painted.height())
                })
                .unwrap_or(line_height)
                .clamp(min_text_height, min_text_height * 6.0)
            };
            let row_height = (text_height + 2.0 * field_margin).max(line);
            let pill = composer_field(ui, &palette, native, |ui| {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), row_height),
                Layout::left_to_right(Align::Max),
                |ui| {
                // The plus sits in the field's rounded left end, centred as
                // the send button is in the right one.
                ui.add_space((line / 2.0 - PLUS_EDGE / 2.0).max(0.0));
                if app.editing.is_none() {
                    let tools = last_line(ui, line, |ui| composer_icon(
                        ui,
                        native,
                        Icon::Plus,
                        22.0,
                        if app.composer_tools_open {
                            palette.accent
                        } else {
                            palette.secondary
                        },
                        palette.text,
                        &crate::i18n::gettext(app.locale, "Attach"),
                    ))
                    .tab_stop(Stop::Attach);
                    composer_tools_menu(app, chat, &tools);
                    // Plus and emoji sit close together, as a pair.
                    ui.add_space(COMPOSER_PAIR_GAP - ui.spacing().item_spacing.x);
                    let smile = last_line(ui, line, |ui| composer_icon(
                        ui,
                        native,
                        Icon::Smile,
                        22.0,
                        if app.picker.is_some() {
                            palette.accent
                        } else {
                            palette.secondary
                        },
                        palette.text,
                        crate::i18n::gettext(app.locale, "Emoji, GIFs, and stickers").as_ref(),
                    )).tab_stop(Stop::Emoji);
                    app.picker_anchor = Some(smile.rect);
                    if smile.clicked() {
                        if app.composer_tools_open {
                            app.actions.push(Action::SetComposerTools(false));
                        }
                        app.actions.push(Action::TogglePicker(PickerTab::Emoji));
                    }
                    // The text follows the pair as closely as the emoji
                    // follows the plus (the field's own left margin included).
                    ui.add_space(COMPOSER_TEXT_GAP - ui.spacing().item_spacing.x - 8.0);
                }
                // The send button closes the row, flush with the field's end.
                let field_width =
                    (ui.available_width() - button_width - view_once_width - ui.spacing().item_spacing.x).max(0.0);
                // The ink is centred on the controls, not the line box: the
                // span from a capital's top to a descender's bottom sits as far
                // from the field's top as from its bottom. Inter's box leaves
                // more room above the capitals than below the descenders, and
                // at fractional scales the glyphs round to the pixel grid off
                // centre in it. Measured at this scale, snapped to a pixel.
                let ink_middle = ink_middle(ui, line_height);
                let top = (row_height - line / 2.0 - (text_height - line_height) - ink_middle)
                    .round_to_pixels(ui.ctx().pixels_per_point())
                    .max(0.0);
                let bottom = (row_height - text_height - top).max(0.0);
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin {
                        left: 8,
                        right: 8,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.set_width((field_width - 16.0).max(0.0));
                        ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if native {
                            native_field(app, ui, chat, id, row_height, native_edit, EditKeys {
                                typed_colon, typed_at, face_key,
                            });
                            return;
                        }
                        // The scroll area clips the text. One as tall as the
                        // lines cut off the Arabic fallback, which is enlarged
                        // to read as large as Latin text and draws beyond its
                        // line, so it reaches into the padding around the text
                        // and the editor's margin keeps the lines in place.
                        let margin = Margin {
                            left: 0,
                            right: 0,
                            top: whole_points(top),
                            bottom: whole_points(bottom),
                        };
                        let overhang = f32::from(margin.top) + f32::from(margin.bottom);
                        ui.add_space(top - f32::from(margin.top));
                        // Grow from one to six lines, then scroll. The height
                        // is this frame's draft, measured above, rather than
                        // the scroll area's memory of the last frame.
                        egui::ScrollArea::vertical()
                            .id_salt("composer-scroll")
                            .max_height(text_height + overhang)
                            .min_scrolled_height(text_height + overhang)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // egui 0.37 gives a text field at least a widget's height
                                // and centres the text in it, which put the draft between
                                // pixels; the row is sized from the text itself.
                                ui.spacing_mut().interact_size.y = 0.0;
                                // Keep emoji in the buffer so character offsets match, then
                                // paint their color bitmaps over the transparent glyphs.
                                let mut clusters: Vec<(usize, usize, String)> = Vec::new();
                                let format = egui::TextFormat::simple(
                                    theme::regular(COMPOSER_SIZE),
                                    palette.text,
                                );
                                let composer_rtl = crate::bidi::base_rtl(&app.composer);
                                let mut layouter = |ui: &egui::Ui,
                                                    text: &dyn egui::TextBuffer,
                                                    wrap: f32| {
                                    let (galley, found) = crate::markup::layout_editor(
                                        ui,
                                        text.as_str(),
                                        &format,
                                        wrap,
                                        true,
                                    );
                                    clusters = found;
                                    galley
                                };
                                let wrap = ui.available_width();
                                ui.ctx().data_mut(|data| data.insert_temp(wrap_id, wrap));
                                let caret_before = egui::TextEdit::load_state(ui.ctx(), id)
                                    .and_then(|state| state.cursor.char_range());
                                let selection_before = caret_before.filter(|range| !range.is_empty());
                                let mut output = egui::TextEdit::multiline(&mut app.composer)
                                    .id(id)
                                    .frame(Frame::NONE.inner_margin(margin))
                                    .hint_text(
                                        egui::RichText::new(if app.pending.is_empty() {
                                            crate::i18n::gettext(app.locale, "Type a message")
                                                .into_owned()
                                        } else {
                                            crate::i18n::gettext(app.locale, "Add a caption")
                                                .into_owned()
                                        })
                                        .color(palette.dim)
                                        .font(theme::regular(COMPOSER_SIZE)),
                                    )
                                    .font(theme::regular(COMPOSER_SIZE))
                                    .text_color(palette.text)
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY)
                                    .align(egui::Align2([if composer_rtl {
                                        Align::RIGHT
                                    } else {
                                        Align::LEFT
                                    }, egui::Align::TOP]))
                                    .return_key(if enter_sends {
                                        Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                                    } else {
                                        Some(KeyboardShortcut::new(Modifiers::NONE, Key::Enter))
                                    })
                                    .layouter(&mut layouter)
                                    .show(ui);
                                // egui scrolls a moved caret's line box into view,
                                // which leaves out the margin the line's marks and
                                // descenders draw into. Scroll to the line with its
                                // margin instead, as egui would: on an edit or a
                                // caret move.
                                let ends = |range: egui::text::CCursorRange| {
                                    (range.primary.index, range.secondary.index)
                                };
                                if output.response.response.has_focus()
                                    && let Some(range) = output.cursor_range
                                    && (output.response.response.changed()
                                        || caret_before.is_some_and(|before| ends(before) != ends(range)))
                                {
                                    let caret = output
                                        .galley
                                        .pos_from_cursor(range.primary)
                                        .translate(output.galley_pos.to_vec2());
                                    ui.scroll_to_rect(
                                        Rect::from_min_max(
                                            egui::pos2(caret.left(), caret.top() - f32::from(margin.top)),
                                            egui::pos2(caret.right(), caret.bottom() + f32::from(margin.bottom)),
                                        ),
                                        None,
                                    );
                                }
                                // egui moves the caret on any pointer press, including a
                                // secondary click. A modal menu also disables the field.
                                // Keep the selection the menu acts on until it closes.
                                if (egui::Popup::is_id_open(ui.ctx(), id.with("popup"))
                                    || (ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Secondary))
                                        && output.response.response.contains_pointer()))
                                    && let Some(range) = selection_before
                                {
                                    output.state.cursor.set_char_range(Some(range));
                                    output.cursor_range = Some(range);
                                    egui::TextEdit::store_state(ui.ctx(), id, output.state.clone());
                                }
                                for (start, length, cluster) in &clusters {
                                    let Some(bounds) = fastframe_ui::bidi::char_bounds(
                                        &output.galley,
                                        *start,
                                        start + length,
                                    ) else {
                                        continue;
                                    };
                                    // Skip emoji clusters split across rows. An
                                    // emoji is drawn larger than the text, so
                                    // its own box is taller than a line.
                                    if bounds.height() > line_height * 2.5 {
                                        continue;
                                    }
                                    let rect = bounds.translate(output.galley_pos.to_vec2());
                                    fastframe_emoji::paint_cluster(ui, cluster, rect);
                                }
                                // The row was sized from last frame's text. When a
                                // keystroke wraps or unwraps a line, lay the frame
                                // out again instead of showing the field a frame
                                // late, which made it jump while typing.
                                // egui sizes the box before applying the keystroke,
                                // and text typed into an empty field reaches its
                                // galley a frame later still, so measure the
                                // edited draft itself.
                                let painted = Rect::from_min_size(
                                    output.galley_pos,
                                    output.galley.size(),
                                );
                                let measured = crate::markup::layout_editor(
                                    ui,
                                    &app.composer,
                                    &format,
                                    wrap,
                                    true,
                                )
                                .0
                                .size()
                                .y
                                .clamp(min_text_height, min_text_height * 6.0);
                                ui.ctx().data_mut(|data| {
                                    data.insert_temp(composer_text_id(), painted);
                                });
                                if (measured - text_height).abs() > 0.5 {
                                    ui.ctx().request_discard("composer height changed");
                                }
                                let response = output.response.response.clone().tab_stop(Stop::Composer);
                                let label = crate::i18n::gettext(app.locale, "Message");
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_label(label.as_ref()));
                                let keyboard_menu = response.has_focus()
                                    && ui.input_mut(|input| super::keys::take_exact(input, Modifiers::SHIFT, Key::F10));
                                let menu_id = egui::Popup::default_response_id(&response);
                                // The first popup pass only measures its items.
                                let focus_pending_id = menu_id.with("focus-pending");
                                if keyboard_menu {
                                    egui::Popup::open_id(ui.ctx(), menu_id);
                                    ui.ctx().data_mut(|data| data.insert_temp(focus_pending_id, true));
                                }
                                let mut menu = egui::Popup::context_menu(&response);
                                // Keyboard opening has no saved pointer position.
                                if !response.secondary_clicked() && egui::Popup::position_of_id(ui.ctx(), menu_id).is_none() {
                                    menu = menu.at_position(response.rect.left_bottom());
                                }
                                let mut first_item = None;
                                let shown_menu = menu.show(|ui| {
                                    use crate::model::ComposerFormat;
                                    let range = output.state.cursor.char_range().map(|range| range.as_sorted_char_range());
                                    let selected = range.as_ref().is_some_and(|range| !range.is_empty());
                                    let (start, end) = range.as_ref().map_or((0, 0), |range| (range.start.0, range.end.0));
                                    for (enabled, label, action) in [
                                        (selected, crate::i18n::gettext(app.locale, "Cut"), Action::CutComposer { start, end }),
                                        (selected, crate::i18n::gettext(app.locale, "Copy"), Action::CopyComposer { start, end }),
                                        (true, crate::i18n::gettext(app.locale, "Select all"), Action::SelectComposerAll),
                                        (true, crate::i18n::gettext(app.locale, "Paste"), Action::PasteComposer),
                                    ] {
                                        let button = ui.add_enabled(enabled, egui::Button::new(label));
                                        if enabled && first_item.is_none() {
                                            first_item = Some(button.id);
                                        }
                                        if button.clicked() {
                                            app.actions.push(action);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    ui.add_enabled_ui(selected, |ui| {
                                        for (format, label) in [
                                            (ComposerFormat::Bold, crate::i18n::gettext(app.locale, "Bold")),
                                            (ComposerFormat::Italic, crate::i18n::gettext(app.locale, "Italic")),
                                            (ComposerFormat::Strikethrough, crate::i18n::gettext(app.locale, "Strikethrough")),
                                            (ComposerFormat::Monospace, crate::i18n::gettext(app.locale, "Monospace")),
                                        ] {
                                            let button = ui.button(label);
                                            if first_item.is_none() && ui.is_visible() {
                                                first_item = Some(button.id);
                                            }
                                            if button.clicked() {
                                                if let Some(range) = &range {
                                                    app.actions.push(Action::FormatComposer { format, start: range.start.0, end: range.end.0 });
                                                }
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                                let focus_pending = ui.ctx().data(|data| data.get_temp::<bool>(focus_pending_id));
                                if let Some(menu) = shown_menu {
                                    if focus_pending.is_some() {
                                        ui.memory_mut(|memory| memory.set_modal_layer(menu.response.layer_id));
                                    }
                                    if focus_pending == Some(true) && let Some(first) = first_item {
                                        ui.memory_mut(|memory| memory.request_focus(first));
                                        ui.ctx().data_mut(|data| data.insert_temp(focus_pending_id, false));
                                    }
                                }
                                if !egui::Popup::is_id_open(ui.ctx(), menu_id) && focus_pending.is_some() {
                                    ui.ctx().data_mut(|data| data.remove::<bool>(focus_pending_id));
                                    if !ui.input(|input| input.pointer.any_pressed() || input.pointer.any_click()) {
                                        response.request_focus();
                                    }
                                }
                                let cursor = output
                                    .cursor_range
                                    .map(|range| range.primary.index.0)
                                    .unwrap_or_else(|| app.composer.chars().count());
                                after_edit(
                                    app,
                                    chat,
                                    response.changed(),
                                    cursor,
                                    EditKeys { typed_colon, typed_at, face_key },
                                );
                                // The composer waits for the image preview to
                                // close before taking focus back.
                                if app.focus_composer
                                    && app.image_preview.is_none()
                                    && app.sticker_view.is_none()
                                {
                                    app.focus_composer = false;
                                    response.request_focus();
                                }
                            });
                        ui.add_space(bottom - f32::from(margin.bottom));
                        });
                    });
                if view_once
                    && last_line(ui, line, |ui| view_once_button(app, ui, native))
                        .tab_stop(Stop::ViewOnce)
                        .clicked()
                {
                    app.actions.push(Action::SetPendingViewOnce(!app.pending_view_once));
                }
                let ready = !app.composer.trim().is_empty()
                    || !app.pending.is_empty()
                    || (unsent_voice.is_some() && app.editing.is_none());
                let (fill, hover, icon) = if ready {
                    (palette.accent, palette.accent_hover, palette.on_accent)
                } else {
                    (palette.surface, palette.surface_hover, palette.dim)
                };
                if review_send.is_none() {
                last_line(ui, line, |ui| if !ready && app.editing.is_none() {
                    // An empty composer changes the send button to record.
                    if composer_circle(
                        ui,
                        native,
                        Icon::Mic,
                        button_width,
                        fill,
                        hover,
                        palette.secondary,
                        crate::i18n::gettext(app.locale, "Record a voice message").as_ref(),
                    )
                    .tab_stop(Stop::Send)
                    .clicked()
                    {
                        app.actions.push(Action::StartRecording);
                    }
                } else {
                    let icon_kind = if app.editing.is_some() {
                        Icon::Check
                    } else {
                        Icon::Send
                    };
                    if composer_circle(
                        ui,
                        native,
                        icon_kind,
                        button_width,
                        fill,
                        hover,
                        icon,
                        crate::i18n::gettext(app.locale, "Send").as_ref(),
                    )
                        .tab_stop(Stop::Send)
                        .clicked()
                    {
                        send_click = true;
                    }
                });
                }
            },
                    );
                });
            field = Some(pill.response.rect);
            ui.ctx()
                .data_mut(|data| data.insert_temp(composer_pill_id(), pill.response.rect));
            if native
                && let Some(text) = ui
                    .ctx()
                    .data_mut(|data| {
                        let text = data.get_temp::<Rect>(native_text_id());
                        data.remove::<Rect>(native_text_id());
                        text
                    })
            {
                let hint = if app.pending.is_empty() {
                    crate::i18n::gettext(app.locale, "Type a message")
                } else {
                    crate::i18n::gettext(app.locale, "Add a caption")
                };
                crate::macos::composer::place(
                    crate::macos::composer::Placement {
                        pill: super::bounds(pill.response.rect),
                        text: super::bounds(text),
                        inset: field_margin,
                        radius: f32::from(COMPOSER_RADIUS),
                        font: COMPOSER_SIZE,
                        hint: hint.into_owned(),
                        label: crate::i18n::gettext(app.locale, "Message").into_owned(),
                        menu: [
                            crate::i18n::gettext(app.locale, "Bold").into_owned(),
                            crate::i18n::gettext(app.locale, "Italic").into_owned(),
                            crate::i18n::gettext(app.locale, "Strikethrough").into_owned(),
                            crate::i18n::gettext(app.locale, "Monospace").into_owned(),
                        ],
                        ink: palette.text.to_srgba_unmultiplied(),
                        dim: palette.dim.to_srgba_unmultiplied(),
                        accent: palette.accent.to_srgba_unmultiplied(),
                        enter_sends,
                        generation: app.composer_owner_key(),
                        ring_width: theme::FOCUS_STROKE_WIDTH,
                    },
                );
            }
            if (send_key || send_click)
                && (!app.composer.trim().is_empty() || !app.pending.is_empty())
            {
                let text = std::mem::take(&mut app.composer);
                if app.pending.is_empty() {
                    app.actions.push(Action::SendText {
                        chat: chat.id.clone(),
                        text,
                        quoting: app.reply_to.clone(),
                    });
                } else {
                    app.actions.push(Action::SendPending {
                        account: app.account().id.clone(),
                        mentions: app.composer_mentions(),
                        chat: chat.id.clone(),
                        caption: text,
                    });
                }
                app.focus_composer = true;
            } else if (send_key || send_click) && unsent_voice.is_some() && app.editing.is_none() {
                // An empty composer with a refused voice message: Send tries
                // that message again.
                app.actions.push(Action::SendRecording);
                app.focus_composer = true;
            }
            if app.settings.show_shortcut_hints && review_send.is_none() {
                let hint_text = if enter_sends {
                    crate::i18n::gettext(app.locale, "Enter sends · Shift+Enter for a new line · *bold* _italic_ ~strike~ · Ctrl+V pastes a picture")
                } else {
                    crate::i18n::gettext(app.locale, "Ctrl+Enter sends · *bold* _italic_ ~strike~ · Ctrl+V pastes a picture")
                };
                let hint = super::keys::label(hint_text.as_ref());
                ui.add_space(2.0);
                // The native history draws this row itself (above the messages);
                // egui only lays it out and keeps its widgets' places.
                let native_hint = crate::macos::history::covering();
                let hint_top = ui.cursor().top();
                let mut close_rect = egui::Rect::NOTHING;
                let mut keys_rect = egui::Rect::NOTHING;
                ui.horizontal(|ui| {
                    if native_hint {
                        ui.set_invisible();
                    }
                    let close = theme::icon_button(
                        ui,
                        Icon::X,
                        13.0,
                        palette.dim,
                        palette.secondary,
                        crate::i18n::gettext(app.locale, "Hide shortcut hints (bring them back from Keyboard shortcuts)").as_ref(),
                    );
                    close_rect = close.rect;
                    if close.clicked() {
                        app.actions.push(Action::SetShortcutHints(false));
                    }
                    theme::text(ui, &hint, theme::regular(11.0), palette.dim);
                    // Open the shortcut list without consuming typed `?`.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let keys = theme::icon_button(
                            ui,
                            Icon::Keyboard,
                            13.0,
                            palette.dim,
                            palette.secondary,
                            &crate::i18n::gettext(app.locale, "All shortcuts ({})")
                                .replace("{}", &super::keys::label("Ctrl+/")),
                        );
                        keys_rect = keys.rect;
                        if keys.clicked() {
                            app.actions.push(Action::ShowDialog(Dialog::Shortcuts));
                        }
                    });
                });
                if native_hint {
                    crate::macos::history::hint(crate::macos::history::Hint {
                        row: super::bounds(egui::Rect::from_min_max(
                            pos2(ui.max_rect().left(), hint_top),
                            pos2(ui.max_rect().right(), ui.min_rect().bottom()),
                        )),
                        close: super::bounds(close_rect),
                        keys: super::bounds(keys_rect),
                        text: hint.to_string(),
                        color: palette.dim.to_srgba_unmultiplied(),
                    });
                }
            }
        });
    // A bottom panel is placed from last frame's height. When the composer
    // grows or shrinks, lay the frame out again so it never shows the field
    // hanging below the window or a gap above it for a frame.
    let height = shown.response.rect.height();
    let height_id = egui::Id::unique("composer-panel-height");
    let previous = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<f32>(height_id);
        data.insert_temp(height_id, height);
        previous
    });
    if previous.is_some_and(|previous| (previous - height).abs() > 0.5) {
        ui.ctx().request_discard("composer height changed");
    }
    // Toasts sit above the composer so they never cover its buttons.
    ui.ctx()
        .data_mut(|data| data.insert_temp(super::composer_rect_id(), shown.response.rect));
    // Never draw through a reply, upload, link preview or selection bar.
    field
        .filter(|r| {
            crate::macos::history::covering() && (r.top() - shown.response.rect.top()).abs() < 2.0
        })
        .map(|r| r.bottom())
}

/// Corner radius of the composer's rounded field.
const COMPOSER_RADIUS: u8 = 24;
/// Padding around the text of a one-line composer row. The row, and the send
/// and record button, are one text line plus this; the controls are centred
/// on it.
const COMPOSER_PADDING: f32 = 14.0;
/// Height of the plus and emoji buttons: a row is never shorter, or they
/// would stretch it and pull the text off its centre.
const COMPOSER_CONTROL: f32 = 36.0;
/// Space between the composer's rounded field and the buttons at its ends.
const COMPOSER_INSET: i8 = 3;
/// Space between the plus and emoji buttons' hit areas. Each area pads its
/// 22-point icon by six points a side, so this leaves eight between the
/// icons, a pair.
const COMPOSER_PAIR_GAP: f32 = -4.0;
/// From the emoji button's edge to the text. The plus's glyph leaves more of
/// its box empty than the round emoji's, so this is wider than the pair's
/// gap: at it, the text starts as far from the emoji's ink as the emoji
/// starts from the plus's.
pub(crate) const COMPOSER_TEXT_GAP: f32 = 6.0;
/// Width of the plus button: its 22-point icon and `icon_button`'s padding.
const PLUS_EDGE: f32 = 34.0;

/// The message field.
pub(crate) fn composer_id() -> egui::Id {
    egui::Id::unique("composer-text")
}

/// Where the composer's text was painted in the frame's last pass, for
/// layout tests.
pub(crate) fn composer_text_id() -> egui::Id {
    egui::Id::unique("composer-text-rect")
}

/// Where the composer's rounded field was drawn, for layout tests.
pub(crate) fn composer_pill_id() -> egui::Id {
    egui::Id::unique("composer-pill")
}

/// The open chat's message list scroll offset and viewport height, as
/// `(offset.y, height)`, as of its last frame: for tests that need them
/// precisely. `App::at_bottom` covers ordinary UI checks.
#[cfg(test)]
pub(crate) fn scroll_metrics_id(chat: &ChatId) -> egui::Id {
    egui::Id::unique(("message-scroll-metrics", chat))
}

/// `points` rounded down to whole points, for an editor's [`Margin`].
fn whole_points(points: f32) -> i8 {
    points.floor().clamp(0.0, f32::from(i8::MAX)) as i8
}

/// How far below the top of a composer text row the middle of its ink sits,
/// at this scale: halfway from a capital's top to a descender's bottom.
fn ink_middle(ui: &egui::Ui, line_height: f32) -> f32 {
    let format = egui::TextFormat::simple(theme::regular(COMPOSER_SIZE), Color32::WHITE);
    let (galley, _) = crate::markup::layout_editor(ui, "Hy", &format, f32::INFINITY, true);
    widgets::ink_middle(&galley).unwrap_or(line_height / 2.0)
}

/// Lays out a control centred in the composer's last-line band, however
/// tall the draft has grown, so every control shares one vertical centre.
fn last_line<R>(ui: &mut egui::Ui, line: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(0.0, line), Layout::left_to_right(Align::Center), add)
        .inner
}

fn composer_field<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    native: bool,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    // AppKit's capsule is the system's glass: nothing of ours under it.
    if native {
        return composer_pill(palette)
            .fill(Color32::TRANSPARENT)
            .show(ui, add);
    }
    // While a menu covers the native editor, keep its contrast and shadow.
    // The native history owns the live blur, including the lower fade.
    let shadow = ui.painter().add(egui::Shape::Noop);
    let pill = composer_pill(palette).show(ui, add);
    ui.painter().set(
        shadow,
        chat_glass_shadow(
            palette,
            pill.response.rect,
            CornerRadius::same(COMPOSER_RADIUS),
        ),
    );
    pill
}

/// Where AppKit's text sits in the capsule this frame, for `place`.
fn native_text_id() -> egui::Id {
    egui::Id::unique("composer-native-text")
}

/// The slot of AppKit's text. egui keeps the focus id, the Tab stop and the
/// click that moves focus; the text, its caret and its keys are AppKit's.
fn native_field(
    app: &mut App,
    ui: &mut egui::Ui,
    chat: &Chat,
    id: egui::Id,
    row_height: f32,
    edit: Option<(bool, EditKeys, usize)>,
    keys: EditKeys,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::hover());
    let response = ui
        .interact(rect, id, Sense::click())
        .tab_stop(Stop::Composer);
    ui.ctx()
        .data_mut(|data| data.insert_temp(native_text_id(), rect));
    // A press anywhere else in egui lets the text go, as egui's editor does.
    if response.clicked_elsewhere() && response.has_focus() {
        response.surrender_focus();
    }
    let ctx = ui.ctx().clone();
    // The context menu's Bold, Italic, Strikethrough and Monospace.
    let range = egui::TextEdit::load_state(&ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.as_sorted_char_range());
    for kind in crate::macos::composer::take_formats() {
        use crate::model::ComposerFormat;
        let format = [
            ComposerFormat::Bold,
            ComposerFormat::Italic,
            ComposerFormat::Strikethrough,
            ComposerFormat::Monospace,
        ][usize::from(kind.min(3))];
        if let Some(range) = &range
            && !range.is_empty()
        {
            app.actions.push(Action::FormatComposer {
                format,
                start: range.start.0,
                end: range.end.0,
            });
        }
    }
    let cursor = edit.map_or_else(
        || {
            egui::TextEdit::load_state(&ctx, id)
                .and_then(|state| state.cursor.char_range())
                .map(|range| range.primary.index.0)
                .unwrap_or_else(|| app.composer.chars().count())
        },
        |(_, _, caret)| caret,
    );
    after_edit(
        app,
        chat,
        edit.is_some_and(|(changed, ..)| changed),
        cursor,
        keys,
    );
    // The composer waits for the image preview to close before taking focus.
    if app.focus_composer && app.image_preview.is_none() && app.sticker_view.is_none() {
        app.focus_composer = false;
        response.request_focus();
    }
}

/// Whether the keyboard, not the pointer, put focus on this button.
fn composer_ring(ctx: &egui::Context, response: &egui::Response) -> bool {
    ctx.data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    }) && response.has_focus()
}

/// An icon button of the composer. In AppKit's capsule only its slot is
/// allocated here, with the Tab stop, hover and click; the capsule draws the
/// picture, the ring and the tooltip.
#[allow(clippy::too_many_arguments)]
fn composer_icon(
    ui: &mut egui::Ui,
    native: bool,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    tooltip: &str,
) -> egui::Response {
    if !native {
        return theme::icon_button(ui, icon, size, color, hover, tooltip);
    }
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(size + theme::ICON_BUTTON_PAD), Sense::click());
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, Rect::NOTHING, 0.0);
    #[cfg(any(test, feature = "demo"))]
    crate::ui::focus::name_button(ui.ctx(), tooltip, response.id);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    crate::macos::composer::describe_button(crate::macos::composer::ButtonSpec {
        rect: super::bounds(rect),
        ink: if response.hovered() || response.has_focus() {
            hover
        } else {
            color
        }
        .to_srgba_unmultiplied(),
        fill: [0; 4],
        circle: false,
        ring: composer_ring(ui.ctx(), &response),
        size,
        tooltip: tooltip.to_owned(),
        icon: icon.bytes(),
    });
    response
}

/// The round filled button at the end of the composer (send, record).
#[allow(clippy::too_many_arguments)]
fn composer_circle(
    ui: &mut egui::Ui,
    native: bool,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> egui::Response {
    if !native {
        return theme::circle_button(ui, icon, diameter, fill, fill_hover, icon_color, tooltip);
    }
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, Rect::NOTHING, 0.0);
    #[cfg(any(test, feature = "demo"))]
    crate::ui::focus::name_button(ui.ctx(), tooltip, response.id);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    crate::macos::composer::describe_button(crate::macos::composer::ButtonSpec {
        rect: super::bounds(rect),
        ink: icon_color.to_srgba_unmultiplied(),
        fill: if response.hovered() || response.has_focus() {
            fill_hover
        } else {
            fill
        }
        .to_srgba_unmultiplied(),
        circle: true,
        ring: composer_ring(ui.ctx(), &response),
        size: diameter * 0.46,
        tooltip: tooltip.to_owned(),
        icon: icon.bytes(),
    });
    response
}

/// Translate the text view's shortcuts at the boundary with the existing
/// window key handler. A letter forwarded from the list belongs to the
/// focused native editor, not to the window shortcuts.
pub fn composer_input(ctx: &egui::Context, input: &mut egui::RawInput) {
    use crate::macos::composer::{self, Key as NativeKey};
    let Some((keys, paste)) = composer::take_input() else {
        return;
    };
    if ctx.memory(|memory| memory.has_focus(composer_id())) {
        input.events.retain(|event| {
            if let egui::Event::Text(text) = event {
                composer::insert(text);
                false
            } else {
                true
            }
        });
    }
    for event in keys {
        let key = match event.key {
            NativeKey::ArrowUp => Key::ArrowUp,
            NativeKey::ArrowDown => Key::ArrowDown,
            NativeKey::Enter => Key::Enter,
            NativeKey::Escape => Key::Escape,
            NativeKey::Tab => Key::Tab,
        };
        for pressed in [true, false] {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers {
                    shift: event.shift,
                    ctrl: event.ctrl,
                    alt: event.alt,
                    command: event.command,
                    mac_cmd: event.command,
                },
            });
        }
    }
    if paste {
        input.events.push(egui::Event::Paste(String::new()));
    }
}

/// Submit the final focus and any selection changed by a window action
/// after layout. The native adapter owns UTF-16 conversion and draft identity.
pub fn sync_composer(app: &App, ctx: &egui::Context, host: crate::macos::WindowHost<'_>) {
    let id = composer_id();
    let wanted = egui::TextEdit::load_state(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map(|range| (range.primary.index.0, range.secondary.index.0));
    crate::macos::composer::sync(
        app,
        ctx.pixels_per_point(),
        egui::Popup::is_any_open(ctx),
        ctx.memory(|m| m.has_focus(id)),
        wanted,
        host,
    );
}

/// Takes what AppKit's text reported since the last frame: the draft it
/// holds, the caret into egui's text state (what every action that reads the
/// caret uses) and what the keystroke typed. `None` when nothing changed,
/// else `(edited, typed keys, caret)`.
fn native_edit(
    app: &mut App,
    ctx: &egui::Context,
    id: egui::Id,
) -> Option<(bool, EditKeys, usize)> {
    let (gained, lost) = crate::macos::composer::take_focus();
    if lost && ctx.memory(|memory| memory.has_focus(id)) {
        ctx.memory_mut(|memory| memory.surrender_focus(id));
    }
    if gained {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
    let (edit, (from, to)) = crate::macos::composer::take_edit(app)?;
    let mut keys = EditKeys::default();
    if edit.changed {
        let typed = crate::macos::composer::inserted(&app.composer, &edit.text);
        keys = EditKeys {
            typed_colon: typed == ":",
            typed_at: typed == "@",
            face_key: typed.ends_with(['D', ')', '(', 'P', 'O', '*']),
        };
        app.composer = edit.text;
    }
    // The caret is the end the selection grew toward, which a caret is.
    crate::app::EventHost::select(ctx, from, to);
    Some((edit.changed, keys, to))
}

/// The rounded field that holds the composer's controls, or the recorder.
fn composer_pill(palette: &Palette) -> Frame {
    Frame::new()
        .fill(chat_glass_fill(palette))
        .corner_radius(CornerRadius::same(COMPOSER_RADIUS))
        // The end buttons are inset by as much at the sides as above and
        // below, so they sit evenly in the rounded ends.
        .inner_margin(Margin {
            left: COMPOSER_INSET,
            right: COMPOSER_INSET,
            top: COMPOSER_INSET,
            bottom: COMPOSER_INSET,
        })
}

/// The plus menu beside the composer: send files, take a photo, send
/// documents or a location, or create a poll.
fn composer_tools_menu(app: &mut App, chat: &Chat, plus: &egui::Response) {
    let id = plus.id.with("composer-tools");
    let mut open = app.composer_tools_open;
    let picker_open = app.picker.is_some();
    if plus.clicked() {
        open = !open;
        if open && picker_open {
            app.actions.push(Action::ClosePicker);
        }
    }
    let mut draw_open = open;
    if draw_open && !picker_open {
        egui::Popup::menu(plus)
            .id(id)
            .open_bool(&mut draw_open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .width(190.0)
            .frame(widgets::menu_frame(&app.palette))
            .show(|ui| {
                let send_files = crate::i18n::gettext(app.locale, "Send files");
                if widgets::menu_item(ui, &app.palette, Some(Icon::Paperclip), &send_files) {
                    app.actions.push(Action::Attach { documents: false });
                }
                // The camera opens over the window, its photo staged here.
                let take_photo = crate::i18n::gettext(app.locale, "Take photo");
                if widgets::menu_item(ui, &app.palette, Some(Icon::Camera), &take_photo) {
                    app.actions.push(Action::OpenCamera);
                }
                // Pictures picked here keep their own bytes instead of
                // becoming compressed photos.
                let document = crate::i18n::gettext(app.locale, "Send as document");
                if widgets::menu_item(ui, &app.palette, Some(Icon::FileText), &document) {
                    app.actions.push(Action::Attach { documents: true });
                }
                let send_location = crate::i18n::gettext(app.locale, "Send location");
                if widgets::menu_item(ui, &app.palette, Some(Icon::MapPin), &send_location) {
                    app.actions
                        .push(Action::ShowDialog(Dialog::SendLocation(chat.id.clone())));
                }
                let create_poll = crate::i18n::gettext(app.locale, "Create poll");
                if widgets::menu_item(ui, &app.palette, Some(Icon::ListChecks), &create_poll) {
                    app.actions
                        .push(Action::ShowDialog(Dialog::CreatePoll(chat.id.clone())));
                }
            });
    }
    if draw_open != app.composer_tools_open {
        app.actions.push(Action::SetComposerTools(draw_open));
    }
}

/// Offers a refused voice message for another try, or to discard it.
/// From a strip above the composer (reply, edit, unsent voice) to the field
/// it belongs to: close enough to read as one piece.
pub(crate) const STRIP_GAP: f32 = 3.0;

/// Leaves [`STRIP_GAP`] below a strip, the layout's own spacing included.
fn strip_gap(ui: &mut egui::Ui) {
    ui.add_space(STRIP_GAP - ui.spacing().item_spacing.y);
}

/// Corner radius of the strips above the composer and of its suggestion
/// lists: rounder than a bubble, closer to the composer's own ends.
const STRIP_RADIUS: u8 = 16;

/// The frame of a strip above the composer (reply, edit, unsent voice).
/// Like the composer it takes the incoming bubble's colour, which in the
/// light theme is white on the chat rather than the grey interface surface.
/// Its content starts 14 points in, so a reply's accent bar lines up with
/// the composer's plus below it.
fn strip_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.bubble_in)
        .corner_radius(CornerRadius::same(STRIP_RADIUS))
        .inner_margin(Margin {
            left: 14,
            right: 10,
            top: 6,
            bottom: 6,
        })
}

/// The emoji and @mention suggestion lists, raised above the composer like
/// the strips, with the same fill and corners.
fn suggestion_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.bubble_in)
        .corner_radius(CornerRadius::same(STRIP_RADIUS))
        .inner_margin(Margin::same(SUGGESTION_INSET))
}

/// Space between a suggestion list's edge and its rows.
const SUGGESTION_INSET: i8 = 4;
/// A suggestion row's corners, concentric with the list's.
const SUGGESTION_ROW_RADIUS: f32 = (STRIP_RADIUS as i8 - SUGGESTION_INSET) as f32;

fn unsent_voice_strip(app: &mut App, ui: &mut egui::Ui, samples: usize) {
    let palette = app.palette;
    let seconds = (samples as f64 / f64::from(crate::voice::RATE))
        .round()
        .max(1.0) as u32;
    let label = crate::i18n::gettext(app.locale, "Voice message ({duration}) not sent")
        .replace("{duration}", &crate::util::duration(seconds));
    let discard = crate::i18n::gettext(app.locale, "Discard voice message");
    widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::Mic, 16.0, palette.danger);
            theme::text(ui, &label, theme::semibold(12.5), palette.danger);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = theme::icon_button(
                    ui,
                    Icon::X,
                    16.0,
                    palette.secondary,
                    palette.text,
                    discard.as_ref(),
                );
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique("unsent-voice-discard"), button.rect)
                });
                if button.clicked() {
                    app.actions.push(Action::DiscardUnsentVoice);
                }
            });
        });
    });
    strip_gap(ui);
}

/// One strip per file going out from this chat, with how much has gone, how
/// long the rest should take, and a button to stop it.
fn upload_strips(app: &mut App, ui: &mut egui::Ui, chat: &str) {
    let palette = app.palette;
    let cancel = crate::i18n::gettext(app.locale, "Cancel sending {name}");
    let mut cancelled = None;
    for upload in app.uploads.iter().filter(|upload| upload.chat == chat) {
        let name = if upload.name.is_empty() {
            crate::i18n::gettext(app.locale, "Photo").into_owned()
        } else {
            upload.name.clone()
        };
        let label = crate::i18n::gettext(app.locale, "Sending {name}").replace("{name}", &name);
        let cancel = cancel.replace("{name}", &name);
        let amount = match upload.seconds_left {
            Some(seconds) => format!(
                "{}% · {}",
                upload.percent,
                crate::i18n::gettext(app.locale, "{time} left")
                    .replace("{time}", &crate::util::duration(seconds))
            ),
            None => format!("{}%", upload.percent),
        };
        // Before it is prepared nothing has gone, and how long that takes is unknown.
        let fraction = (upload.percent > 0).then(|| f32::from(upload.percent) / 100.0);
        let _strip = widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::progress(ui, 16.0, fraction, palette.accent);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = theme::icon_button(
                        ui,
                        Icon::X,
                        16.0,
                        palette.secondary,
                        palette.text,
                        &cancel,
                    );
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            egui::Id::unique(("upload-cancel", upload.id)),
                            button.rect,
                        )
                    });
                    if button.clicked() {
                        cancelled = Some(upload.id);
                    }
                    theme::text(
                        ui,
                        amount,
                        theme::tabular(fastframe_fonts::Weight::Regular, 12.5),
                        palette.secondary,
                    );
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        theme::text(ui, &label, theme::semibold(12.5), palette.text);
                    });
                });
            });
        });
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("upload-strip", upload.id)),
                _strip.response.rect,
            )
        });
        strip_gap(ui);
    }
    if let Some(id) = cancelled {
        app.actions.push(Action::CancelUpload(id));
    }
}

fn edit_strip(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::Pencil, 16.0, palette.accent);
            theme::text(
                ui,
                crate::i18n::gettext(app.locale, "Editing message"),
                theme::semibold(12.5),
                palette.accent,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(
                    ui,
                    Icon::X,
                    16.0,
                    palette.secondary,
                    palette.text,
                    crate::i18n::gettext(app.locale, "Stop editing (Esc)").as_ref(),
                )
                .clicked()
                {
                    app.actions.push(Action::CancelEdit);
                }
            });
        });
    });
    strip_gap(ui);
}

fn reply_strip(app: &mut App, ui: &mut egui::Ui, quoted: &Message) {
    let palette = app.palette;
    let who = if quoted.from_me {
        crate::i18n::gettext(app.locale, "You").into_owned()
    } else {
        app.display_name_or(&quoted.sender, quoted.sender_name.as_deref())
    };
    let summary = markup::plain(&quoted.summary_in(app.locale), &app.mention_list(quoted));
    let strip = widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
        ui.set_width(ui.available_width().max(0.0));
        ui.horizontal(|ui| {
            let (bar, _) = ui.allocate_exact_size(vec2(3.0, 34.0), Sense::hover());
            ui.painter().rect_filled(bar, 2.0, palette.accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.set_max_width((ui.available_width() - 40.0).max(0.0));
                widgets::rich_text(
                    ui,
                    &crate::i18n::gettext(app.locale, "Replying to {who}").replace("{who}", &who),
                    theme::semibold(12.5),
                    palette.accent,
                );
                widgets::rich_text(ui, &summary, theme::regular(12.5), palette.secondary);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(
                    ui,
                    Icon::X,
                    16.0,
                    palette.secondary,
                    palette.text,
                    crate::i18n::gettext(app.locale, "Cancel reply (Esc)").as_ref(),
                )
                .clicked()
                {
                    app.actions.push(Action::CancelReply);
                }
            });
        });
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(reply_strip_id(), strip.response.rect));
    strip_gap(ui);
}

/// The link preview that goes with the message being written: "Loading
/// preview…" while it is fetched, then the card with an X that sends the
/// message without it. Nothing once dismissed.
fn link_preview_strip(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let Some(shown) = app.shown_preview() else {
        return;
    };
    let mut dismiss = false;
    let strip = match &shown.state {
        LinkPreviewState::Dismissed => return,
        LinkPreviewState::Loading => {
            let loading = crate::i18n::gettext(app.locale, "Loading preview…");
            widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.horizontal(|ui| {
                    let (bar, _) = ui.allocate_exact_size(vec2(3.0, 18.0), Sense::hover());
                    ui.painter().rect_filled(bar, 2.0, palette.accent);
                    theme::text(ui, loading, theme::regular(12.5), palette.secondary);
                });
            })
        }
        LinkPreviewState::Ready(composed) => {
            let remove = crate::i18n::gettext(app.locale, "Remove link preview");
            // The card has no message: its picture is named by its chat and
            // link instead, the same each frame.
            let image = composer_thumbnail_id(&composed.preview.url);
            let thumbnail = composed
                .thumbnail
                .as_deref()
                .map(|bytes| (shown.chat.as_str(), image.as_str(), bytes));
            let frame = strip_frame(&palette).inner_margin(Margin::same(10));
            widgets::raised(ui, &palette, frame, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                // Top-aligned: a centred row would start the card partway down
                // its own first line and leave the margin above it too deep.
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let right = ui.max_rect().right();
                    let (bar, _) = ui.allocate_exact_size(vec2(3.0, 0.0), Sense::hover());
                    let width = (ui.available_width() - 46.0).max(0.0);
                    let card = preview_layout(ui, &palette, &composed.preview, thumbnail, width);
                    ui.painter().rect_filled(
                        Rect::from_x_y_ranges(bar.x_range(), card.y_range()),
                        2.0,
                        palette.accent,
                    );
                    let room = Rect::from_x_y_ranges(card.right()..=right, card.y_range());
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(room)
                            .layout(Layout::right_to_left(Align::Center)),
                        |ui| {
                            let button = theme::icon_button(
                                ui,
                                Icon::X,
                                16.0,
                                palette.secondary,
                                palette.text,
                                remove.as_ref(),
                            );
                            #[cfg(test)]
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(
                                    egui::Id::unique("link-preview-dismiss"),
                                    button.rect,
                                )
                            });
                            dismiss = button.clicked();
                        },
                    );
                });
            })
        }
    };
    ui.ctx()
        .data_mut(|data| data.insert_temp(link_preview_strip_id(), strip.response.rect));
    if dismiss {
        app.actions.push(Action::DismissLinkPreview);
    }
    strip_gap(ui);
}

/// The image id of the composer card's thumbnail for `url`.
fn composer_thumbnail_id(url: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    format!("composer-preview-{:016x}", hasher.finish())
}

/// Where the composer's link preview was drawn, for layout tests.
pub(crate) fn link_preview_strip_id() -> egui::Id {
    egui::Id::unique("link-preview-strip")
}

/// Where the emoji or @mention suggestion list was drawn, for layout tests.
pub(crate) fn suggestion_list_id() -> egui::Id {
    egui::Id::unique("suggestion-list")
}

/// Where the reply strip was drawn, for layout tests.
pub(crate) fn reply_strip_id() -> egui::Id {
    egui::Id::unique("reply-strip")
}

/// Only the data shared by message actions outside the AppKit transcript.
#[derive(Clone, Copy)]
struct MenuView<'a> {
    palette: Palette,
    locale: crate::i18n::Locale,
    chat: &'a Chat,
    connected: bool,
    interactive_pending: &'a HashSet<(ChatId, String)>,
    /// Ids of the starred messages of this chat, for the mark in the footer.
    starred: Option<&'a HashSet<String>>,
    /// Ids of this chat's pinned messages, for the menu and the bubble mark.
    pins: Option<&'a HashSet<String>>,
    reaction_emoji: &'a [(String, u32)],
    /// Resolves a name with the message's stored name as fallback.
    names_or: &'a dyn Fn(&str, Option<&str>) -> String,
    /// Resolves mention names without replacing our name with "You".
    mention_names: &'a dyn Fn(&str) -> String,
    now: i64,
    player: &'a crate::audio::Player,
    /// The speed this chat's voice messages play at.
    voice_speed: f32,
}

/// Protocol album parent carried by pictures and ordinary videos.
fn album_id(message: &Message) -> Option<&str> {
    match &message.content {
        Content::Image { media, .. }
        | Content::Video {
            media, note: false, ..
        } => media.album.as_deref(),
        _ => None,
    }
}

/// The fewest pictures in a row that draw as an album without being marked
/// as one, as the phone groups them.
const LOOSE_ALBUM_MIN: usize = 4;

/// The longest pause between two consecutive loose pictures that still keeps
/// them in one album. A longer one marks the end of a batch, as the phone
/// splits them.
const LOOSE_ALBUM_GAP: i64 = 2 * 60;

/// Whether a message can join a run of pictures no album id ties together:
/// a plain photo, with nothing of its own to say beside the picture.
fn loose_picture(message: &Message) -> bool {
    matches!(
        &message.content,
        Content::Image { caption: None, media, .. } if media.album.is_none()
    ) && message.quoted.is_none()
}

/// The run of at least [`LOOSE_ALBUM_MIN`] loose pictures holding `index`:
/// consecutive, from one sender, on one day, each following the previous one
/// within [`LOOSE_ALBUM_GAP`].
fn loose_run(messages: &[Message], index: usize) -> Option<std::ops::Range<usize>> {
    messages
        .get(index)
        .filter(|message| loose_picture(message))?;
    let joins = |earlier: &Message, later: &Message| {
        loose_picture(earlier)
            && loose_picture(later)
            && later.from_me == earlier.from_me
            && later.sender == earlier.sender
            && crate::util::day_key(later.timestamp) == crate::util::day_key(earlier.timestamp)
            && later.timestamp.abs_diff(earlier.timestamp) <= LOOSE_ALBUM_GAP as u64
    };
    let mut start = index;
    while let Some(earlier) = start.checked_sub(1).and_then(|before| messages.get(before)) {
        if !joins(earlier, &messages[start]) {
            break;
        }
        start -= 1;
    }
    let mut end = index + 1;
    while let Some(later) = messages.get(end) {
        if !joins(&messages[end - 1], later) {
            break;
        }
        end += 1;
    }
    let run = start..end;
    (run.len() >= LOOSE_ALBUM_MIN).then_some(run)
}

/// Whether the message at `index` is drawn in the album row of the one
/// before it, as the list draws albums outside a selection: it then has no
/// row of its own.
fn album_continues(messages: &[Message], index: usize) -> bool {
    let Some(previous) = index.checked_sub(1).and_then(|before| messages.get(before)) else {
        return false;
    };
    let message = &messages[index];
    if loose_run(messages, index).is_some_and(|run| run.start < index) {
        return true;
    }
    album_id(message).is_some()
        && album_id(previous) == album_id(message)
        && previous.from_me == message.from_me
        && previous.sender == message.sender
        && crate::util::day_key(previous.timestamp) == crate::util::day_key(message.timestamp)
}

/// Resolve the keyboard target without allocating a row index for the
/// whole conversation on each frame. An album acts on its first message.
pub(super) fn current_message<'a>(app: &'a App, chat: &str) -> Option<&'a str> {
    let messages = &app.conversations.get(chat)?.messages;
    let mut index = app
        .message_cursor
        .get(chat)
        .and_then(|id| messages.iter().rposition(|message| &message.id == id))
        .or(messages.len().checked_sub(1))?;
    if !app.selecting_in(chat) {
        while album_continues(messages, index) {
            index -= 1;
        }
    }
    Some(&messages[index].id)
}

/// The index of the first message of each row the message list draws: the
/// list's items, which its cursor steps through. Every message has its own
/// row, except an album's items outside a selection, which share their
/// first item's.
pub fn row_starts(messages: &[Message], selecting: bool) -> Vec<usize> {
    (0..messages.len())
        .filter(|&index| selecting || !album_continues(messages, index))
        .collect()
}

/// Which of `starts`' rows draws the message at `index`.
pub fn row_of(starts: &[usize], index: usize) -> usize {
    match starts.binary_search(&index) {
        Ok(row) => row,
        Err(row) => row.saturating_sub(1),
    }
}

/// The consecutive messages belonging to the album beginning at `start`.
/// A single marked item is rendered normally because there is nothing to group.
pub(crate) fn album_run(messages: &[Message], start: usize) -> Option<&[Message]> {
    let first = messages.get(start)?;
    if let Some(run) = loose_run(messages, start) {
        return (run.start == start).then(|| &messages[run]);
    }
    let album = album_id(first)?;
    let mut end = start + 1;
    while let Some(message) = messages.get(end) {
        if album_id(message) != Some(album)
            || message.from_me != first.from_me
            || message.sender != first.sender
            || crate::util::day_key(message.timestamp) != crate::util::day_key(first.timestamp)
        {
            break;
        }
        end += 1;
    }
    (end > start + 1).then_some(&messages[start..end])
}

/// The pins the line under the header shows: one that has run out its seven
/// days leaves, whether or not a refresh has reached this window yet.
fn live_pins(rows: &[crate::archive::Pinned], now: i64) -> Vec<crate::archive::Pinned> {
    rows.iter()
        .filter(|row| row.expires_at > now)
        .cloned()
        .collect()
}

/// Incoming messages carry their sender's picture and name in groups only,
/// as on WhatsApp.
fn shows_sender_pictures(chat: &Chat) -> bool {
    chat.is_group()
}

/// The conversation's messages. `under` is how much of the list's top lies
/// beneath the header, which a vibrant window lays over it.
fn messages(app: &mut App, ui: &mut egui::Ui, chat: &Chat, under: f32, field_bottom: Option<f32>) {
    let list_id = messages_list_id(&chat.id);
    // Whether focus last moved by keyboard. The list's focus takeover, its
    // reveal and its hold on the pin below all wait for it, so the pointer
    // sees the chat exactly as before the list existed.
    let keyboard = ui.ctx().data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    // A chat that cannot send (a channel, a locked chat, a group we left)
    // draws no message field, so `composer` above left its focus request
    // pending. After keyboard navigation the list, all there is to read,
    // takes that focus instead, in this pass, which draws it: a reader
    // switching chats from the list would otherwise land on nothing. Opened
    // with the pointer, focus stays where it was, so the page keys still
    // scroll the view.
    // Never under a dialog, whose own controls hold focus.
    let composer_fallback = app.focus_composer
        && keyboard
        && !chat.can_send()
        && app.selection.is_none()
        && app.image_preview.is_none()
        && app.dialog.is_none();
    // Declined with the pointer, the request is dropped, not left pending:
    // the field it names does not exist here, and a later Tab would
    // otherwise take it up and scroll the view to the current message.
    if composer_fallback || (!chat.can_send() && !keyboard) {
        app.focus_composer = false;
    }
    // A pass that draws the list hidden (the first after a chat opens is)
    // gives no widget focus: the request waits for the pass that shows it.
    let focus_list = if ui.is_visible() {
        let deferred = app
            .list_focus_deferred
            .take()
            .is_some_and(|deferred| deferred == chat.id);
        std::mem::take(&mut app.focus_messages) || composer_fallback || deferred
    } else {
        if composer_fallback {
            app.list_focus_deferred = Some(chat.id.clone());
        }
        false
    };
    let reveal = std::mem::take(&mut app.reveal_cursor);
    if crate::macos::history::covering() {
        // Only a Tab stop in the window's focus order. AppKit owns the
        // cursor outline and the scroll position, including Page Up/Down.
        if focus_list {
            ui.memory_mut(|memory| memory.request_focus(list_id));
        }
        let rect = ui.available_rect_before_wrap();
        let response = widgets::messages_stop(ui, list_id, rect);
        app.messages_focused = ui.memory(|memory| memory.has_focus(list_id));
        let cursor = (app.messages_focused && keyboard)
            .then(|| current_message(app, &chat.id))
            .flatten();
        crate::macos::history::keyboard_cursor(
            cursor,
            reveal || response.gained_focus() || focus_list,
        );
        let list = ui.available_rect_before_wrap();
        let visible = list
            .with_min_y(list.top() + under)
            .intersect(ui.clip_rect());
        *app.selection_view.lock().unwrap_or_else(|p| p.into_inner()) = Some(visible);
        ui.advance_cursor_after_rect(list);
        app.scroll_route
            .place(crate::app::ScrollPane::Messages, list);
        crate::macos::history::reserve(app, &chat.id, under, field_bottom);
    } else {
        #[cfg(test)]
        headless::draw(
            app,
            ui,
            chat,
            under,
            field_bottom,
            (keyboard, focus_list, reveal),
        );
    }
}

#[cfg(test)]
mod headless;
#[cfg(test)]
use headless::*;
#[cfg(test)]
pub(crate) use headless::{FixtureFrame, fixture_animation, fixture_playback};
#[cfg(test)]
pub(crate) use headless::{PICTURE_HEIGHT, PICTURE_WIDTH, SelectionLeash};

/// The typing bubble's rect, recorded each frame it is drawn.
pub fn typing_bubble_id(chat: &str) -> egui::Id {
    egui::Id::unique(("typing-bubble", chat))
}

const REACTION_AFFORDANCE_SIZE: f32 = 26.0;
const REACTION_AFFORDANCE_GAP: f32 = 6.0;

/// Places the hover reaction control beside the bubble, swapping sides near an edge.
pub fn reaction_affordance_rect(bubble: Rect, bounds: Rect, own: bool) -> Rect {
    let size = Vec2::splat(REACTION_AFFORDANCE_SIZE);
    let before = bubble.left() - REACTION_AFFORDANCE_GAP - size.x;
    let after = bubble.right() + REACTION_AFFORDANCE_GAP;
    let (preferred, fallback) = if own {
        (before, after)
    } else {
        (after, before)
    };
    let fits = |x: f32| x >= bounds.left() && x + size.x <= bounds.right();
    let x = if fits(preferred) {
        preferred
    } else if fits(fallback) {
        fallback
    } else {
        preferred.clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left()))
    };
    // Centred on the whole bubble, quote and footer included.
    let y = (bubble.center().y - size.y / 2.0)
        .clamp(bounds.top(), (bounds.bottom() - size.y).max(bounds.top()));
    Rect::from_min_size(pos2(x, y), size)
}

/// Opens the reaction picker beside the message, as its hover control and
/// the message list's E (`from_list`) do.
pub(crate) fn open_reaction_picker_action(chat: &str, message: &str, from_list: bool) -> Action {
    Action::OpenReactionPicker {
        chat: chat.to_owned(),
        message: message.to_owned(),
        beside_menu: false,
        from_list,
    }
}

/// The message the unread divider sits before: the `count`-th incoming row
/// from the end. Rows FS Whats filed for itself (a call entry, a timer notice)
/// are never counted as unread, so counting one here would put the divider on
/// the wrong row.
pub(crate) fn unread_divider_message(messages: &[Message], count: u32) -> Option<&Message> {
    messages
        .iter()
        .rev()
        .filter(|message| !message.from_me && !crate::model::local_message_id(&message.id))
        .nth(count.saturating_sub(1) as usize)
}

/// Copies whole selected messages, including rows outside the viewport, in
/// conversation order rather than the order in which they were selected.
pub(super) fn selected_text(app: &App) -> Option<String> {
    let (chat, selected) = app.selection.as_ref()?;
    if app.open_chat.as_ref() != Some(chat) {
        return None;
    }
    let conversation = app.conversations.get(chat)?;
    let selected: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let lines: Vec<String> = conversation
        .messages
        .iter()
        .filter(|message| selected.contains(message.id.as_str()))
        .map(|message| {
            let text = match &message.content {
                Content::Text { text, .. } | Content::Interactive { text, .. } => text.as_str(),
                Content::Image { caption, .. }
                | Content::Video { caption, .. }
                | Content::Document { caption, .. }
                | Content::StickerPack { caption, .. } => caption.as_deref().unwrap_or_default(),
                _ => "",
            };
            let mentions: Vec<markup::Mention> = message
                .mentions
                .iter()
                .map(|mention| markup::Mention {
                    user: mention.user.clone(),
                    name: mention_names(&mention.id),
                })
                .collect();
            let body = markup::plain(text, &mentions);
            let mut row = message_copy_row(message, body, Vec::new(), &names_or, &mention_names);
            // Content without a transcript marker still needs a useful label.
            if row.body.is_empty() && row.marker.is_none() {
                row.body = message.content.full_summary();
            }
            row.line(&row.body)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Builds shared transcript metadata for drawn text and whole-message exports.
fn message_copy_row(
    message: &Message,
    body: String,
    placements: Vec<String>,
    names_or: &dyn Fn(&str, Option<&str>) -> String,
    mention_names: &dyn Fn(&str) -> String,
) -> crate::transcript::Row {
    let who = if message.from_me {
        mention_names(&message.sender)
    } else {
        names_or(&message.sender, message.sender_name.as_deref())
    };
    let marker = match &message.content {
        Content::Image { .. } => Some("[photo]".to_owned()),
        Content::Video { gif: true, .. } => Some("[GIF]".to_owned()),
        Content::Video { .. } => Some("[video]".to_owned()),
        Content::Audio {
            voice_note: true,
            seconds,
            ..
        } => Some(match seconds {
            Some(seconds) => format!("[voice message, {}]", crate::util::duration(*seconds)),
            None => "[voice message]".to_owned(),
        }),
        Content::Audio { .. } => Some("[audio]".to_owned()),
        Content::Document { file_name, .. } => Some(format!("[document: {file_name}]")),
        Content::Sticker { .. } => Some("[sticker]".to_owned()),
        Content::Location { .. } => Some("[location]".to_owned()),
        Content::LiveLocation { ended, .. } => Some(
            if *ended {
                "[live location ended]"
            } else {
                "[live location]"
            }
            .to_owned(),
        ),
        Content::Contact { display_name, .. } => Some(format!("[contact: {display_name}]")),
        Content::StickerPack { name, .. } => Some(format!("[sticker pack: {name}]")),
        Content::Poll { question, .. } => Some(format!("[poll: {question}]")),
        Content::Interactive {
            card: Some(card), ..
        } if card.image.is_some() || card.carousel.iter().any(|card| card.image.is_some()) => {
            Some("[photo]".to_owned())
        }
        _ => None,
    };
    let reactions = if message.reactions.is_empty() {
        String::new()
    } else {
        let listed: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| format!("{} {}", reaction.emoji, names_or(&reaction.sender, None)))
            .collect();
        format!(" ({})", listed.join(", "))
    };
    let quote = message.quoted.as_ref().map(|quoted| {
        let name = quoted
            .sender_name
            .clone()
            .unwrap_or_else(|| names_or(&quoted.sender, None));
        let mentions: Vec<markup::Mention> = quoted
            .mentions
            .iter()
            .map(|mention| markup::Mention {
                user: mention.user.clone(),
                name: mention_names(&mention.id),
            })
            .collect();
        let summary = markup::plain(&quoted.summary, &mentions);
        let short: String = summary.chars().take(48).collect();
        let cut = if summary.chars().count() > 48 {
            "…"
        } else {
            ""
        };
        format!("(replying to {name}: \"{short}{cut}\")")
    });
    crate::transcript::Row {
        header: format!("[{}] {}: ", crate::util::copy_stamp(message.timestamp), who),
        body,
        placements,
        marker,
        reactions,
        quote,
    }
}

/// Selection-scroll distance based on pointer proximity to the view edge.
pub fn edge_scroll(pointer: f32, top: f32, bottom: f32) -> f32 {
    const EDGE: f32 = 36.0;
    const PACE: f32 = 0.3;
    if pointer < top + EDGE {
        -(top + EDGE - pointer).min(EDGE * 1.5) * PACE
    } else if pointer > bottom - EDGE {
        (pointer - (bottom - EDGE)).min(EDGE * 1.5) * PACE
    } else {
        0.0
    }
}

/// Whether a chat's header offers to call it: a person's chat calls them, a
/// group's starts a call in the group while group calls are on
/// (`calls::GROUP_CALLS_ENABLED`). Never the chat with ourselves, a channel or
/// a broadcast list.
pub(crate) fn callable(chat: &crate::model::Chat, me: Option<&str>) -> bool {
    match chat.kind {
        crate::model::ChatKind::Direct => me != Some(chat.id.as_str()),
        crate::model::ChatKind::Group => crate::calls::group_calls_enabled(),
        _ => false,
    }
}

pub(crate) fn can_call_back(kind: crate::model::ChatKind, group: bool) -> bool {
    match kind {
        crate::model::ChatKind::Group => crate::calls::group_calls_enabled(),
        crate::model::ChatKind::Direct => !group,
        _ => false,
    }
}

/// A call's menu: calling back, in a chat that can take a call. A group's
/// call is called back in its group while group calls are on; a call among
/// several people with no group behind it cannot be started here.
fn call_menu(
    ui: &mut egui::Ui,
    view: &MenuView<'_>,
    message: &str,
    group: bool,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let chat = &view.chat.id;
    let back = can_call_back(view.chat.kind, group);
    if !back {
        let label = crate::i18n::gettext(view.locale, "Group calls happen on the phone");
        let keys_menu = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(keys_menu_id(ui.layer_id().id)))
            .unwrap_or(false);
        if keys_menu {
            // Opened from the keys, the menu's one row takes focus, unavailable,
            // so the reader hears why there is nothing to choose.
            let row = widgets::menu_item_focusable(
                ui,
                &palette,
                Some(Icon::Phone),
                &label,
                &label,
                false,
                true,
            );
            if !ui.is_sizing_pass() {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(menu_first_item_id(chat, message), Some(row.id));
                });
            }
        } else {
            ui.add_enabled_ui(false, |ui| {
                widgets::menu_item(ui, &palette, Some(Icon::Phone), &label);
            });
        }
        return;
    }
    let voice = widgets::menu_item_response(
        ui,
        &palette,
        Some(Icon::Phone),
        &crate::i18n::gettext(view.locale, "Voice call"),
        true,
    );
    // The item a menu opened from the keyboard focuses, as the message
    // menu's Reply; only a pass that draws the menu names it.
    if !ui.is_sizing_pass() {
        ui.ctx().data_mut(|data| {
            data.insert_temp(menu_first_item_id(chat, message), Some(voice.id));
        });
    }
    if voice.clicked() {
        actions.push(Action::StartCall(chat.clone()));
    }
    if widgets::menu_item(
        ui,
        &palette,
        Some(Icon::Video),
        &crate::i18n::gettext(view.locale, "Video call"),
    ) {
        actions.push(Action::StartVideoCall(chat.clone()));
    }
}

/// The id salt of a message row's scope; the scope `Ui`'s unique id is the
/// row's accessibility node.
pub fn message_row_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::unique(("message-row", chat, message))
}

/// The open chat's message list: its one Tab stop and its ListBox node.
pub fn messages_list_id(chat: &str) -> egui::Id {
    egui::Id::unique(("messages-list", chat))
}

/// Stable message-bubble id used by interaction tests.
pub fn bubble_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::unique(("bubble", chat, message))
}

/// Where a voice message's speed chip was drawn, for interaction tests.
pub fn speed_chip_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::unique(("speed-chip", chat, message))
}

/// Where a speed choice in a voice message's menu was drawn, for
/// interaction tests.
pub fn speed_button_id(chat: &str, message: &str, speed: f32) -> egui::Id {
    egui::Id::unique(("speed", chat, message, speed.to_bits()))
}

/// Draws a playback speed pill labelled with `speed`, highlighted when
/// `active` and faded while that speed is still `preparing`.
fn speed_pill(
    ui: &mut egui::Ui,
    view: &MenuView<'_>,
    size: Vec2,
    speed: f32,
    active: bool,
    preparing: bool,
) -> egui::Response {
    let palette = view.palette;
    let label = crate::audio::speed_label(speed);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            active,
            crate::i18n::gettext(view.locale, "Playback speed {label}").replace("{label}", &label),
        )
    });
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, rect.height() / 2.0);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        // The resting fill uses the hover step because incoming bubbles
        // share the resting surface colour.
        let fill = if active {
            palette
                .accent
                .gamma_multiply(if hovered { 0.42 } else { 0.30 })
        } else if hovered {
            palette.surface_active
        } else {
            palette.surface_hover
        };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        let colour = if active {
            palette.accent
        } else {
            palette.secondary
        };
        let colour = if preparing {
            colour.gamma_multiply(0.5)
        } else {
            colour
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label, theme::medium(11.0), colour);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, colour);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The message menu's row of every playback speed for a playable voice
/// message, so 1.25x and 1.75x are reachable without cycling.
/// Choosing `speed` for a voice message of `chat`: a chat with its own speed
/// changes that, and any other changes the speed in Settings.
pub(crate) fn speed_action(chat: &Chat, speed: f32) -> Action {
    if chat.voice_speed.is_some() {
        Action::SetChatVoiceSpeed {
            chat: chat.id.clone(),
            speed: Some(speed),
        }
    } else {
        Action::SetVoiceSpeed(speed)
    }
}

fn speed_menu_row(
    ui: &mut egui::Ui,
    view: &MenuView<'_>,
    message: &Message,
    actions: &mut Vec<Action>,
) {
    let speed = view.voice_speed;
    let preparing = view.player.preparing_speed(&message.id);
    widgets::menu_separator(ui, &view.palette);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(6.0);
            for option in crate::audio::SPEEDS {
                let selected = option == speed;
                let response = speed_pill(
                    ui,
                    view,
                    vec2(44.0, 24.0),
                    option,
                    selected,
                    preparing && selected,
                );
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        speed_button_id(&view.chat.id, &message.id, option),
                        response.rect,
                    );
                });
                if response.clicked() {
                    actions.push(speed_action(view.chat, option));
                    ui.close();
                }
            }
        },
    );
}

/// Whether `messages[index]` ends its run: the next message is from the other
/// side, another sender, or another day.
pub(crate) fn last_of_run(messages: &[Message], index: usize) -> bool {
    let message = &messages[index];
    messages.get(index + 1).is_none_or(|next| {
        !same_run(message, next)
            || crate::util::day_key(message.timestamp) != crate::util::day_key(next.timestamp)
    })
}

/// Whether `next` continues the run `message` belongs to: the same side,
/// and in a group the same sender.
fn same_run(message: &Message, next: &Message) -> bool {
    !matches!(message.content, Content::DisappearingTimer { .. })
        && !matches!(next.content, Content::DisappearingTimer { .. })
        && message.from_me == next.from_me
        && (message.from_me || message.sender == next.sender)
}

pub(crate) fn preferred_quote_name(
    quoted: &crate::model::Quoted,
    resolved: String,
    direct: bool,
    chat_name: &str,
) -> String {
    if !direct {
        return resolved;
    }
    let name = resolved.strip_prefix('~').unwrap_or(&resolved);
    if crate::model::is_number_only(name) {
        for candidate in [chat_name, quoted.sender_name.as_deref().unwrap_or_default()] {
            let candidate = candidate.trim().trim_start_matches('~');
            if !candidate.is_empty() && !crate::model::is_number_only(candidate) {
                return candidate.to_owned();
            }
        }
    }
    resolved
}

pub(crate) fn loaded_quote_preview<'a>(
    loaded: &'a [Message],
    chat: &str,
    locale: crate::i18n::Locale,
    quoted: &'a crate::model::Quoted,
) -> std::borrow::Cow<'a, str> {
    if !quoted.summary.is_empty()
        && !quoted.summary.contains('\n')
        && quoted.chat.as_ref().is_none_or(|id| id == chat)
        && let Some(source) = loaded
            .iter()
            .rev()
            .take(128)
            .find(|row| row.id == quoted.id && row.sender == quoted.sender)
        && !source.edited
    {
        let text = match &source.content {
            Content::Interactive {
                card: Some(card), ..
            } => &card.body,
            Content::Text { text, .. } => text,
            _ => return quoted.summary_in(locale),
        };
        if text.lines().next() == Some(&quoted.summary) {
            // Bound the work before parsing markup, even on a very long line.
            let end = text
                .char_indices()
                .nth(384)
                .map_or(text.len(), |(at, _)| at);
            let preview = &text[..end];
            let end = preview.match_indices('\n').nth(2).map_or(end, |(at, _)| at);
            return preview[..end].trim_end().into();
        }
    }
    quoted.summary_in(locale)
}

pub(crate) fn quote_tint(
    palette: &Palette,
    bubble: Color32,
    mine: bool,
    direct: bool,
    sender: &str,
) -> Color32 {
    theme::readable_on(
        bubble,
        if mine {
            palette.accent
        } else if direct {
            if palette.dark {
                Color32::from_rgb(255, 117, 144)
            } else {
                Color32::from_rgb(218, 0, 55)
            }
        } else {
            palette.sender(crate::util::hue(sender))
        },
        palette.text,
        3.0,
    )
}

/// A DM read receipt is not visible in WhatsApp when our account has read
/// receipts off. Keep the archived status intact, but match that display here.
pub(super) fn display_delivery(
    status: Delivery,
    from_me: bool,
    chat_kind: crate::model::ChatKind,
    account_receipts_off: bool,
) -> Delivery {
    if account_receipts_off
        && chat_kind == crate::model::ChatKind::Direct
        && from_me
        && status == Delivery::Read
    {
        Delivery::Delivered
    } else {
        status
    }
}

/// Where a message's time and ticks were drawn, for layout tests.
pub fn footer_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("footer")
}

/// Whether "Message info" has receipts to show: our own sent message.
fn has_message_info(message: &Message) -> bool {
    message.from_me
        && !matches!(message.content, Content::Revoked)
        && !matches!(
            message.status,
            Delivery::None | Delivery::Pending | Delivery::Failed
        )
}

/// Groups most-used emoji first; stable ties preserve their first-seen order.
pub(crate) fn reaction_groups(message: &Message) -> Vec<(&str, Vec<&crate::model::Reaction>)> {
    let mut groups: Vec<(&str, Vec<&crate::model::Reaction>)> = Vec::new();
    for reaction in &message.reactions {
        if let Some((_, people)) = groups
            .iter_mut()
            .find(|(emoji, _)| *emoji == reaction.emoji)
        {
            people.push(reaction);
        } else {
            groups.push((&reaction.emoji, vec![reaction]));
        }
    }
    groups.sort_by_key(|(_, people)| std::cmp::Reverse(people.len()));
    groups
}

/// Where a message's reactions were drawn, for layout tests.
pub fn reactions_rect_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("reactions-rect")
}

/// Where the reaction list drew each row's emoji, for layout tests.
/// Stable id of an emoji's chip in a reaction list's summary, for tests.
pub fn reaction_chip_id(chat: &str, message: &str, emoji: &str) -> egui::Id {
    bubble_id(chat, message).with(("reaction-chip", emoji))
}

pub fn reaction_list_emoji_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("reaction-list-emoji")
}

const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// Our existing reaction to a message.
pub(crate) fn own_reaction(message: &Message) -> Option<&str> {
    message
        .reactions
        .iter()
        .find(|reaction| reaction.from_me)
        .map(|reaction| reaction.emoji.as_str())
}

/// Emoji to send for a reaction choice: empty string removes our current one.
pub(crate) fn reaction_choice(current: Option<&str>, emoji: &str) -> String {
    if current == Some(emoji) {
        String::new()
    } else {
        emoji.to_owned()
    }
}

/// Width a message menu needs: its longest entry, or the quick-reaction row
/// when that is wider. Both the bubble and a starred row use it, so the two
/// menus come out the same size.
pub(crate) fn menu_width(
    ui: &egui::Ui,
    locale: crate::i18n::Locale,
    reaction_emoji: &[(String, u32)],
    message: &Message,
) -> f32 {
    let quick = quick_reactions(message, reaction_emoji).len() as f32 + 1.0;
    let labels = message_menu_labels(locale);
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    widgets::menu_width(ui, &refs, true).max(quick * 36.0 + 12.0)
}

/// Every label the menu of a message other than a call can show, in `locale`.
/// The menu is as wide as the longest one, and which one that is depends on
/// the language: a label left out here is cut when its translation is the
/// longest.
fn message_menu_labels(locale: crate::i18n::Locale) -> Vec<String> {
    use crate::i18n::gettext;
    [
        gettext(locale, "Reply"),
        gettext(locale, "Reply privately"),
        gettext(locale, "Star"),
        gettext(locale, "Unstar"),
        gettext(locale, "Pin message"),
        gettext(locale, "Unpin message"),
        gettext(locale, "Forward"),
        gettext(locale, "Open in the viewer"),
        gettext(locale, "Select"),
        gettext(locale, "Copy link"),
        gettext(locale, "Copy text"),
        gettext(locale, "Edit"),
        gettext(locale, "Delete for everyone"),
        gettext(locale, "Delete for me"),
        gettext(locale, "Add to favorites"),
        gettext(locale, "Open in system player"),
        gettext(locale, "Open file"),
        gettext(locale, "Copy image"),
        gettext(locale, "Save as…"),
        gettext(locale, "Show in folder"),
        gettext(locale, "Downloading…"),
        gettext(locale, "Download"),
        gettext(locale, "Message info"),
        gettext(locale, "Reload earlier messages"),
        gettext(locale, "Copy message ID"),
    ]
    .into_iter()
    .map(|label| label.into_owned())
    .collect()
}

/// Where a message menu was opened from. A starred row has no composer, no
/// selection bar, and no revoke window of its own, so the entries that need one
/// ask for the chat to be opened at the message first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuOrigin {
    #[cfg(test)]
    Chat,
    List,
}

/// How a left-list row's message is marked, for the menu's Star label.
#[derive(Clone, Copy)]
pub(crate) struct Marks {
    pub starred: bool,
}

/// The message menu for a row drawn outside the conversation: the starred
/// list. It is the chat's own menu, with the marks the list already knows, so
/// both places offer exactly the same entries.
pub(crate) fn list_menu(
    app: &App,
    ui: &mut egui::Ui,
    chat: &Chat,
    message: &Message,
    marks: Marks,
    actions: &mut Vec<Action>,
) {
    let stars: HashSet<String> = marks
        .starred
        .then(|| message.id.clone())
        .into_iter()
        .collect();
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let view = MenuView {
        palette: app.palette,
        locale: app.locale,
        chat,
        connected: app.link.is_connected(),
        interactive_pending: &app.interactive_sending,
        reaction_emoji: &app.settings.reaction_emoji,
        names_or: &names_or,
        mention_names: &mention_names,
        now: crate::util::now(),
        player: &app.player,
        voice_speed: app.voice_speed_in(Some(&chat.id)),
        starred: marks.starred.then_some(&stars),
        pins: app.pins.get(&message.chat),
    };
    context_menu(ui, &view, message, MenuOrigin::List, actions);
}

/// Quick reactions plus our current reaction when needed.
fn quick_reactions<'a>(message: &'a Message, preferred: &'a [(String, u32)]) -> Vec<&'a str> {
    let mut list = Vec::new();
    for emoji in preferred
        .iter()
        .map(|(emoji, _)| emoji.as_str())
        .chain(QUICK_REACTIONS.iter().copied())
    {
        if crate::emoji::lookup(emoji).is_some() && !list.contains(&emoji) {
            list.push(emoji);
        }
        if list.len() == QUICK_REACTIONS.len() {
            break;
        }
    }
    if let Some(mine) = own_reaction(message)
        && !list.contains(&mine)
    {
        list.push(mine);
    }
    list
}

/// The file the menu's viewer item would open, when the message has one to
/// show.
///
/// The album decides what belongs in the viewer: a sticker, a GIF or a card's
/// image is not in it, so none of them offers the item. The recorded path has
/// to still be a file: a path the archive kept after the file was deleted or
/// moved elsewhere would open a viewer with nothing to show, and the click
/// would fall back to opening a file that is not there.
pub(crate) fn viewer_file(message: &Message) -> Option<&Path> {
    message.content.gallery_kind()?;
    message
        .content
        .media()
        .and_then(|media| media.path.as_deref())
        .filter(|path| crate::image_preview::can_view(path) && path.is_file())
}

/// Checks every selected message's revoke eligibility with one scan of loaded history.
pub(crate) fn selection_can_revoke(messages: &[Message], selected: &[String], now: i64) -> bool {
    if selected.is_empty() {
        return false;
    }
    let mut remaining: std::collections::HashSet<&str> =
        selected.iter().map(String::as_str).collect();
    for message in messages {
        if remaining.remove(message.id.as_str()) {
            if !message.from_me
                || matches!(
                    message.content,
                    Content::Revoked | Content::DisappearingTimer { .. }
                )
                || now - message.timestamp > crate::app::REVOKE_WINDOW.as_secs() as i64
            {
                return false;
            }
            if remaining.is_empty() {
                return true;
            }
        }
    }
    false
}

/// The two ways to delete a selection, shared by the selection's context
/// menu and the selection bar's Delete menu. Each opens the confirmation.
fn selection_delete_items(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    chat: &str,
    can_revoke: bool,
    selected: &[String],
    actions: &mut Vec<Action>,
) {
    for (label, for_everyone, enabled) in [
        (
            crate::i18n::gettext(locale, "Delete for everyone"),
            true,
            can_revoke,
        ),
        (
            crate::i18n::gettext(locale, "Delete for me"),
            false,
            !selected.is_empty(),
        ),
    ] {
        if widgets::menu_item_enabled(ui, palette, Some(Icon::Trash), &label, enabled) {
            actions.push(Action::ShowDialog(Dialog::ConfirmDeleteSelection {
                chat: chat.to_owned(),
                messages: selected.to_vec(),
                for_everyone,
            }));
        }
    }
}

/// Offers actions supported by the selected message, including private replies for eligible group senders.
fn context_menu(
    ui: &mut egui::Ui,
    view: &MenuView<'_>,
    message: &Message,
    origin: MenuOrigin,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let chat = &view.chat.id;
    if let Content::Call { group, .. } = message.content {
        call_menu(ui, view, &message.id, group, actions);
        return;
    }
    let mine = own_reaction(message);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for emoji in quick_reactions(message, view.reaction_emoji) {
                let chosen = mine == Some(emoji);
                let line = widgets::line(ui, emoji, theme::regular(20.0), palette.text, 40.0, 1);
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                // Screen readers speak the emoji's name.
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), emoji)
                });
                theme::focus_outline(ui, response.id, rect, 17.0);
                if chosen {
                    ui.painter()
                        .circle_filled(rect.center(), 17.0, palette.surface_active);
                    ui.painter().circle_stroke(
                        rect.center(),
                        16.0,
                        Stroke::new(1.5, palette.accent),
                    );
                } else if response.hovered() {
                    ui.painter()
                        .circle_filled(rect.center(), 17.0, palette.surface_hover);
                }
                line.paint(ui, rect.center() - line.size() / 2.0, palette.text);
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let response = if chosen {
                    response.on_hover_text(
                        crate::i18n::gettext(view.locale, "Remove your reaction").into_owned(),
                    )
                } else {
                    response
                };
                if response.clicked() {
                    // Selecting our current reaction removes it.
                    actions.push(Action::React {
                        chat: chat.clone(),
                        message: message.id.clone(),
                        emoji: reaction_choice(mine, emoji),
                    });
                    ui.close();
                }
            }
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
            // The tooltip doubles as the screen reader's label.
            let more = crate::i18n::gettext(view.locale, "React with any emoji").into_owned();
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &more)
            });
            theme::focus_outline(ui, response.id, rect, 17.0);
            if ui.is_rect_visible(rect) {
                let hovered = response.hovered();
                ui.painter().circle_filled(
                    rect.center(),
                    17.0,
                    if hovered {
                        palette.surface_hover
                    } else {
                        palette.surface
                    },
                );
                ui.painter()
                    .circle_stroke(rect.center(), 16.0, Stroke::new(1.0, palette.outline));
                theme::paint_icon(ui, Icon::Plus, rect, 16.0, palette.secondary);
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(more)
                .clicked()
            {
                actions.push(Action::OpenReactionPicker {
                    chat: chat.clone(),
                    message: message.id.clone(),
                    beside_menu: true,
                    from_list: false,
                });
            }
        },
    );
    widgets::menu_separator(ui, &palette);
    // The first item below the reactions, which a menu opened from the
    // keyboard focuses: Reply, or whichever comes first. A deleted message
    // has none of the rows down to Select: its first entry, or Delete for
    // me, which every message menu has, is its first.
    let mut first = None;
    let mut item = |ui: &mut egui::Ui, icon: Icon, label: &str| {
        let response = widgets::menu_item_response(ui, &palette, Some(icon), label, true);
        first.get_or_insert(response.id);
        response.clicked()
    };
    if can_reply(&message.content)
        && item(ui, Icon::Reply, &crate::i18n::gettext(view.locale, "Reply"))
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::Reply(message.id.clone()));
    }
    // From the starred list the source chat is not on screen, and the
    // private reply starts from the group the reader is looking at.
    if !matches!(origin, MenuOrigin::List)
        && message.private_reply_recipient().is_some()
        && item(
            ui,
            Icon::Reply,
            &crate::i18n::gettext(view.locale, "Reply privately"),
        )
    {
        actions.push(Action::ReplyPrivately {
            chat: chat.clone(),
            message: message.id.clone(),
        });
    }
    let starred = view.starred.is_some_and(|ids| ids.contains(&message.id));
    let star_label = if starred {
        crate::i18n::gettext(view.locale, "Unstar")
    } else {
        crate::i18n::gettext(view.locale, "Star")
    };
    if !matches!(message.content, Content::Revoked) && item(ui, Icon::Star, &star_label) {
        actions.push(Action::SetStar {
            chat: chat.clone(),
            message: message.id.clone(),
            starred: !starred,
        });
        ui.close();
    }
    #[cfg(test)]
    if matches!(origin, MenuOrigin::Chat)
        && !matches!(
            message.content,
            Content::Revoked | Content::PhoneOnly { .. }
        )
        && item(
            ui,
            Icon::StickyNote,
            &crate::i18n::gettext(view.locale, "Add private note"),
        )
    {
        actions.push(Action::OpenNotes {
            chat: chat.clone(),
            message: Some(message.id.clone()),
        });
        ui.close();
    }
    let pinned = view.pins.is_some_and(|ids| ids.contains(&message.id));
    let pin_label = if pinned {
        crate::i18n::gettext(view.locale, "Unpin message")
    } else {
        crate::i18n::gettext(view.locale, "Pin message")
    };
    if !matches!(message.content, Content::Revoked) && item(ui, Icon::Pin, &pin_label) {
        actions.push(Action::SetMessagePinned {
            chat: chat.clone(),
            message: message.id.clone(),
            pinned: !pinned,
        });
    }
    if crate::app::can_select(&message.content)
        && item(
            ui,
            Icon::Forward,
            &crate::i18n::gettext(view.locale, "Forward"),
        )
    {
        actions.push(forward_action(chat, &message.id));
    }
    // A photo opens the viewer on its own click; a clip plays in its bubble
    // there, so this is how the album is reached from a chat that holds no
    // pictures.
    if let Some(path) = viewer_file(message)
        && item(
            ui,
            Icon::Maximize,
            &crate::i18n::gettext(view.locale, "Open in the viewer"),
        )
    {
        actions.push(Action::PreviewImage {
            path: path.to_owned(),
            chat: chat.clone(),
            message: message.id.clone(),
            card: None,
        });
    }
    if crate::app::can_select(&message.content)
        && item(
            ui,
            Icon::Check,
            &crate::i18n::gettext(view.locale, "Select"),
        )
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::SelectMessage(message.id.clone()));
    }
    // What else a pointer reaches in the bubble, above Copy, in a menu the
    // keys opened: a card's buttons, the quote, the sender. A disabled entry
    // takes no focus, as its row in the bubble.
    let keys_menu = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(keys_menu_id(ui.layer_id().id)))
        .unwrap_or(false);
    let entries = if keys_menu {
        inner_entries(view, message)
    } else {
        Vec::new()
    };
    if !entries.is_empty() {
        widgets::menu_separator(ui, &palette);
        for entry in entries {
            // Hover text is out of a screen reader's reach, so an unavailable
            // entry says why in its name too: both read in this language.
            let accessible = match entry.hint {
                Some(hint) if !entry.enabled => crate::a11y::fill(
                    &crate::i18n::gettext(view.locale, "{option}, unavailable: {reason}"),
                    &[
                        ("option", &entry.label),
                        ("reason", &hint.said(view.locale)),
                    ],
                ),
                _ => entry.label.clone(),
            };
            let response = widgets::menu_item_focusable(
                ui,
                &palette,
                Some(entry.icon),
                &entry.label,
                &accessible,
                entry.enabled,
                entry.enabled,
            );
            if entry.enabled {
                first.get_or_insert(response.id);
            }
            let clicked = response.clicked();
            if let Some(hint) = entry.hint {
                response.on_hover_text(hint.said(view.locale));
            }
            if clicked && let Some(action) = entry.action {
                actions.push(action);
            }
        }
        widgets::menu_separator(ui, &palette);
    }
    let context_link = ui
        .ctx()
        .data(|data| data.get_temp::<String>(context_link_id(ui.layer_id().id)));
    if let Some(url) = context_link
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Copy),
            &crate::i18n::gettext(view.locale, "Copy link"),
        )
    {
        actions.push(Action::CopyText(url));
    }
    if let Some(text) = copyable_text(&message.content)
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Copy),
            &crate::i18n::gettext(view.locale, "Copy text"),
        )
    {
        let mentions = mentions_of(view, message);
        actions.push(Action::CopyText(markup::plain(&text, &mentions)));
    }
    let age = view.now - message.timestamp;
    let can_edit = message.from_me
        && matches!(message.content, Content::Text { .. })
        && age <= crate::app::EDIT_WINDOW.as_secs() as i64;
    let can_revoke = revoke_blocker(message, view.now).is_none();
    if can_edit
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Pencil),
            &crate::i18n::gettext(view.locale, "Edit"),
        )
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::Edit(message.id.clone()));
    }
    if can_revoke
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Trash),
            &crate::i18n::gettext(view.locale, "Delete for everyone"),
        )
    {
        actions.push(delete_for_everyone_action(chat, &message.id));
    }
    let delete_for_me = widgets::menu_item_response(
        ui,
        &palette,
        Some(Icon::EyeOff),
        &crate::i18n::gettext(view.locale, "Delete for me"),
        true,
    );
    first.get_or_insert(delete_for_me.id);
    // A popup's first pass only measures it, drawing nothing that could
    // take focus; only a pass that draws the menu names its item.
    let first = (!ui.is_sizing_pass()).then_some(first).flatten();
    ui.ctx().data_mut(|data| {
        data.insert_temp(menu_first_item_id(chat, &message.id), first);
    });
    if delete_for_me.clicked() {
        actions.push(delete_for_me_action(chat, &message.id));
    }
    if let Content::Sticker { media, .. } = &message.content
        && let Some(path) = &media.path
        && path.extension().is_none_or(|extension| extension != "was")
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Star),
            &crate::i18n::gettext(view.locale, "Add to favorites"),
        )
    {
        actions.push(Action::SaveSticker(path.clone()));
    }
    if let Some(media) = message.content.media() {
        match &media.path {
            Some(path) => {
                let open = if matches!(message.content, Content::Video { gif: false, .. }) {
                    crate::i18n::gettext(view.locale, "Open in system player")
                } else {
                    crate::i18n::gettext(view.locale, "Open file")
                };
                if widgets::menu_item(ui, &palette, Some(Icon::ExternalLink), &open) {
                    actions.push(Action::OpenFile(path.clone()));
                }
                if matches!(message.content, Content::Image { .. })
                    && widgets::menu_item(
                        ui,
                        &palette,
                        Some(Icon::Copy),
                        &crate::i18n::gettext(view.locale, "Copy image"),
                    )
                {
                    actions.push(Action::CopyImage(path.clone()));
                }
                if widgets::menu_item(
                    ui,
                    &palette,
                    Some(Icon::Download),
                    &crate::i18n::gettext(view.locale, "Save as…"),
                ) {
                    actions.push(Action::SaveAttachmentAs {
                        path: path.clone(),
                        name: attachment_name(&message.content, path),
                    });
                }
                if widgets::menu_item(
                    ui,
                    &palette,
                    Some(Icon::FileText),
                    &crate::i18n::gettext(view.locale, "Show in folder"),
                ) {
                    actions.push(Action::ShowFileInFolder {
                        chat: chat.clone(),
                        message: message.id.clone(),
                        path: path.clone(),
                    });
                }
            }
            None => {
                let downloading = matches!(media.state, MediaState::Downloading);
                if widgets::menu_item_enabled(
                    ui,
                    &palette,
                    Some(Icon::Download),
                    &if downloading {
                        crate::i18n::gettext(view.locale, "Downloading…")
                    } else {
                        crate::i18n::gettext(view.locale, "Download")
                    },
                    !downloading,
                ) {
                    actions.push(Action::Download {
                        manual: true,
                        card: None,
                        chat: chat.clone(),
                        message: message.id.clone(),
                    });
                }
            }
        }
    }
    if let Content::Audio { media, .. } = &message.content
        && media.path.is_some()
    {
        speed_menu_row(ui, view, message, actions);
    }
    widgets::menu_separator(ui, &palette);
    // The menu holds actions only. Sent, delivery, and read times, per member
    // in a group, live in "Message info".
    if has_message_info(message)
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Info),
            &crate::i18n::gettext(view.locale, "Message info"),
        )
    {
        actions.push(Action::ShowDialog(Dialog::MessageInfo {
            chat: chat.clone(),
            message: message.id.clone(),
        }));
    }
    if widgets::menu_item_enabled(
        ui,
        &palette,
        Some(Icon::Refresh),
        &crate::i18n::gettext(view.locale, "Reload earlier messages"),
        view.connected && !matches!(message.status, Delivery::Pending | Delivery::Failed),
    ) {
        actions.push(Action::ReloadHistory {
            chat: chat.clone(),
            message: message.id.clone(),
        });
    }
    // The id helps when looking a message up for a bug report.
    if widgets::menu_item(
        ui,
        &palette,
        Some(Icon::Copy),
        &crate::i18n::gettext(view.locale, "Copy message ID"),
    ) {
        actions.push(Action::CopyText(message.id.clone()));
    }
}

/// One menu entry for something inside a message: a link, a poll option or
/// an interactive button. Everything a pointer reaches in the bubble is also
/// here, for the keyboard and for screen readers.
struct InnerEntry {
    label: String,
    icon: Icon,
    /// What choosing it does. `None` for an entry that has nothing to do.
    action: Option<Action>,
    enabled: bool,
    /// Why the entry is unavailable, shown on hover as in the bubble.
    hint: Option<ButtonBlocker>,
}

/// The menu entries for the buttons of one interactive card. `card_number`
/// names the card within a carousel.
fn button_entries(
    view: &MenuView<'_>,
    message: &Message,
    card: &crate::model::InteractiveCard,
    card_number: Option<usize>,
    entries: &mut Vec<InnerEntry>,
) {
    use crate::model::InteractiveAction;
    for (index, button) in card.buttons.iter().enumerate() {
        let enabled = interactive_enabled(view, message, button);
        let icon = if button.url.is_some() {
            Icon::ExternalLink
        } else {
            match button.action {
                InteractiveAction::Reply => Icon::Reply,
                InteractiveAction::Select(_) => Icon::ListChecks,
                InteractiveAction::Copy(_) => Icon::Copy,
                InteractiveAction::Unavailable => Icon::Smartphone,
            }
        };
        let label = match card_number {
            Some(number) => crate::a11y::fill(
                &crate::i18n::gettext(view.locale, "Card {number}: {button}"),
                &[
                    ("number", &(number + 1).to_string()),
                    ("button", &button.label),
                ],
            ),
            None => button.label.clone(),
        };
        entries.push(InnerEntry {
            label,
            icon,
            action: enabled
                .then(|| interactive_action(message, index, button))
                .flatten(),
            enabled,
            hint: button_blocker(view, message, button),
        });
    }
}

/// The entries the message menu adds for what the keys reach nowhere else,
/// in reading order: an interactive card's buttons, then what is about the
/// message rather than in it, each as its click target does: the quote,
/// and a group sender's name and picture. The links, cards, poll options
/// and files in the message are the item cursor's; a video fills the window
/// from the menu's own "Open in the viewer".
fn inner_entries(view: &MenuView<'_>, message: &Message) -> Vec<InnerEntry> {
    let mut entries = Vec::new();
    if let Content::Interactive {
        card: Some(card), ..
    } = &message.content
    {
        button_entries(view, message, card, None, &mut entries);
        // One group per carousel card, each acting on its own card row as the
        // card's buttons do.
        for (index, child) in card.carousel.iter().enumerate() {
            let row = carousel_row(message, index, child);
            button_entries(view, &row, child, Some(index), &mut entries);
        }
    }
    if let Some(quoted) = &message.quoted {
        entries.push(InnerEntry {
            label: crate::i18n::gettext(view.locale, "Go to replied message").into_owned(),
            icon: Icon::Reply,
            action: Some(quote_key_action(quoted)),
            enabled: true,
            hint: None,
        });
    }
    if shows_sender_pictures(view.chat) && !message.from_me {
        let name = (view.names_or)(&message.sender, message.sender_name.as_deref());
        entries.push(InnerEntry {
            label: crate::a11y::fill(
                &crate::i18n::gettext(view.locale, "Info about {name}"),
                &[("name", name.trim_start_matches('~'))],
            ),
            icon: Icon::Info,
            action: Some(sender_info_action(message)),
            enabled: true,
            hint: None,
        });
    }
    entries
}

/// Where a message menu's popup records whether the keys opened it.
fn keys_menu_id(popup: egui::Id) -> egui::Id {
    popup.with("opened-by-keys")
}

/// Where a message menu's popup records the link that was right-clicked.
fn context_link_id(popup: egui::Id) -> egui::Id {
    popup.with("context-link")
}

/// The address copied by "Copy link". Phone links already have "Copy number";
/// email links drop their `mailto:` scheme.
pub(crate) fn copyable_link(url: &str) -> Option<&str> {
    if url.len() >= 4 && url[..4].eq_ignore_ascii_case("tel:") {
        None
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("mailto:") {
        Some(&url[7..])
    } else {
        Some(url)
    }
}

/// What clicking a group sender's name or picture does: their info.
fn sender_info_action(message: &Message) -> Action {
    Action::OpenInfo(message.sender.clone())
}

/// Where the message menu records its first item for this pass.
fn menu_first_item_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("menu-first-item")
}

/// Whether the message menu offers Reply. A call in the chat is a record,
/// with its own menu and no replies.
pub(crate) fn can_reply(content: &Content) -> bool {
    !matches!(content, Content::Revoked | Content::Call { .. })
}

/// The message menu's Forward: the forward dialog for this one message.
pub(crate) fn forward_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::Forward {
        chat: chat.to_owned(),
        messages: vec![message.to_owned()],
    })
}

/// The message menu's "Delete for me": its confirmation, never the deletion.
pub(crate) fn delete_for_me_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::ConfirmDeleteMessage {
        chat: chat.to_owned(),
        message: message.to_owned(),
        for_everyone: false,
    })
}

/// The message menu's "Delete for everyone": its confirmation, never the
/// deletion.
pub(crate) fn delete_for_everyone_action(chat: &str, message: &str) -> Action {
    Action::ShowDialog(Dialog::ConfirmDeleteMessage {
        chat: chat.to_owned(),
        message: message.to_owned(),
        for_everyone: true,
    })
}

/// Why the message menu offers no "Delete for everyone" for a message.
/// WhatsApp deletes only our own messages for everyone, once, and only
/// within its time limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RevokeBlocker {
    NotOurs,
    Deleted,
    TooOld,
}

impl RevokeBlocker {
    #[cfg(test)]
    const ALL: [Self; 3] = [Self::NotOurs, Self::Deleted, Self::TooOld];

    /// The reason, translated, as Shift+Delete says it.
    fn said(self, locale: crate::i18n::Locale) -> String {
        use crate::i18n::gettext;
        match self {
            Self::NotOurs => gettext(locale, "Only messages you sent"),
            Self::Deleted => gettext(locale, "This message was deleted"),
            Self::TooOld => gettext(locale, "The time limit has passed"),
        }
        .into_owned()
    }
}

/// Why `message` cannot be deleted for everyone at `now`, or None when the
/// message menu offers "Delete for everyone" for it.
pub(crate) fn revoke_blocker(message: &Message, now: i64) -> Option<RevokeBlocker> {
    if !message.from_me {
        Some(RevokeBlocker::NotOurs)
    } else if matches!(message.content, Content::Revoked) {
        Some(RevokeBlocker::Deleted)
    } else if now - message.timestamp > crate::app::REVOKE_WINDOW.as_secs() as i64 {
        Some(RevokeBlocker::TooOld)
    } else {
        None
    }
}

/// What Shift+Delete says on a message the menu offers no "Delete for
/// everyone" for: the item's name and why, as the keyboard menu names an
/// unavailable entry.
pub(crate) fn revoke_refusal_said(locale: crate::i18n::Locale, blocker: RevokeBlocker) -> String {
    crate::a11y::fill(
        &crate::i18n::gettext(locale, "{option}, unavailable: {reason}"),
        &[
            (
                "option",
                &crate::i18n::gettext(locale, "Delete for everyone"),
            ),
            ("reason", &blocker.said(locale)),
        ],
    )
}

/// What the menu's "Copy text" copies, before mentions are resolved: the
/// text or caption, a location's coordinates or a contact's card.
fn copyable_text(content: &Content) -> Option<String> {
    match content {
        Content::Text { text, .. } | Content::Interactive { text, .. } => Some(text.clone()),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => caption.clone(),
        Content::Location {
            latitude,
            longitude,
            ..
        }
        | Content::LiveLocation {
            latitude,
            longitude,
            ..
        } => Some(format!("{latitude},{longitude}")),
        Content::Contact { vcard, .. } => Some(vcard.clone()),
        _ => None,
    }
}

/// What C copies from the focused message: what the menu's first copy item
/// copies, its text, or else a downloaded picture. "Copy message ID", a
/// debugging aid, does not count; a message with neither copies nothing.
pub(crate) fn copy_key_action(
    message: &Message,
    mention_names: &dyn Fn(&str) -> String,
) -> Option<Action> {
    if let Some(text) = copyable_text(&message.content) {
        let mentions = mentions_named(message, mention_names);
        return Some(Action::CopyText(markup::plain(&text, &mentions)));
    }
    match &message.content {
        Content::Image { media, .. } => media.path.clone().map(Action::CopyImage),
        _ => None,
    }
}

/// What clicking a quote does: the list moves to the replied message, which
/// it brings into view, loading older history when needed. A private reply
/// quotes a message of another chat, which opens at it.
pub(crate) fn quote_jump_action(quoted: &crate::model::Quoted) -> Action {
    match &quoted.chat {
        Some(chat) => Action::OpenMessage {
            chat: chat.clone(),
            message: quoted.id.clone(),
        },
        None => Action::ScrollTo(quoted.id.clone()),
    }
}

/// The quote's jump from the keys: the same, except that in the same chat
/// the list keeps its place until the replied message is there to move to.
pub(crate) fn quote_key_action(quoted: &crate::model::Quoted) -> Action {
    match &quoted.chat {
        Some(_) => quote_jump_action(quoted),
        None => Action::GoToReplied(quoted.id.clone()),
    }
}

fn mentions_of(view: &MenuView<'_>, message: &Message) -> Vec<markup::Mention> {
    mentions_named(message, view.mention_names)
}

fn mentions_named(
    message: &Message,
    mention_names: &dyn Fn(&str) -> String,
) -> Vec<markup::Mention> {
    message
        .mentions
        .iter()
        .map(|mention| markup::Mention {
            user: mention.user.clone(),
            name: mention_names(&mention.id),
        })
        .collect()
}

/// Stands in for one carousel card when drawing its text and actions. Only the
/// parent's identity is kept: cloning the whole message would copy every
/// card's thumbnail per card each frame, and the parent's quote and reactions
/// would repeat on each card in copied transcripts.
fn carousel_row(message: &Message, index: usize, card: &crate::model::InteractiveCard) -> Message {
    Message {
        id: format!("{}-card-{index}", message.id),
        chat: message.chat.clone(),
        sender: message.sender.clone(),
        sender_name: message.sender_name.clone(),
        from_me: message.from_me,
        timestamp: message.timestamp,
        history_order: message.history_order,
        content: Content::Interactive {
            text: card.body.clone(),
            card: None,
        },
        status: message.status,
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        edited: message.edited,
        mentions: message.mentions.clone(),
        forwarded: false,
        thumbnail: None,
    }
}

/// Where an album member's tile was drawn, for interaction tests.
pub fn album_tile_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("album-tile")
}

/// Whether an interactive button can be used now: links and copy codes
/// always, replies and lists only while connected, in a chat that takes
/// messages, on a message from someone else that was not edited.
fn interactive_enabled(
    view: &MenuView<'_>,
    message: &Message,
    button: &crate::model::InteractiveButton,
) -> bool {
    button_blocker(view, message, button).is_none()
}

fn button_blocker(
    view: &MenuView<'_>,
    message: &Message,
    button: &crate::model::InteractiveButton,
) -> Option<ButtonBlocker> {
    interactive_blocker(
        message,
        button,
        view.connected,
        view.chat.can_send(),
        view.interactive_pending,
    )
}

/// Both renderers must agree on which actions are available. Recheck at dispatch.
pub(crate) fn interactive_blocker(
    message: &Message,
    button: &crate::model::InteractiveButton,
    connected: bool,
    writable: bool,
    pending: &HashSet<(ChatId, String)>,
) -> Option<ButtonBlocker> {
    use crate::model::InteractiveAction;
    if button.url.is_some() || matches!(button.action, InteractiveAction::Copy(_)) {
        return None;
    }
    if matches!(button.action, InteractiveAction::Unavailable) {
        return Some(ButtonBlocker::Elsewhere);
    }
    if !pending.is_empty() && pending.contains(&(message.chat.clone(), message.id.clone())) {
        Some(ButtonBlocker::Sending)
    } else if !connected {
        Some(ButtonBlocker::Offline)
    } else if !writable {
        Some(ButtonBlocker::ReadOnly)
    } else if message.from_me {
        Some(ButtonBlocker::OwnMessage)
    } else if message.edited {
        Some(ButtonBlocker::Elsewhere)
    } else {
        None
    }
}

/// Why a card's button is unavailable. Each reason has its English words
/// and, in its own match arm, their translation, so a new reason cannot go
/// untranslated: the hover text and a screen reader both read the latter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonBlocker {
    Sending,
    Offline,
    ReadOnly,
    OwnMessage,
    Elsewhere,
}

impl ButtonBlocker {
    #[cfg(test)]
    const ALL: [Self; 5] = [
        Self::Sending,
        Self::Offline,
        Self::ReadOnly,
        Self::OwnMessage,
        Self::Elsewhere,
    ];

    /// Its English words, which a test checks every translation against.
    #[cfg(test)]
    fn shown(self) -> &'static str {
        match self {
            Self::Sending => "Sending reply…",
            Self::Offline => "Connect to WhatsApp to reply",
            Self::ReadOnly => "This conversation is read-only",
            Self::OwnMessage => "Reply options are for the recipient",
            Self::Elsewhere => "Open this option in WhatsApp Web or on your phone",
        }
    }

    /// As the bubble's hover text shows it and the keyboard menu speaks it,
    /// translated.
    pub(crate) fn said(self, locale: crate::i18n::Locale) -> String {
        use crate::i18n::gettext;
        match self {
            Self::Sending => gettext(locale, "Sending reply…"),
            Self::Offline => gettext(locale, "Connect to WhatsApp to reply"),
            Self::ReadOnly => gettext(locale, "This conversation is read-only"),
            Self::OwnMessage => gettext(locale, "Reply options are for the recipient"),
            Self::Elsewhere => gettext(locale, "Open this option in WhatsApp Web or on your phone"),
        }
        .into_owned()
    }
}

/// What using an interactive button does, for a click and for the message
/// menu alike. `None` for a button with nothing to do here.
pub(crate) fn interactive_action(
    message: &Message,
    index: usize,
    button: &crate::model::InteractiveButton,
) -> Option<Action> {
    use crate::model::InteractiveAction;
    if let Some(url) = &button.url {
        return Some(Action::OpenUrl(url.clone()));
    }
    match &button.action {
        InteractiveAction::Reply => Some(Action::ReplyInteractive {
            chat: message.chat.clone(),
            message: message.id.clone(),
            button: index,
            choice: None,
        }),
        InteractiveAction::Copy(code) => Some(Action::CopyText(code.clone())),
        InteractiveAction::Select(_) => {
            Some(Action::ShowDialog(crate::model::Dialog::InteractiveList {
                chat: message.chat.clone(),
                message: message.id.clone(),
                button: index,
            }))
        }
        InteractiveAction::Unavailable => None,
    }
}

/// A document's page count as its bubble and the media panel show it. Files
/// without pages, such as archives, arrive from some phones with a count of 0
/// and show none, as on the phone.
pub(super) fn page_count(locale: crate::i18n::Locale, pages: Option<u32>) -> Option<String> {
    pages.filter(|&pages| pages > 0).map(|pages| {
        crate::i18n::ngettext(locale, "{} page", "{} pages", pages)
            .replace("{}", &pages.to_string())
    })
}

/// The inside of a link preview card, a bubble's or the composer's: a
/// 64-point thumbnail (from `thumbnail`'s chat, image id and JPEG), then the
/// title, up to two lines of description and the domain, `card_width` wide.
/// Returns where it was laid out.
fn preview_layout(
    ui: &mut egui::Ui,
    palette: &Palette,
    preview: &LinkPreview,
    thumbnail: Option<(&str, &str, &[u8])>,
    card_width: f32,
) -> Rect {
    let domain = preview
        .url
        .split("://")
        .nth(1)
        .unwrap_or(&preview.url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    // Limit text to the space beside the thumbnail and keep it
    // left-aligned in own bubbles.
    let column = (card_width - if thumbnail.is_some() { 72.0 } else { 0.0 }).max(0.0);
    ui.allocate_ui_with_layout(vec2(card_width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(card_width);
        ui.horizontal(|ui| {
            if let Some((chat, id, bytes)) = thumbnail {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                // Off-screen cards are laid out too; only a visible
                // one keeps its thumbnail resident.
                if ui.is_rect_visible(rect) {
                    let uri = thumbnail_uri(ui.ctx(), chat, id, bytes);
                    egui::Image::new(uri)
                        .fit_to_exact_size(rect.size())
                        .corner_radius(4.0)
                        .paint_at(ui, rect);
                }
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(column);
                if let Some(title) = &preview.title {
                    widgets::rich_text(ui, title, theme::semibold(13.5), palette.text);
                }
                if let Some(description) = &preview.description {
                    let line = widgets::line(
                        ui,
                        description,
                        theme::regular(12.5),
                        palette.secondary,
                        ui.available_width(),
                        2,
                    );
                    let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
                    line.paint(ui, rect.min, palette.secondary);
                }
                theme::text(ui, &domain, theme::regular(12.0), palette.dim);
            });
        });
    })
    .response
    .rect
}

pub(crate) fn thumbnail_uri(ctx: &egui::Context, chat: &str, id: &str, bytes: &[u8]) -> String {
    let uri = format!(
        "bytes://thumb-{}-{}",
        chat.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>(),
        id
    );
    crate::bounded_image::include(ctx, &uri, bytes);
    uri
}

/// Height of a header row, the chat list's and the conversation's alike, so
/// their titles share a centre line.
pub(crate) const HEADER_ROW: f32 = 44.0;

/// Whether an audio sticker's sound is playing. When it starts, the
/// sticker's animation starts over, so picture and sound begin together.
#[cfg(test)]
pub(crate) fn sound_in_step(
    ctx: &egui::Context,
    id: egui::Id,
    path: &std::path::Path,
    state: crate::audio::State,
) -> bool {
    let playing = matches!(state, crate::audio::State::Playing);
    let was =
        ctx.data_mut(|data| std::mem::replace(data.get_temp_mut_or_default::<bool>(id), playing));
    if playing && !was {
        headless::fixture_playback(ctx).restart(path);
    }
    playing
}

/// Plays or stops an audio sticker's sound, fetching it first. A playing
/// sound stops rather than pauses, so the next click starts it, and the
/// picture, from the beginning together. A sound paused in the voice bar
/// starts over too, since its picture does.
pub(crate) fn sound_action(
    chat: &str,
    message: &str,
    audio: &crate::model::Motion,
    state: crate::audio::State,
) -> Action {
    match &audio.path {
        Some(_) if matches!(state, crate::audio::State::Playing) => Action::StopVoice,
        Some(path) => Action::SeekVoice {
            message: message.to_owned(),
            path: path.clone(),
            fraction: 0.0,
        },
        None => Action::ToggleMotion {
            chat: chat.to_owned(),
            message: message.to_owned(),
        },
    }
}

/// The speaker in an audio sticker's top left corner, in its bubble and in
/// its large view.
#[cfg(test)]
pub(crate) fn sound_badge(
    ui: &mut egui::Ui,
    id: egui::Id,
    picture: Rect,
    state: crate::audio::State,
    audio: &crate::model::Motion,
    locale: crate::i18n::Locale,
) -> egui::Response {
    use crate::audio::State;
    let icon = match (state, &audio.state) {
        (State::Loading, _) | (_, MediaState::Downloading) => None,
        (State::Playing, _) => Some(Icon::Volume2),
        (_, MediaState::Failed(_)) => Some(Icon::CircleAlert),
        _ => Some(Icon::VolumeX),
    };
    let response = corner_badge(ui, id, picture, icon);
    let label = match (&audio.state, state) {
        (MediaState::Failed(error), _) => error.clone(),
        (_, State::Playing) => {
            crate::i18n::gettext(locale, "Stop the sticker's sound").into_owned()
        }
        _ => crate::i18n::gettext(locale, "Play the sticker's sound").into_owned(),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    if !response.hovered() {
        return response;
    }
    response.on_hover_text(label)
}

/// The round button in a picture's top left corner: a motion photo's play
/// button or an audio sticker's speaker. `None` draws a spinner.
#[cfg(test)]
fn corner_badge(
    ui: &mut egui::Ui,
    id: egui::Id,
    picture: Rect,
    icon: Option<Icon>,
) -> egui::Response {
    let badge = Rect::from_min_size(picture.min + vec2(6.0, 6.0), Vec2::splat(28.0));
    let response = ui
        .interact(badge, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter()
        .circle_filled(badge.center(), 14.0, Color32::from_black_alpha(140));
    match icon {
        Some(icon) => theme::paint_icon(ui, icon, badge, 14.0, Color32::WHITE),
        None => theme::paint_spinner(ui, badge, 16.0, Color32::WHITE),
    }
    response
}

/// What "Fill the window" does: the video covers the window, starting it
/// when it is not the one loaded.
#[cfg(test)]
fn expand_video_action(message: &str, path: &Path) -> Action {
    Action::ExpandVideo {
        message: message.to_owned(),
        path: path.to_owned(),
    }
}

/// What the video controls need besides the video: the bubble and the view
/// covering the window share them.
#[cfg(test)]
pub(crate) struct VideoControls<'a> {
    pub player: &'a crate::video::Player,
    pub locale: crate::i18n::Locale,
    pub accent: Color32,
    /// Whether the video covers the window; its button then puts it back.
    pub expanded: bool,
    /// Whether the switch between the message and the whole window shows:
    /// a status's video has no message to go back to.
    pub window: bool,
}

/// Play/pause, the time, a seek bar, a sound switch, and the switch between
/// the message and the whole window, along the bottom of a playing video.
#[cfg(test)]
pub(crate) fn video_controls(
    ui: &mut egui::Ui,
    controls: &VideoControls<'_>,
    message: &str,
    path: &Path,
    rect: Rect,
    status: &crate::video::Status,
    actions: &mut Vec<Action>,
) {
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 32.0), rect.max);
    ui.painter().rect_filled(
        bar,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 6,
        },
        Color32::from_black_alpha(150),
    );
    let id = ui.scope_id().with(("video-controls", message));
    let toggle = Rect::from_center_size(pos2(bar.left() + 18.0, bar.center().y), Vec2::splat(26.0));
    let playing = status.state == crate::video::State::Playing;
    theme::paint_icon(
        ui,
        if playing { Icon::Pause } else { Icon::Play },
        toggle,
        16.0,
        Color32::WHITE,
    );
    let tooltip = if playing {
        crate::i18n::gettext(controls.locale, "Pause")
    } else {
        crate::i18n::gettext(controls.locale, "Play")
    };
    if ui
        .interact(toggle, id.with("toggle"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.as_ref())
        .clicked()
    {
        actions.push(Action::PlayVideo {
            message: message.to_owned(),
            path: path.to_owned(),
        });
    }
    let window =
        Rect::from_center_size(pos2(bar.right() - 18.0, bar.center().y), Vec2::splat(26.0));
    if controls.window {
        ui.ctx()
            .data_mut(|data| data.insert_temp(egui::Id::unique(("video-window", message)), window));
        theme::paint_icon(
            ui,
            if controls.expanded {
                Icon::Minimize
            } else {
                Icon::Maximize
            },
            window,
            16.0,
            Color32::WHITE,
        );
        let tooltip = if controls.expanded {
            crate::i18n::gettext(controls.locale, "Back to the message (Esc)")
        } else {
            crate::i18n::gettext(controls.locale, "Fill the window")
        };
        if ui
            .interact(window, id.with("window"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip.as_ref())
            .clicked()
        {
            actions.push(if controls.expanded {
                Action::CloseImagePreview
            } else {
                expand_video_action(message, path)
            });
        }
    }
    // Without the window switch, the sound takes its place at the end.
    let sound_x = if controls.window {
        window.left() - 15.0
    } else {
        window.center().x
    };
    let sound = Rect::from_center_size(pos2(sound_x, bar.center().y), Vec2::splat(26.0));
    let muted = controls.player.muted();
    theme::paint_icon(
        ui,
        if muted { Icon::VolumeX } else { Icon::Volume2 },
        sound,
        16.0,
        Color32::WHITE,
    );
    let tooltip = if muted {
        crate::i18n::gettext(controls.locale, "Unmute")
    } else {
        crate::i18n::gettext(controls.locale, "Mute")
    };
    if ui
        .interact(sound, id.with("sound"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.as_ref())
        .clicked()
    {
        actions.push(Action::ToggleVideoSound);
    }
    // The playback speed, cycled by a click as the voice message chip is.
    let speed_label = crate::audio::speed_label(controls.player.speed());
    let speed_galley = ui.painter().layout_no_wrap(
        speed_label,
        theme::tabular(fastframe_fonts::Weight::Medium, 11.5),
        Color32::WHITE,
    );
    let speed = Rect::from_center_size(
        pos2(
            sound.left() - 4.0 - (speed_galley.size().x + 10.0) / 2.0,
            bar.center().y,
        ),
        vec2(speed_galley.size().x + 10.0, 18.0),
    );
    ui.painter()
        .rect_filled(speed, 9.0, Color32::from_white_alpha(40));
    ui.painter().galley(
        speed.center() - speed_galley.size() / 2.0,
        speed_galley,
        Color32::WHITE,
    );
    if ui
        .interact(speed, id.with("speed"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        actions.push(Action::CycleVideoSpeed);
    }
    let time = format!(
        "{} / {}",
        crate::util::duration(status.position.as_secs() as u32),
        crate::util::duration(status.total.as_secs() as u32)
    );
    let galley = ui.painter().layout_no_wrap(
        time,
        theme::tabular(fastframe_fonts::Weight::Medium, 11.5),
        Color32::WHITE,
    );
    let text = pos2(toggle.right() + 4.0, bar.center().y - galley.size().y / 2.0);
    let track = Rect::from_min_max(
        pos2(text.x + galley.size().x + 10.0, bar.center().y - 8.0),
        pos2(speed.left() - 6.0, bar.center().y + 8.0),
    );
    ui.painter().galley(text, galley, Color32::WHITE);
    if track.width() < 12.0 {
        return;
    }
    let response = ui
        .interact(track, id.with("seek"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let pointed = response
        .interact_pointer_pos()
        .map(|pointer| ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0));
    // Seeking restarts the decoder, so a drag seeks once, where it ends.
    let fraction = match pointed {
        Some(fraction) if response.dragged() => fraction,
        _ => status.fraction(),
    };
    let line = Rect::from_center_size(track.center(), vec2(track.width(), 3.0));
    ui.painter()
        .rect_filled(line, 1.5, Color32::from_white_alpha(90));
    let played = pos2(line.left() + fraction * line.width(), line.center().y);
    ui.painter().rect_filled(
        Rect::from_min_max(line.min, pos2(played.x, line.bottom())),
        1.5,
        controls.accent,
    );
    ui.painter().circle_filled(played, 5.0, controls.accent);
    if (response.clicked() || response.drag_stopped())
        && let Some(fraction) = pointed
    {
        actions.push(Action::SeekVideo {
            message: message.to_owned(),
            fraction,
        });
    }
}

/// Side of a round video message.
#[cfg(test)]
pub(crate) const NOTE_SIDE: f32 = 220.0;

/// Voice-recording controls and live waveform.
fn recording_strip(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let (elapsed, levels, listening) = match app.recording.as_ref() {
        Some(recorder) => (recorder.elapsed(), recorder.levels(), recorder.listening()),
        None => return,
    };
    // As tall as the one-line composer it replaces, so the field keeps its
    // height while recording.
    let line_height = ui
        .painter()
        .layout_no_wrap("x".to_owned(), theme::regular(COMPOSER_SIZE), palette.text)
        .size()
        .y;
    let row_height = (line_height + COMPOSER_PADDING)
        .round()
        .max(COMPOSER_CONTROL);
    let button = row_height;
    // As in WhatsApp: discard at the start, the light and the time, the
    // waveform across the rest, and send at the end.
    ui.allocate_ui_with_layout(
        vec2(ui.available_width().max(0.0), row_height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if theme::circle_button(
                ui,
                Icon::Trash,
                button,
                palette.surface,
                palette.surface_hover,
                palette.secondary,
                crate::i18n::gettext(app.locale, "Discard").as_ref(),
            )
            .clicked()
            {
                app.actions.push(Action::CancelRecording);
            }
            // The light pulses red once sound arrives; while the microphone
            // wakes it stays dim, and the time at zero.
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            let light = if listening {
                let pulse = 0.55 + 0.45 * (elapsed.as_secs_f32() * 3.0).sin().abs();
                palette.danger.gamma_multiply(pulse)
            } else {
                palette.secondary.gamma_multiply(0.5)
            };
            ui.painter().circle_filled(dot.center(), 5.0, light);
            theme::text(
                ui,
                crate::util::duration(elapsed.as_secs() as u32),
                theme::tabular(fastframe_fonts::Weight::Medium, 14.0),
                palette.text,
            );
            // Recent audio levels, newest on the right against send.
            let spacing = ui.spacing().item_spacing.x;
            let wave_width = (ui.available_width() - button - spacing).max(0.0);
            let (rect, _) = ui.allocate_exact_size(vec2(wave_width, 28.0), Sense::hover());
            ui.ctx()
                .data_mut(|data| data.insert_temp(recording_wave_id(), rect));
            let pitch = 3.0;
            let count = (rect.width() / pitch).floor() as usize;
            let shown = &levels[levels.len().saturating_sub(count)..];
            for (index, level) in shown.iter().enumerate() {
                let height = 2.0_f32 + (level * 4.0).min(1.0) * 24.0;
                let x = rect.right() - (shown.len() - index) as f32 * pitch + 1.0;
                ui.painter().rect_filled(
                    Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(2.0, height)),
                    1.0,
                    palette.accent,
                );
            }
            if theme::circle_button(
                ui,
                Icon::Send,
                button,
                palette.accent,
                palette.accent_hover,
                palette.on_accent,
                crate::i18n::gettext(app.locale, "Send").as_ref(),
            )
            .clicked()
            {
                app.actions.push(Action::SendRecording);
            }
        },
    );
}

/// Where the recorder's waveform was drawn, for layout tests.
pub(crate) fn recording_wave_id() -> egui::Id {
    egui::Id::unique("recording-wave")
}

/// Replaces the composer while messages are selected.
fn selection_bar(app: &mut App, ui: &mut egui::Ui, chat: &str, selected: &[String]) {
    let palette = app.palette;
    let locale = app.locale;
    ui.horizontal(|ui| {
        if theme::icon_button(
            ui,
            Icon::X,
            18.0,
            palette.secondary,
            palette.text,
            &crate::i18n::gettext(locale, "Cancel selection"),
        )
        .clicked()
            || ui.input(|input| input.key_pressed(Key::Escape))
        {
            app.actions.push(Action::CancelSelection);
        }
        let count = crate::i18n::ngettext(
            locale,
            "{count} selected",
            "{count} selected",
            selected.len() as u32,
        )
        .replace("{count}", &selected.len().to_string());
        theme::text(ui, &count, theme::medium(14.5), palette.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // The selection stays open with nothing in it, as its check
            // boxes do; there is nothing to forward until one is ticked.
            let forward = ui
                .add_enabled_ui(!selected.is_empty(), |ui| {
                    theme::pill_button(
                        ui,
                        &palette,
                        &crate::i18n::gettext(locale, "Forward…"),
                        true,
                    )
                })
                .inner;
            if forward.clicked() {
                app.actions.push(Action::ShowDialog(Dialog::Forward {
                    chat: chat.to_owned(),
                    messages: selected.to_vec(),
                }));
            }
            let delete = ui
                .add_enabled_ui(!selected.is_empty(), |ui| {
                    theme::pill_button(
                        ui,
                        &palette,
                        &crate::i18n::gettext(locale, "Delete…"),
                        false,
                    )
                })
                .inner;
            // Demo/test: hold this menu open for a screenshot.
            #[cfg(any(test, feature = "demo"))]
            if app.open_selection_delete_menu {
                egui::Popup::open_id(ui.ctx(), delete.id.with("popup"));
            }
            let can_revoke = app.conversations.get(chat).is_some_and(|conversation| {
                selection_can_revoke(&conversation.messages, selected, crate::util::now())
            });
            let labels = [
                crate::i18n::gettext(app.locale, "Delete for everyone"),
                crate::i18n::gettext(app.locale, "Delete for me"),
            ];
            let width = widgets::menu_width(ui, &[&*labels[0], &*labels[1]], true);
            let mut actions = Vec::new();
            egui::Popup::menu(&delete)
                .width(width)
                .frame(widgets::menu_frame(&palette))
                .show(|ui| {
                    selection_delete_items(
                        ui,
                        &palette,
                        app.locale,
                        chat,
                        can_revoke,
                        selected,
                        &mut actions,
                    );
                });
            app.actions.extend(actions);
        });
    });
}

/// The file name to suggest when saving an attachment: the sender's name for
/// documents, the cached file's name otherwise. Path separators are dropped so
/// a crafted name cannot point the dialog somewhere else, and invisible
/// controls so it cannot disguise its extension.
pub(crate) fn attachment_name(content: &Content, path: &Path) -> String {
    let name = match content {
        Content::Document { file_name, .. } if !file_name.trim().is_empty() => file_name.clone(),
        _ => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "attachment".to_owned()),
    };
    crate::safety::plain_file_name(&name).replace(['/', '\\'], "_")
}

/// Whether a conversation has visible content. Used by tests.
#[allow(dead_code)]
pub fn has_messages(conversation: &Conversation) -> bool {
    !conversation.messages.is_empty()
}

#[allow(dead_code)]
fn status_label(status: Delivery) -> &'static str {
    match status {
        Delivery::None => "",
        Delivery::Pending => "sending",
        Delivery::Sent => "sent",
        Delivery::Delivered => "delivered",
        Delivery::Read => "read",
        Delivery::Played => "played",
        Delivery::Failed => "failed",
    }
}

#[allow(dead_code)]
fn chat_of(chat: &ChatId) -> &str {
    chat
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_native_header_slot_matches_the_original_button() {
        use super::{Icon, Kind, Palette, header_button, native_header, theme};
        let ctx = egui::Context::default();
        let palette = Palette::messages_light();
        theme::apply(&ctx, &palette);
        native_header::close();
        let mut original = None;
        for native in [false, true] {
            if native {
                native_header::begin();
            }
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = header_button(
                        ui,
                        &palette,
                        Kind::Search,
                        Icon::Search,
                        palette.secondary,
                        "Search",
                    );
                    assert_eq!(b.native, native);
                    if native {
                        assert_eq!(Some(b.response.rect), original);
                    } else {
                        original = Some(b.response.rect);
                    }
                });
            });
            output.textures_delta.clear();
        }
        native_header::close();
    }

    /// A participant named like a placeholder of the header's line goes in
    /// as they are, whoever else is typing or recording.
    #[test]
    fn a_typing_name_that_reads_like_a_placeholder_goes_in_as_it_is() {
        use super::{ChatActivity, group_activity_line};
        let english = crate::i18n::Locale::English;
        let line = |activity, names: &[&str]| group_activity_line(english, activity, names);
        assert_eq!(
            line(
                ChatActivity::Typing,
                &["Ada {last}", "Grace {names}", "{last} Hopper"]
            ),
            Some("Ada {last}, Grace {names} and {last} Hopper are typing…".into())
        );
        assert_eq!(
            line(ChatActivity::RecordingAudio, &["Ada {name}"]),
            Some("Ada {name} is recording audio…".into())
        );
        assert_eq!(line(ChatActivity::Typing, &[]), None);
    }

    /// Glass buttons leave the name no room in a narrow header (#626).
    #[test]
    fn a_vibrant_header_folds_its_buttons_rather_than_cover_the_name() {
        assert_eq!(super::name_width(1000.0), 320.0);
        assert!(super::name_width(180.0) + super::NAME_GLASS_PADDING.x <= 170.0);
        assert!(super::controls_width(4.0, true) > super::controls_width(4.0, false));
        assert!(super::header_fits(500.0, 4.0, true));
        assert!(!super::header_fits(360.0, 4.0, true));
        // Folded, More alone leaves the name room.
        assert!(super::header_fits(280.0, 1.0, true));
    }

    /// The plain header beside an info panel: four buttons take about 164
    /// points there, and counting less slid the name under Search.
    #[test]
    fn a_plain_header_folds_its_buttons_beside_the_info_panel() {
        assert!(!super::header_fits(353.0, 4.0, false));
        assert!(super::header_fits(353.0, 1.0, false));
        assert!(super::header_fits(500.0, 4.0, false));
    }

    use super::*;

    /// Each reason the keyboard menu speaks for an unavailable card button
    /// goes through gettext as its own literal, so extraction finds it and
    /// translators get it. No catalog translates them yet, and the template
    /// is regenerated on main, so this file's own gettext calls prove the
    /// literal. The test walks the same table the menu reads.
    #[test]
    fn unavailable_reasons_are_spoken_through_gettext() {
        const SOURCE: &str = include_str!("conversation.rs");
        let locale = crate::i18n::Locale::German;
        for blocker in ButtonBlocker::ALL {
            let shown = blocker.shown();
            let spoken = blocker.said(locale);
            assert_eq!(spoken, crate::i18n::gettext(locale, shown), "{blocker:?}");
            assert!(
                SOURCE.contains(&format!("gettext(locale, \"{shown}\")")),
                "{blocker:?}: {shown:?} is not a gettext literal"
            );
        }
    }

    /// "Delete for everyone" is for our own messages, not yet deleted, up to
    /// WhatsApp's time limit, as the menu has always offered it; each other
    /// case has its reason.
    #[test]
    fn delete_for_everyone_is_for_our_own_recent_messages() {
        let window = crate::app::REVOKE_WINDOW.as_secs() as i64;
        let ours = message(Content::text("Synthetic message"));
        assert_eq!(revoke_blocker(&ours, window), None, "at the limit");
        assert_eq!(
            revoke_blocker(&ours, window + 1),
            Some(RevokeBlocker::TooOld)
        );
        let theirs = Message {
            from_me: false,
            ..ours.clone()
        };
        assert_eq!(revoke_blocker(&theirs, 0), Some(RevokeBlocker::NotOurs));
        let deleted = Message {
            content: Content::Revoked,
            ..ours
        };
        assert_eq!(revoke_blocker(&deleted, 0), Some(RevokeBlocker::Deleted));
    }

    /// Each reason Shift+Delete gives goes through gettext as its own
    /// literal, so extraction finds it, and is said after the item's name as
    /// the keyboard menu names an unavailable entry.
    #[test]
    fn revoke_reasons_are_spoken_through_gettext() {
        const SOURCE: &str = include_str!("conversation.rs");
        let locale = crate::i18n::Locale::English;
        for blocker in RevokeBlocker::ALL {
            let reason = blocker.said(locale);
            assert!(
                SOURCE.contains(&format!("gettext(locale, \"{reason}\")")),
                "{blocker:?}: {reason:?} is not a gettext literal"
            );
            assert_eq!(
                revoke_refusal_said(locale, blocker),
                format!("Delete for everyone, unavailable: {reason}")
            );
        }
    }

    #[test]
    fn account_read_receipt_privacy_hides_read_ticks_only_in_outgoing_dms() {
        use crate::model::ChatKind;

        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, true),
            Delivery::Delivered
        );
        assert_eq!(
            display_delivery(Delivery::Played, true, ChatKind::Direct, true),
            Delivery::Played
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Group, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, false, ChatKind::Direct, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, false),
            Delivery::Read
        );
    }

    #[test]
    fn account_privacy_preserves_non_read_states_and_broadcasts() {
        use crate::model::ChatKind;
        for status in [
            Delivery::None,
            Delivery::Pending,
            Delivery::Sent,
            Delivery::Delivered,
            Delivery::Played,
            Delivery::Failed,
        ] {
            assert_eq!(
                display_delivery(status, true, ChatKind::Direct, true),
                status
            );
        }
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Broadcast, true),
            Delivery::Read
        );
    }

    #[test]
    fn batch_revoke_requires_every_selected_message_to_be_eligible() {
        let now = crate::util::now();
        let first = Message {
            id: "first".into(),
            chat: "synthetic-chat".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: now,
            history_order: None,
            content: Content::text("Synthetic message"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        let mut second = first.clone();
        second.id = "second".into();
        let selected = vec!["first".into(), "second".into()];
        assert!(selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = false;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = true;
        second.timestamp = now - crate::app::REVOKE_WINDOW.as_secs() as i64 - 1;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.timestamp = now;
        second.content = Content::Revoked;
        assert!(!selection_can_revoke(
            &[first.clone(), second],
            &selected,
            now
        ));
        assert!(!selection_can_revoke(&[first], &selected, now));
        assert!(!selection_can_revoke(&[], &[], now));
    }

    #[test]
    fn sender_pictures_show_in_groups_only() {
        let chat = |id: &str| Chat::new(id.into(), "Chat".into());
        assert!(shows_sender_pictures(&chat("120363012345678901@g.us")));
        assert!(!shows_sender_pictures(&chat("393331234567@s.whatsapp.net")));
        assert!(!shows_sender_pictures(&chat(
            "120363055566677788@newsletter"
        )));
    }

    fn contact(name: &str, number: &str, account: Option<&str>) -> Option<SharedContact> {
        Some(SharedContact {
            name: name.to_owned(),
            number: number.to_owned(),
            account: account.map(str::to_owned),
            first_name: None,
        })
    }

    #[test]
    fn a_shared_contact_keeps_the_first_name_of_its_card() {
        let first = |card: &str| {
            shared_contact_details(card, "Fallback")
                .expect("a contact")
                .first_name
        };
        // A first name of two words stays whole, as the card has it (#314).
        assert_eq!(
            first("BEGIN:VCARD\nN:;My Dih;;;\nFN:My Dih\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("My Dih")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;Mary;Ann;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Mary Ann")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Smith;Ada\\;Jo;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Ada;Jo")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:山田;太郎;;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("太郎")
        );
        // Without a structured first name nothing is known.
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;;;;\nTEL:+15550101234\nEND:VCARD"),
            None
        );
        assert_eq!(
            first("BEGIN:VCARD\nFN:Ada Lovelace\nTEL:+15550101234\nEND:VCARD"),
            None
        );
    }

    #[test]
    fn shared_contact_accepts_case_insensitive_vcard_property_names() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nversion:3.0\nitem1.fn:Case-insensitive name\nitem1.tel;type=cell;waid=1234567:+1 234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Case-insensitive name", "+1 234567", Some("1234567"))
        );
    }

    #[test]
    fn shared_contact_uses_first_valid_telephone_when_multiple_are_present() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Two numbers\nTEL;TYPE=HOME:+1111111\nTEL;TYPE=CELL:+2222222\nEND:VCARD",
                "Fallback",
            ),
            contact("Two numbers", "+1111111", Some("1111111"))
        );
    }

    #[test]
    fn shared_contact_prefers_lowest_vcard_tel_preference() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Preferred number\nTEL;TYPE=HOME:+1111111\nitem1.TEL;TYPE=CELL;PREF=2:+2222222\nTEL;TYPE=WORK;PREF=1:+3333333\nEND:VCARD",
                "Fallback",
            ),
            contact("Preferred number", "+3333333", Some("3333333"))
        );
    }

    #[test]
    fn shared_contact_prefers_vcard_name_and_reads_the_account_from_waid() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nVERSION:3.0\nFN:Alice Example\nitem1.TEL;waid=15550101234:+1 (555) 010-1234\nEND:VCARD",
                "Contact from sender",
            ),
            contact("Alice Example", "+1 (555) 010-1234", Some("15550101234"))
        );
    }

    #[test]
    fn a_contact_card_shows_the_number_its_buttons_use() {
        let shown = |card: &str| {
            shared_contact_number(&shared_contact_details(card, "Fallback").expect("a contact"))
        };
        // A card whose waid is not its written number shows the waid one,
        // since Chat and Add go there.
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Bank Support
TEL;waid=447700900123:+1 800 555 0100
END:VCARD"
            ),
            crate::util::phone("447700900123")
        );
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Alice
TEL:+15550101234
END:VCARD"
            ),
            crate::util::phone("15550101234")
        );
        // Without an account the card's own number is all there is.
        assert_eq!(
            shown(
                "BEGIN:VCARD
FN:Local
TEL:555 0101
END:VCARD"
            ),
            "555 0101"
        );
    }

    #[test]
    fn a_local_number_names_no_account_and_stays_readable() {
        // Without a country code the digits are not a WhatsApp account.
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Local\nTEL;TYPE=CELL:0171 1234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Local", "0171 1234567", None)
        );
    }

    #[test]
    fn shared_contact_without_vcard_name_uses_message_name_and_rejects_missing_phone() {
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nTEL:+1234567\nEND:VCARD", "Shared person"),
            contact("Shared person", "+1234567", Some("1234567"))
        );
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nFN:No phone\nEND:VCARD", "Fallback"),
            None
        );
    }

    #[test]
    fn shared_contact_details_use_the_first_vcard_when_multiple_contacts_are_shared() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Alice\nTEL:+15550101234\nEND:VCARD\nBEGIN:VCARD\nFN:Bob\nTEL:+15550105678\nEND:VCARD",
                "Several contacts",
            ),
            contact("Alice", "+15550101234", Some("15550101234"))
        );
    }

    #[test]
    fn saved_attachments_suggest_a_plain_file_name() {
        let document = |file_name: &str| Content::Document {
            media: media(None, None),
            file_name: file_name.into(),
            caption: None,
            pages: None,
        };
        let cached = Path::new("/cache/media/abc123.pdf");
        assert_eq!(attachment_name(&document("Notes.pdf"), cached), "Notes.pdf");
        assert_eq!(
            attachment_name(&document("../../.bashrc"), cached),
            ".._.._.bashrc"
        );
        assert_eq!(
            attachment_name(&document("invoice\u{202E}fdp.scr"), cached),
            "invoice_fdp.scr"
        );
        assert_eq!(attachment_name(&document("  "), cached), "abc123.pdf");
    }

    /// Builds synthetic attachment metadata for media-state and album regression tests.
    fn media(w: Option<u32>, h: Option<u32>) -> Media {
        Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: w,
            height: h,
            album: None,
            path: None,
            state: MediaState::Idle,
        }
    }

    /// Builds a synthetic picture belonging to a specified protocol album.
    fn album_picture(id: &str, album: Option<&str>, sender: &str) -> Message {
        let mut attachment = media(Some(640), Some(480));
        attachment.album = album.map(str::to_owned);
        Message {
            id: id.into(),
            chat: "chat@example".into(),
            sender: sender.into(),
            sender_name: None,
            from_me: false,
            timestamp: 1,
            history_order: None,
            content: Content::Image {
                motion: None,
                caption: None,
                media: attachment,
            },
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    /// Checks that consecutive compatible media sharing an album parent are displayed together.
    #[test]
    fn consecutive_items_with_the_same_protocol_album_are_grouped() {
        let messages = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "alice"),
            album_picture("three", Some("album-2"), "alice"),
        ];
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages, 2).is_none());
    }

    /// A protocol album splits at the local day boundary even when its identity stays the same.
    #[test]
    fn album_runs_stop_at_the_local_calendar_day_boundary() {
        let (_, midnight) = crate::util::day_bounds(jiff::civil::date(2026, 9, 20)).unwrap();
        let mut messages: Vec<_> = ["one", "two", "three", "four"]
            .iter()
            .map(|id| album_picture(id, Some("album-1"), "alice"))
            .collect();
        for (message, offset) in messages.iter_mut().zip([-2, -1, 1, 2]) {
            message.timestamp = midnight + offset;
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert_eq!(album_run(&messages, 2).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages[1..3], 0).is_none());
    }

    /// The phone groups a run of pictures that carry no album id (#733).
    #[test]
    fn four_pictures_in_a_row_group_without_an_album_id() {
        let mut messages: Vec<_> = ["one", "two", "three", "four", "five"]
            .iter()
            .map(|id| album_picture(id, None, "alice"))
            .collect();
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(5));
        assert!(album_run(&messages, 1).is_none(), "drawn with the first");
        assert!(album_continues(&messages, 3));
        assert!(!album_continues(&messages, 0));
        assert_eq!(row_starts(&messages, false), [0]);
        assert_eq!(row_starts(&messages, true).len(), 5);
        // Three are not enough, and a caption stands alone.
        assert!(album_run(&messages[..3], 0).is_none());
        if let Content::Image { caption, .. } = &mut messages[2].content {
            *caption = Some("Look".into());
        }
        assert!(album_run(&messages, 0).is_none());
        assert_eq!(row_starts(&messages, false).len(), 5);
    }

    /// A pause between batches of loose pictures keeps them apart (#1068),
    /// even when both batches fall on the same day.
    #[test]
    fn loose_pictures_split_when_the_sender_pauses() {
        let base = 1_700_000_000;
        let mut messages: Vec<_> = [
            "one", "two", "three", "four", "five", "six", "seven", "eight",
        ]
        .iter()
        .map(|id| album_picture(id, None, "alice"))
        .collect();
        for (message, offset) in messages.iter_mut().zip([0, 10, 20, 30, 600, 610, 620, 630]) {
            message.timestamp = base + offset;
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(4));
        assert_eq!(album_run(&messages, 4).map(<[Message]>::len), Some(4));
        assert!(album_run(&messages, 3).is_none());
        assert_eq!(row_starts(&messages, false), [0, 4]);
        assert!(album_continues(&messages, 5));
        assert!(!album_continues(&messages, 4));
    }

    /// A batch with no real pause stays one album, however slowly it arrives.
    #[test]
    fn loose_pictures_stay_together_without_a_pause() {
        let base = 1_700_000_000;
        let mut messages: Vec<_> = ["one", "two", "three", "four", "five"]
            .iter()
            .map(|id| album_picture(id, None, "alice"))
            .collect();
        for (index, message) in messages.iter_mut().enumerate() {
            message.timestamp = base + index as i64 * (LOOSE_ALBUM_GAP - 1);
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(5));
        assert_eq!(row_starts(&messages, false), [0]);
    }

    /// Checks that grouping never combines unrelated pictures or messages from different senders.
    #[test]
    fn unrelated_or_different_sender_pictures_are_not_grouped() {
        let unrelated = vec![
            album_picture("one", None, "alice"),
            album_picture("two", None, "alice"),
        ];
        assert!(album_run(&unrelated, 0).is_none());
        let senders = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "bob"),
        ];
        assert!(album_run(&senders, 0).is_none());
    }

    fn message(content: Content) -> Message {
        Message {
            id: "m1".into(),
            chat: "peer@s.whatsapp.net".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: 0,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            history_order: None,
        }
    }

    /// #947: a capital's ink sits in the middle of a one-line bubble, to
    /// half a point. With 6 above and 5 below it sat a point low.
    #[test]
    fn a_capital_is_centred_in_a_text_bubble() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let margin = bubble_margin(&Palette::dark(), &message(Content::text("H")), false);
        let mut job = egui::text::LayoutJob::default();
        job.append(
            "H",
            0.0,
            egui::TextFormat::simple(theme::regular(BODY_SIZE), Color32::WHITE),
        );
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_job(job.clone());
            let ink = margin.top as f32 + fastframe_ui::paint::cap_middle(&ctx, &galley);
            let bubble = (margin.top + margin.bottom) as f32 / 2.0 + galley.rect.height() / 2.0;
            assert!(
                (ink - bubble).abs() <= 0.5,
                "the ink centres at {ink}, the bubble at {bubble}"
            );
        });
        output.textures_delta.clear();
    }

    /// The unread divider skips the rows the unread count leaves out, so the
    /// count-th real incoming message is the right one.
    #[test]
    fn the_unread_divider_skips_rows_that_are_not_counted() {
        let incoming = |id: &str, content: Content| {
            let mut row = message(content);
            row.id = id.into();
            row.from_me = false;
            row
        };
        let rows = vec![
            incoming("old", Content::text("old")),
            incoming(
                "fs-whats-timer-1",
                Content::DisappearingTimer { seconds: 86_400 },
            ),
            incoming(
                "fs-whats-call-1",
                Content::Call {
                    video: false,
                    status: crate::model::CallStatus::Missed,
                    duration: 0,
                    group: false,
                    participants: None,
                },
            ),
            incoming("newest", Content::text("newest")),
        ];
        assert_eq!(unread_divider_message(&rows, 1).unwrap().id, "newest");
        // Neither local row is counted, so the second real message is chosen.
        assert_eq!(unread_divider_message(&rows, 2).unwrap().id, "old");
    }

    #[test]
    fn timer_notices_break_message_runs_on_both_sides() {
        for from_me in [false, true] {
            let text = Message {
                from_me,
                ..message(Content::text("Hello"))
            };
            let notice = Message {
                content: Content::DisappearingTimer { seconds: 86_400 },
                ..text.clone()
            };
            assert!(same_run(&text, &text));
            assert!(!same_run(&text, &notice));
            assert!(!same_run(&notice, &text));
            assert!(!same_run(&notice, &notice));
            let rows = [text.clone(), notice, text];
            assert!(last_of_run(&rows, 0));
            for palette in [Palette::dark(), Palette::messages()] {
                assert!(last_bubble_of_run(&palette, &rows, 0));
                assert!(last_bubble_of_run(&palette, &rows, 2));
            }
        }
    }

    #[test]
    fn timer_notices_return_a_navigation_response_without_selection() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let notice = message(Content::DisappearingTimer { seconds: 86_400 });
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 300.0))),
                    ..Default::default()
                },
                |ui| {
                    let response = bubble(
                        ui,
                        view,
                        &notice,
                        None,
                        RunPlace {
                            show_sender: false,
                            show_avatar: false,
                            tailed: false,
                        },
                        &mut actions,
                    )
                    .expect("the notice needs a response for scroll and focus handling");
                    assert!(response.rect.is_positive());
                    assert!(!response.sense.senses_click());
                    assert!(!response.sense.senses_drag());
                },
            );
            output.textures_delta.clear();
            assert!(!crate::app::can_select(&notice.content));
            assert!(actions.is_empty());
            assert!(view.copy_rows.unwrap().lock().unwrap().is_empty());
        });
    }

    /// The menu offers the viewer for a message the album takes and a file
    /// that is still on disk. A recorded path whose file was deleted elsewhere
    /// offers nothing, or the click would fall back to opening a file that is
    /// not there.
    #[test]
    fn the_viewer_item_needs_a_file_that_is_still_here() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |path: &Path| {
            message(Content::Image {
                media: Media {
                    path: Some(path.to_path_buf()),
                    ..media(None, None)
                },
                caption: None,
                motion: None,
            })
        };

        let photo = dir.path().join("photo.png");
        std::fs::write(&photo, b"jpeg").unwrap();
        let downloaded = picture(&photo);
        assert_eq!(viewer_file(&downloaded), Some(photo.as_path()));

        let deleted = dir.path().join("deleted.png");
        let gone = picture(&deleted);
        assert_eq!(
            viewer_file(&gone),
            None,
            "a path with no file offers nothing"
        );

        // A GIF plays inline as an animation, so the album leaves it out.
        let animation = dir.path().join("animation.gif");
        std::fs::write(&animation, b"gif").unwrap();
        let inline = picture(&animation);
        assert_eq!(viewer_file(&inline), None);

        // Neither does a message whose file was never downloaded.
        let pending = message(Content::Image {
            media: media(None, None),
            caption: None,
            motion: None,
        });
        assert_eq!(viewer_file(&pending), None);
    }

    #[test]
    fn picture_placeholder_matches_decoded_dimensions() {
        for limit in [200.0, PICTURE_WIDTH] {
            for (width, height) in [(900, 1200), (600, 1600), (1600, 900)] {
                assert_eq!(
                    frame_size(
                        &media(Some(width), Some(height)),
                        None,
                        limit,
                        PICTURE_HEIGHT
                    ),
                    fit_picture(width as f32, height as f32, limit, PICTURE_HEIGHT),
                    "decoding a {width}x{height} photo must not shift the transcript"
                );
            }
        }
    }

    #[test]
    fn reaction_affordance_action_targets_the_message_it_belongs_to() {
        let action = open_reaction_picker_action("chat@example", "message-42", false);
        assert!(matches!(
            action,
            Action::OpenReactionPicker { chat, message, beside_menu: false, from_list: false }
                if chat == "chat@example" && message == "message-42"
        ));
    }

    #[test]
    fn reaction_affordance_sits_beside_the_bubble_without_clipping() {
        let bounds = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let incoming = Rect::from_min_max(pos2(20.0, 20.0), pos2(140.0, 80.0));
        let outgoing = Rect::from_min_max(pos2(260.0, 20.0), pos2(380.0, 80.0));

        let incoming_button = reaction_affordance_rect(incoming, bounds, false);
        let outgoing_button = reaction_affordance_rect(outgoing, bounds, true);

        assert!(incoming_button.left() > incoming.right());
        assert!(outgoing_button.right() < outgoing.left());
        assert!(bounds.contains_rect(incoming_button));
        assert!(bounds.contains_rect(outgoing_button));

        let edge = Rect::from_min_max(pos2(360.0, 260.0), pos2(398.0, 298.0));
        assert!(bounds.contains_rect(reaction_affordance_rect(edge, bounds, false)));
    }

    #[test]
    fn reaction_affordance_stays_visible_while_crossing_to_its_button() {
        let bubble = Rect::from_min_max(pos2(20.0, 20.0), pos2(140.0, 80.0));
        let button = Rect::from_min_max(pos2(146.0, 24.0), pos2(172.0, 50.0));

        assert!(reaction_affordance_visible(
            Some(bubble.center()),
            bubble,
            button
        ));
        assert!(reaction_affordance_visible(
            Some(button.center()),
            bubble,
            button
        ));
        assert!(!reaction_affordance_visible(
            Some(pos2(300.0, 200.0)),
            bubble,
            button
        ));
        assert!(!reaction_affordance_visible(None, bubble, button));
    }

    /// One pinned row, as the archive hands it over.
    fn pinned(chat: &str, id: &str) -> crate::archive::Pinned {
        crate::archive::Pinned {
            chat: chat.to_owned(),
            id: id.to_owned(),
            pinned_at: 1,
            expires_at: i64::MAX,
            text: format!("message {id}"),
            from_me: false,
            sent_at: 1,
            pinner: crate::archive::Pinner {
                by_me: true,
                sender: String::new(),
            },
        }
    }

    #[test]
    fn a_pin_notice_names_who_pinned_the_message() {
        let names = |id: &str, _: Option<&str>| id.split('@').next().unwrap_or(id).to_owned();
        let mut row = pinned("1@s.whatsapp.net", "m1");
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "You pinned a message"
        );

        row.pinner = crate::archive::Pinner {
            by_me: false,
            sender: "bob@s.whatsapp.net".to_owned(),
        };
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "bob pinned a message"
        );

        // An archive that does not say who pinned it still shows the pin.
        row.pinner.sender.clear();
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "A message was pinned"
        );
    }

    #[test]
    fn an_expired_pin_leaves_the_line_under_the_header() {
        let mut gone = pinned("1@s.whatsapp.net", "m2");
        gone.expires_at = 1_000;
        let mut live = pinned("1@s.whatsapp.net", "m1");
        live.expires_at = 2_000;

        let rows = live_pins(&[gone, live.clone()], 1_500);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "m1");
        assert!(
            live_pins(&[live], 2_000).is_empty(),
            "the moment it runs out, it leaves"
        );
    }

    #[test]
    fn an_open_pin_asks_for_a_frame_when_it_expires() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        let mut row = pinned(&chat.id, "m1");
        row.expires_at = crate::util::now() + 30;
        app.chat_pins.insert(chat.id.clone(), vec![row]);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            pin_banner(&mut app, ui, &chat);
        });
        output.textures_delta.clear();
        let delay = output
            .viewport_output
            .values()
            .map(|viewport| viewport.repaint_delay)
            .min()
            .unwrap_or(std::time::Duration::MAX);
        assert!(
            delay.as_secs() <= 31,
            "the banner wakes when the pin runs out"
        );
    }

    #[test]
    fn a_pin_notice_sits_above_the_message_that_followed_its_pin() {
        // `chat_pins` hands the newest pin over first. A pin at 100 and one at
        // 500 belong above the messages at 200 and 600, one each.
        let mut newest_first = vec![
            pinned("1@s.whatsapp.net", "c"),
            pinned("1@s.whatsapp.net", "a"),
        ];
        newest_first[0].pinned_at = 500;
        newest_first[1].pinned_at = 100;

        let ordered = pin_notices_in_time_order(&newest_first);
        assert_eq!(
            ordered.iter().map(|row| row.pinned_at).collect::<Vec<_>>(),
            [100, 500],
            "the list goes back into time order before it is placed"
        );
        assert_eq!(notices_above(&ordered[..], 200), 1, "one notice above 200");
        assert_eq!(notices_above(&ordered[1..], 600), 1, "and one above 600");

        // Handed over unsorted, both would pile above the later message, which
        // is the bug this keeps out.
        assert_eq!(notices_above(&newest_first[..], 200), 0);
    }

    #[test]
    fn the_pin_line_shows_the_newest_pin_and_a_click_walks_the_rest() {
        let rows = vec![
            pinned("1@s.whatsapp.net", "newest"),
            pinned("1@s.whatsapp.net", "middle"),
            pinned("1@s.whatsapp.net", "oldest"),
        ];
        // Nothing shown yet, or the shown pin gone: the newest.
        assert_eq!(shown_pin(&rows, None), 0);
        assert_eq!(shown_pin(&rows, Some("unpinned")), 0);
        assert_eq!(shown_pin(&rows, Some("middle")), 1);
        // Each click moves on to the next older pin and wraps to the newest.
        assert_eq!(next_pin(3, 0), 1);
        assert_eq!(next_pin(3, 1), 2);
        assert_eq!(next_pin(3, 2), 0);
        // One pin is its own next pin.
        assert_eq!(next_pin(1, 0), 0);
    }

    #[test]
    fn the_pin_bar_has_a_segment_per_pin_inside_the_line() {
        for count in 1..=3 {
            let segments = pin_bar_segments(10.0, 28.0, count);
            assert_eq!(segments.len(), count);
            assert!((segments[0].0 - 10.0).abs() < 0.01);
            assert!((segments[count - 1].1 - 38.0).abs() < 0.01, "{segments:?}");
            for pair in segments.windows(2) {
                assert!(pair[1].0 > pair[0].1, "segments do not touch: {segments:?}");
            }
        }
    }

    #[test]
    fn a_click_on_the_pin_line_opens_the_pin_and_shows_the_next() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        app.chat_pins.insert(
            chat.id.clone(),
            vec![pinned(&chat.id, "newest"), pinned(&chat.id, "older")],
        );
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0));
        // Clicks a second apart, so none of them counts as a double click.
        let clock = std::cell::Cell::new(0.0);
        let frame = |events: Vec<egui::Event>, app: &mut App, step: f64| {
            clock.set(clock.get() + step);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(clock.get()),
                    events,
                    ..Default::default()
                },
                |ui| pin_banner(app, ui, &chat),
            );
            output.textures_delta.clear();
        };
        let at = pos2(300.0, PIN_ROW_HEIGHT / 2.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // The line has to be laid out once before it can take a click.
        frame(vec![egui::Event::PointerMoved(at)], &mut app, 1.0);
        let mut opened = Vec::new();
        for _ in 0..3 {
            frame(
                vec![egui::Event::PointerMoved(at), press(true)],
                &mut app,
                1.0,
            );
            frame(vec![press(false)], &mut app, 0.05);
            for action in app.actions.drain(..) {
                if let Action::OpenMessage { message, .. } = action {
                    opened.push(message);
                }
            }
        }
        assert_eq!(opened, ["newest", "older", "newest"]);
    }

    #[test]
    fn a_loose_reply_card_spans_its_media_and_grows_only_to_a_quote_width() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let quoted = |summary: &str| crate::model::Quoted {
                labelled: None,
                chat: None,
                id: "original".into(),
                sender: "1@s.whatsapp.net".into(),
                sender_name: Some("Ada".into()),
                summary: summary.into(),
                mentions: Vec::new(),
            };
            let long = "A long quoted message that runs well past the sticker under it.".repeat(3);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(
                    reply_card_width(ui, view, &quoted("Ok"), STICKER_SIDE, 600.0),
                    STICKER_SIDE
                );
                assert_eq!(
                    reply_card_width(ui, view, &quoted(&long), STICKER_SIDE, 600.0),
                    CARD_WIDTH
                );
                // A narrow window narrows the card with the media.
                assert_eq!(
                    reply_card_width(ui, view, &quoted(&long), NOTE_SIDE, 150.0),
                    150.0
                );
            });
            output.textures_delta.clear();
        });
        let mut message = crate::archive::fixture_message("1@s.whatsapp.net", "reply", 0, false);
        message.content = Content::Sticker {
            media: Media {
                mime: "image/webp".into(),
                size: 1,
                width: Some(128),
                height: Some(512),
                album: None,
                path: None,
                state: MediaState::Idle,
            },
            animated: false,
            audio: None,
        };
        assert_eq!(loose_media_width(&message), Some(STICKER_SIDE / 4.0));
        assert!(!loose_reply(&message), "a sticker without a quote");
        message.quoted = Some(crate::model::Quoted {
            labelled: None,
            chat: None,
            id: "original".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: None,
            summary: "Hi".into(),
            mentions: Vec::new(),
        });
        assert!(loose_reply(&message));
        message.content = Content::text("Hi");
        assert!(!loose_reply(&message), "a text reply keeps its bubble");
    }

    #[test]
    fn the_footer_takes_a_slot_only_for_the_marks_on_the_bubble() {
        let ctx = egui::Context::default();
        let mut clock = 0.0;
        let mut plain = 0.0;
        let mut pinned = 0.0;
        let mut both = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                let message = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, false);
                clock = clock_width(ui, &message);
                plain = footer_width(ui, crate::i18n::Locale::default(), &message, false, false);
                pinned = footer_width(ui, crate::i18n::Locale::default(), &message, false, true);
                both = footer_width(ui, crate::i18n::Locale::default(), &message, true, true);
            },
        );
        output.textures_delta.clear();
        // Measured against the clock the reader's own format produces, not a
        // number that only holds on a 24-hour one: the same footer is a third
        // wider where the system shows "12:00 AM".
        assert!(
            (plain - clock).abs() < 0.01,
            "a message without a mark is just the clock, {plain} vs {clock}"
        );
        assert!(
            (pinned - clock - FOOTER_MARK_SLOT).abs() < 0.5,
            "a pin takes one slot, {pinned} vs {clock}"
        );
        assert!(
            (both - clock - FOOTER_MARK_SLOT * 2.0).abs() < 0.5,
            "a star and a pin take one slot each, {both} vs {clock}"
        );
    }

    #[test]
    fn the_footer_paints_a_pin_mark_when_the_message_is_pinned() {
        let ctx = egui::Context::default();
        with_still_view(|view| {
            let shapes = |pinned: bool| {
                let message = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, false);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer(ui, view, &message, None, false, pinned, &mut Vec::new());
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(
                shapes(true),
                shapes(false) + 1,
                "a pinned message paints one extra mark"
            );
        });
    }

    #[test]
    fn picture_frames_keep_their_shape_within_the_limit() {
        let landscape = frame_size(&media(Some(1600), Some(1200)), None, 340.0, PICTURE_HEIGHT);
        assert!((landscape.x - 340.0).abs() < 0.01);
        assert!((landscape.y - 255.0).abs() < 0.01);
        let tall = frame_size(&media(Some(600), Some(1200)), None, 340.0, PICTURE_HEIGHT);
        assert!(tall.y > 340.0 && tall.y <= PICTURE_HEIGHT);
        let exact = fit_picture(900.0, 1600.0, PICTURE_WIDTH, PICTURE_HEIGHT);
        assert!((exact.y - PICTURE_HEIGHT).abs() < 0.01);
        assert!(exact.x < PICTURE_WIDTH);
        let unknown = frame_size(&media(None, None), Some((16, 9)), 340.0, PICTURE_HEIGHT);
        assert!(unknown.x > unknown.y);
        let tiny = frame_size(&media(Some(40), Some(40)), None, 340.0, PICTURE_HEIGHT);
        assert!(tiny.x >= 120.0);
    }

    #[test]
    fn the_footer_reserves_a_slot_only_when_the_message_is_starred() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut clock = 0.0;
        let mut incoming = 0.0;
        let mut starred = 0.0;
        let mut own = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                let from_them = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, false);
                let from_me = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, true);
                clock = clock_width(ui, &from_them);
                incoming =
                    footer_width(ui, crate::i18n::Locale::default(), &from_them, false, false);
                starred = footer_width(ui, crate::i18n::Locale::default(), &from_them, true, false);
                own = footer_width(ui, crate::i18n::Locale::default(), &from_me, false, false);
            },
        );
        output.textures_delta.clear();
        // Measured against the clock the reader's own format produces, not a
        // number that only holds on a 24-hour one: the same footer is a third
        // wider where the system shows "12:00 AM".
        assert!(
            (incoming - clock).abs() < 0.01,
            "a plain incoming footer is just the clock, {incoming} vs {clock}"
        );
        assert!(
            (starred - clock - FOOTER_MARK_SLOT).abs() < 0.5,
            "a star adds one mark slot, {starred} vs {clock}"
        );
        assert!(
            (own - incoming - 19.0).abs() < 0.5,
            "our own messages add the delivery ticks, {own} vs {incoming}"
        );
    }

    #[test]
    fn right_clicking_a_link_in_a_message_offers_copy_link() {
        fn run_bubble(
            ctx: &egui::Context,
            msg: &Message,
            events: Vec<egui::Event>,
        ) -> (egui::FullOutput, Vec<Action>) {
            let mut actions = Vec::new();
            let mut output = None;
            with_still_view(|view| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 400.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        bubble(
                            ui,
                            view,
                            msg,
                            None,
                            RunPlace {
                                show_sender: false,
                                show_avatar: false,
                                tailed: false,
                            },
                            &mut actions,
                        );
                    },
                );
                out.textures_delta.clear();
                output = Some(out);
            });
            (output.unwrap(), actions)
        }

        fn menu_button_rect(output: &egui::FullOutput, label: &str) -> Option<Rect> {
            let tree = output.platform_output.accesskit_update.as_ref()?;
            tree.nodes.iter().find_map(|(_, node)| {
                if node.label() == Some(label) {
                    let b = node.bounds()?;
                    Some(Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ))
                } else {
                    None
                }
            })
        }

        fn click_events(pos: egui::Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        }

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);

        let text = "See https://example.com/docs and https://rust-lang.org today";
        let msg = message(Content::text(text));

        // Initial layout pass so body rect and link positions exist.
        run_bubble(&ctx, &msg, Vec::new());
        let body = ctx
            .data(|data| data.get_temp::<Rect>(bubble_id("1@s.whatsapp.net", &msg.id).with("body")))
            .expect("body rect");
        let mid_y = body.center().y;
        let laid = {
            let mut result = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    let style = markup::Style {
                        message_emoji: true,
                        size: BODY_SIZE,
                        color: Color32::WHITE,
                        secondary: Color32::GRAY,
                        link: Color32::LIGHT_BLUE,
                        mention: Color32::GREEN,
                    };
                    result = Some(markup::layout(ui, text, &[], &style, body.width() + 2.0));
                },
            );
            result.unwrap()
        };
        let point_for = |target: Option<&str>| {
            (0..=(body.width() as i32))
                .map(|dx| pos2(body.left() + dx as f32, mid_y))
                .find(|&p| link_at_pos(&laid, body.min, p) == target)
                .unwrap_or_else(|| panic!("no point found for {target:?}"))
        };
        let plain_pos = point_for(None);
        let first_link_pos = point_for(Some("https://example.com/docs"));
        let second_link_pos = point_for(Some("https://rust-lang.org"));

        let open_menu_at = |msg: &Message, pos: egui::Pos2| {
            run_bubble(&ctx, msg, click_events(pos, egui::PointerButton::Secondary));
            run_bubble(&ctx, msg, Vec::new()).0
        };

        let click_menu_item = |msg: &Message, pos: egui::Pos2| {
            let (_, actions) =
                run_bubble(&ctx, msg, click_events(pos, egui::PointerButton::Primary));
            // Let the closed popup's layer clear before the next right-click.
            run_bubble(&ctx, msg, Vec::new());
            actions
        };

        // 1. Right-click first link -> "Copy link" appears and copies only the first URL.
        let out = open_menu_at(&msg, first_link_pos);
        let copy_link_rect = menu_button_rect(&out, "Copy link")
            .expect("Copy link should appear when right-clicking a link");
        let actions = click_menu_item(&msg, copy_link_rect.center());
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::CopyText(copied) if copied == "https://example.com/docs"
            )),
            "expected CopyText for first link, got {actions:?}"
        );

        // 2. Right-click second link -> copies only the second URL.
        let out = open_menu_at(&msg, second_link_pos);
        let copy_link_rect =
            menu_button_rect(&out, "Copy link").expect("Copy link should appear for second link");
        let actions = click_menu_item(&msg, copy_link_rect.center());
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::CopyText(copied) if copied == "https://rust-lang.org"
            )),
            "expected CopyText for second link, got {actions:?}"
        );

        // 3. Right-click surrounding plain text -> "Copy link" must NOT appear.
        let out = open_menu_at(&msg, plain_pos);
        assert!(
            menu_button_rect(&out, "Copy text").is_some(),
            "Copy text should still appear on plain text"
        );
        assert!(
            menu_button_rect(&out, "Copy link").is_none(),
            "Copy link must not appear when right-clicking plain text"
        );

        // 4. Right-click a link preview card -> "Copy link" copies preview.url.
        // Use a fresh context so the menu still open from step 3 does not cover the card.
        let preview_ctx = egui::Context::default();
        preview_ctx.enable_accesskit();
        crate::theme::install(&preview_ctx);
        let preview_msg = message(Content::Text {
            text: "Read this article".to_owned(),
            preview: Some(LinkPreview {
                url: "https://example.com/article".to_owned(),
                title: Some("Example Article".to_owned()),
                description: Some("Summary".to_owned()),
            }),
        });
        run_bubble(&preview_ctx, &preview_msg, Vec::new());
        let preview_rect = preview_ctx
            .data(|data| {
                data.get_temp::<Rect>(
                    bubble_id("1@s.whatsapp.net", &preview_msg.id).with("preview"),
                )
            })
            .expect("preview rect");
        run_bubble(
            &preview_ctx,
            &preview_msg,
            click_events(preview_rect.center(), egui::PointerButton::Secondary),
        );
        let (out, _) = run_bubble(&preview_ctx, &preview_msg, Vec::new());
        let copy_link_rect = menu_button_rect(&out, "Copy link")
            .expect("Copy link should appear when right-clicking a preview card");
        let (_, actions) = run_bubble(
            &preview_ctx,
            &preview_msg,
            click_events(copy_link_rect.center(), egui::PointerButton::Primary),
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::CopyText(copied) if copied == "https://example.com/article"
            )),
            "expected CopyText for preview link, got {actions:?}"
        );
    }

    #[test]
    fn copyable_link_handles_web_email_and_phone_urls() {
        assert_eq!(
            copyable_link("https://example.com/path"),
            Some("https://example.com/path")
        );
        assert_eq!(
            copyable_link("mailto:hello@example.com"),
            Some("hello@example.com")
        );
        assert_eq!(
            copyable_link("MAILTO:hello@example.com"),
            Some("hello@example.com")
        );
        assert_eq!(copyable_link("tel:+15550109999"), None);
    }

    #[test]
    fn right_clicking_a_link_in_album_caption_and_carousel_card_offers_copy_link() {
        fn menu_button_rect(output: &egui::FullOutput, label: &str) -> Option<Rect> {
            let tree = output.platform_output.accesskit_update.as_ref()?;
            tree.nodes.iter().find_map(|(_, node)| {
                if node.label() == Some(label) {
                    let b = node.bounds()?;
                    Some(Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ))
                } else {
                    None
                }
            })
        }

        fn click_events(pos: egui::Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        }

        fn link_point(ctx: &egui::Context, body: Rect, text: &str, target: &str) -> egui::Pos2 {
            let mut laid = None;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 500.0))),
                    ..Default::default()
                },
                |ui| {
                    let style = markup::Style {
                        message_emoji: true,
                        size: BODY_SIZE,
                        color: Color32::WHITE,
                        secondary: Color32::GRAY,
                        link: Color32::LIGHT_BLUE,
                        mention: Color32::GREEN,
                    };
                    laid = Some(markup::layout(ui, text, &[], &style, body.width() + 2.0));
                },
            );
            let laid = laid.unwrap();
            let mid_y = body.center().y;
            (0..=(body.width() as i32))
                .map(|dx| pos2(body.left() + dx as f32, mid_y))
                .find(|&p| link_at_pos(&laid, body.min, p) == Some(target))
                .unwrap_or_else(|| panic!("no point found for {target:?}"))
        }

        // 1. Non-first album member caption with a link.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let caption_text = "See https://example.com/album";
        let first = Message {
            id: "alb-1".into(),
            ..message(Content::Image {
                media: media(Some(400), Some(300)),
                caption: None,
                motion: None,
            })
        };
        let second = Message {
            id: "alb-2".into(),
            ..message(Content::Image {
                media: media(Some(400), Some(300)),
                caption: Some(caption_text.into()),
                motion: None,
            })
        };
        let members = [first.clone(), second];
        let run_album = |events: Vec<egui::Event>| {
            let mut actions = Vec::new();
            let mut output = None;
            with_still_view(|view| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 500.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        bubble(
                            ui,
                            view,
                            &members[0],
                            Some(&members),
                            RunPlace {
                                show_sender: false,
                                show_avatar: false,
                                tailed: false,
                            },
                            &mut actions,
                        );
                    },
                );
                out.textures_delta.clear();
                output = Some(out);
            });
            (output.unwrap(), actions)
        };
        run_album(Vec::new());
        let body = ctx
            .data(|data| data.get_temp::<Rect>(bubble_id("1@s.whatsapp.net", "alb-2").with("body")))
            .expect("second album member caption rect");
        let link_pos = link_point(&ctx, body, caption_text, "https://example.com/album");
        run_album(click_events(link_pos, egui::PointerButton::Secondary));
        let (out, _) = run_album(Vec::new());
        let copy_link_rect = menu_button_rect(&out, "Copy link")
            .expect("Copy link should appear for a non-first album member caption");
        let (_, actions) = run_album(click_events(
            copy_link_rect.center(),
            egui::PointerButton::Primary,
        ));
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::CopyText(copied) if copied == "https://example.com/album"
            )),
            "expected CopyText for album caption link, got {actions:?}"
        );

        // 2. Multi-card carousel: visible card link offers Copy link, while
        // clipped text from the next card extending into the bubble margin does not.
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let card_text = "Visit https://example.com/card";
        let clipped_text = "https://example.com/clipped-card";
        let carousel_msg = Message {
            id: "car-parent".into(),
            ..message(Content::Interactive {
                text: String::new(),
                card: Some(Box::new(crate::model::InteractiveCard {
                    body: String::new(),
                    buttons: Vec::new(),
                    image: None,
                    needs_phone: false,
                    carousel: vec![
                        crate::model::InteractiveCard {
                            body: card_text.into(),
                            buttons: Vec::new(),
                            image: None,
                            needs_phone: false,
                            carousel: Vec::new(),
                            thumbnail: None,
                        },
                        crate::model::InteractiveCard {
                            body: clipped_text.into(),
                            buttons: Vec::new(),
                            image: None,
                            needs_phone: false,
                            carousel: Vec::new(),
                            thumbnail: None,
                        },
                    ],
                    thumbnail: None,
                })),
            })
        };
        let run_carousel = |events: Vec<egui::Event>| {
            let mut actions = Vec::new();
            let mut output = None;
            let mut bubble_rect = Rect::NOTHING;
            with_still_view(|view| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 500.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        bubble(
                            ui,
                            view,
                            &carousel_msg,
                            None,
                            RunPlace {
                                show_sender: false,
                                show_avatar: false,
                                tailed: false,
                            },
                            &mut actions,
                        );
                        bubble_rect = ui.min_rect();
                    },
                );
                out.textures_delta.clear();
                output = Some(out);
            });
            (output.unwrap(), actions, bubble_rect)
        };
        let (_, _, bubble_rect) = run_carousel(Vec::new());
        let card_body = ctx
            .data(|data| {
                data.get_temp::<Rect>(
                    bubble_id("1@s.whatsapp.net", "car-parent-card-0").with("body"),
                )
            })
            .expect("carousel card 0 body rect");
        let card_link_pos = link_point(&ctx, card_body, card_text, "https://example.com/card");
        run_carousel(click_events(card_link_pos, egui::PointerButton::Secondary));
        let (out, _, _) = run_carousel(Vec::new());
        let copy_link_rect = menu_button_rect(&out, "Copy link")
            .expect("Copy link should appear for a visible carousel card link");
        let (_, actions, _) = run_carousel(click_events(
            copy_link_rect.center(),
            egui::PointerButton::Primary,
        ));
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::CopyText(copied) if copied == "https://example.com/card"
            )),
            "expected CopyText for carousel card link, got {actions:?}"
        );
        // Settle frame after menu closes.
        run_carousel(Vec::new());

        // Right-click in the bubble's right margin where card 1's link is laid
        // out beyond the horizontal ScrollArea's clip rect.
        let clipped_body = ctx
            .data(|data| {
                data.get_temp::<Rect>(
                    bubble_id("1@s.whatsapp.net", "car-parent-card-1").with("body"),
                )
            })
            .expect("carousel card 1 body rect");
        let clipped_pos = pos2(bubble_rect.right() - 3.0, clipped_body.center().y);
        assert!(
            clipped_body.contains(clipped_pos),
            "expected clipped point {clipped_pos:?} inside card 1 body {clipped_body:?}"
        );
        run_carousel(click_events(clipped_pos, egui::PointerButton::Secondary));
        let (out, _, _) = run_carousel(Vec::new());
        assert!(
            menu_button_rect(&out, "Reply").is_some(),
            "bubble context menu should open when right-clicking the bubble margin"
        );
        assert!(
            menu_button_rect(&out, "Copy link").is_none(),
            "clipped carousel link outside ScrollArea clip_rect must not offer Copy link"
        );
    }

    /// Runs `check` with a still view of one plain chat, as a footer test
    /// needs one to paint into.
    fn with_still_view(check: impl FnOnce(&View<'_>)) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
        let mention_names = |id: &str| app.mention_name(id);
        let avatars = HashMap::new();
        let keyboard_navigation = std::cell::Cell::new(false);
        let view = View {
            menu: MenuView {
                palette: Palette::dark(),
                locale: app.locale,
                chat: &chat,
                connected: false,
                interactive_pending: &app.interactive_sending,
                reaction_emoji: &app.settings.reaction_emoji,
                names_or: &names_or,
                mention_names: &mention_names,
                now: 0,
                player: &app.player,
                voice_speed: app.settings.voice_speed,
                starred: None,
                pins: None,
            },
            loaded: &[],
            me: None,
            auto_download: app.settings.auto_download,
            poll_voting: &app.poll_voting,
            anchor: None,
            open_menu: None,
            reaction: None,
            reaction_menu: false,
            keyboard_navigation: &keyboard_navigation,
            avatars: &avatars,
            contacts: &app.contacts,
            animate: false,
            video: &app.video,
            account_receipts_off: false,
            copy_rows: Some(app.copy_rows.as_ref()),
            download_progress: None,
            selecting: false,
            motion_playing: None,
            pin_notices: &[],
        };
        check(&view);
    }

    #[test]
    fn the_footer_paints_a_star_mark_when_the_message_is_starred() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let shapes = |starred: bool| {
                let message = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, false);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer(ui, view, &message, None, starred, false, &mut Vec::new());
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(shapes(true), shapes(false) + 1, "a star paints one mark");
        });
    }

    #[test]
    fn a_picture_without_a_caption_paints_the_marks_it_carries() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let shapes = |starred: bool, pinned: bool| {
                let message = crate::archive::fixture_message("1@s.whatsapp.net", "m1", 0, false);
                let picture = Rect::from_min_size(egui::Pos2::ZERO, vec2(240.0, 180.0));
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer_over_picture(
                            ui,
                            view,
                            &message,
                            picture,
                            starred,
                            pinned,
                            &mut Vec::new(),
                        );
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(
                shapes(true, false),
                shapes(false, false) + 1,
                "a star on a picture paints one mark"
            );
            assert_eq!(
                shapes(false, true),
                shapes(false, false) + 1,
                "a pin on a picture paints one mark"
            );
            assert_eq!(
                shapes(true, true),
                shapes(false, false) + 2,
                "both marks on a picture paint both"
            );
        });
    }

    #[test]
    fn the_star_mark_tint_is_not_the_secondary() {
        let palette = Palette::dark();
        assert_ne!(FOOTER_STAR, palette.secondary);
    }

    #[test]
    fn a_failed_footer_reserves_room_for_its_label() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut message = Message {
            id: "fixture".into(),
            chat: "1@s.whatsapp.net".into(),
            sender: "me@s.whatsapp.net".into(),
            sender_name: None,
            from_me: true,
            timestamp: 1000,
            content: Content::text("Fixture"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        let mut widths = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            widths.push(footer_width(
                ui,
                crate::i18n::Locale::default(),
                &message,
                false,
                false,
            ));
            message.status = Delivery::Failed;
            widths.push(footer_width(
                ui,
                crate::i18n::Locale::default(),
                &message,
                false,
                false,
            ));
            // Only our own messages can fail to send.
            message.from_me = false;
            widths.push(
                footer_width(ui, crate::i18n::Locale::default(), &message, false, false) + 19.0,
            );
        });
        output.textures_delta.clear();
        assert!(widths[1] > widths[0] + 30.0, "{widths:?}");
        assert_eq!(widths[2], widths[0]);
    }

    #[test]
    fn visible_stickers_download_automatically_with_the_attachment_setting_off() {
        let mut sticker = media(Some(180), Some(180));
        assert!(auto_download_allowed(&sticker, true, false));
        assert!(!auto_download_allowed(&sticker, false, false));
        sticker.size = crate::model::ATTACHMENT_DOWNLOAD_LIMIT + 1;
        assert!(!auto_download_allowed(&sticker, true, false));
    }

    /// The transcript's guess at a document row's height grows by a line
    /// for a name long enough to wrap, and never past the two lines a name
    /// may take; a short name's guess is what it was.
    #[test]
    fn a_long_document_name_is_guessed_one_line_taller_at_most() {
        let document = |name: &str| {
            message(Content::Document {
                media: media(None, None),
                file_name: name.into(),
                caption: None,
                pages: None,
            })
        };
        let height = |name: &str| estimated_height(&document(name), 900.0, false, 0);
        let short = height("Notes.pdf");
        assert_eq!(short, 40.0 + 70.0);
        let start = "Winter 2027 price list, World of Toys ";
        let long = height(&start.repeat(2));
        assert_eq!(long, short + 19.0);
        assert_eq!(height(&start.repeat(20)), long);
    }

    #[test]
    fn documents_without_pages_show_no_page_count() {
        let locale = crate::i18n::Locale::English;
        assert_eq!(page_count(locale, Some(0)), None, "an archive has no pages");
        assert_eq!(page_count(locale, None), None);
        assert_eq!(page_count(locale, Some(1)).as_deref(), Some("1 page"));
        assert_eq!(page_count(locale, Some(12)).as_deref(), Some("12 pages"));
    }

    /// A document reads as not downloaded only when its card will not fetch
    /// it by itself: with auto-download on and within the size limit it will.
    #[test]
    fn a_document_reads_as_not_downloaded_only_when_its_card_waits() {
        let document = |size: u64| Content::Document {
            media: Media {
                mime: "application/pdf".into(),
                size,
                ..media(None, None)
            },
            file_name: "Notes.pdf".into(),
            caption: None,
            pages: None,
        };
        let state = |content: &Content, auto_download: bool| {
            crate::a11y::attachment_state(
                crate::i18n::Locale::English,
                content,
                download_starts_by_itself(content, auto_download),
            )
        };
        let within = document(482_113);
        let over = document(crate::model::ATTACHMENT_DOWNLOAD_LIMIT + 1);
        assert_eq!(state(&within, true), None);
        assert_eq!(state(&within, false).as_deref(), Some("not downloaded"));
        assert_eq!(state(&over, true).as_deref(), Some("not downloaded"));
        assert_eq!(state(&over, false).as_deref(), Some("not downloaded"));
    }

    /// The typing dots step ten times a second, not every frame of a
    /// high-refresh display (#1149): each frame asks for the next tenth of
    /// a second on the clock.
    #[test]
    fn typing_dots_repaint_ten_times_a_second() {
        let palette = crate::theme::Palette::dark();
        for (time, predicted_dt) in [(5.0, 1.0 / 144.0), (5.03, 1.0 / 60.0), (5.07, 1.0 / 144.0)] {
            let ctx = crate::ui::idle_tests::reading(false);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    predicted_dt,
                    ..Default::default()
                },
                |ui| typing_dots(ui, &palette),
            );
            output.textures_delta.clear();
            let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let next_tenth = 5.1 - time;
            assert!(
                (delay.as_secs_f64() - next_tenth).abs() < 0.002,
                "{delay:?} at {time}"
            );
        }
    }

    /// With a screen reader attached the dots keep the same ten steps a
    /// second, and draw the same pose at each, so the wave keeps its speed.
    #[test]
    fn typing_dots_step_with_a_screen_reader_and_keep_their_phase() {
        let palette = crate::theme::Palette::dark();
        let draw = |reader: bool, time: f64| {
            let ctx = crate::ui::idle_tests::reading(reader);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| typing_dots(ui, &palette),
            );
            output.textures_delta.clear();
            let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let dots: Vec<_> = output
                .shapes
                .into_iter()
                .filter_map(|clipped| match clipped.shape {
                    egui::Shape::Circle(circle) => Some((circle.center, circle.fill)),
                    _ => None,
                })
                .collect();
            (delay, dots)
        };
        let mut seen = Vec::new();
        for step in 0..12 {
            let time = 5.0 + f64::from(step) * 0.1;
            let (plain_delay, plain) = draw(false, time);
            let (stepped_delay, stepped) = draw(true, time);
            assert_eq!(plain_delay, stepped_delay, "at {time}");
            assert!(
                stepped_delay > std::time::Duration::from_millis(75)
                    && stepped_delay <= crate::motion::STEP,
                "{stepped_delay:?}"
            );
            assert_eq!(stepped.len(), 3);
            assert_eq!(plain, stepped, "at {time}");
            seen.push(format!("{stepped:?}"));
        }
        // Over one 1.2 s wave the steps show it moving: only while all three
        // dots rest at the bottom do two steps look alike.
        seen.sort();
        seen.dedup();
        assert!(seen.len() >= 9, "{} different steps", seen.len());
    }

    #[test]
    fn composer_stays_translucent_with_or_without_a_glass_header() {
        for palette in [
            crate::theme::Palette::light(),
            crate::theme::Palette::dark(),
            crate::theme::Palette::messages_light(),
            crate::theme::Palette::messages(),
        ] {
            let frame = super::composer_pill(&palette);
            assert!((1..=166).contains(&frame.fill.a()));
            assert_eq!(frame.fill, super::chat_glass_fill(&palette));
            if !palette.dark {
                assert_eq!(frame.fill, egui::Color32::from_white_alpha(166));
            }
            assert_eq!(frame.stroke, egui::Stroke::NONE);
            assert_eq!(frame.shadow, egui::epaint::Shadow::NONE);
        }
    }

    #[test]
    fn composer_triggers_only_start_at_word_boundaries() {
        assert_eq!(standalone_trigger(":", 1, ':'), Some(0));
        assert_eq!(standalone_trigger("hello :", 7, ':'), Some(6));
        assert_eq!(standalone_trigger("hello @", 7, '@'), Some(6));
        assert_eq!(standalone_trigger("19:30", 3, ':'), None);
        assert_eq!(standalone_trigger("mail@example.com", 5, '@'), None);
    }

    #[test]
    fn keys_scroll_the_mention_list_to_the_chosen_member() {
        // Up from the first of eight members wraps to the last, below the
        // five rows in view.
        assert_eq!(reveal_row(7, 5, 38.0, 0.0), 3.0 * 38.0);
        // Down from the last wraps to the first, above them.
        assert_eq!(reveal_row(0, 5, 38.0, 3.0 * 38.0), 0.0);
        // A row already in view leaves the list where it is.
        assert_eq!(reveal_row(4, 5, 38.0, 2.0 * 38.0), 2.0 * 38.0);
        assert_eq!(reveal_row(2, 5, 38.0, 0.0), 0.0);
    }

    #[test]
    fn mention_query_runs_from_the_at_to_the_cursor() {
        assert_eq!(active_mention("hello @mi", Some(6), 9), Some((9, "mi")));
        assert_eq!(active_mention("hello @mi\n", Some(6), 10), None);
        assert_eq!(active_mention("hello @mi", Some(99), 9), None);
    }

    #[test]
    fn emoji_query_ends_at_spaces_and_punctuation() {
        assert_eq!(active_emoji("hello :gri", Some(6), 10), Some((10, "gri")));
        assert_eq!(
            active_emoji("hello :gri_ning", Some(6), 15),
            Some((15, "gri_ning"))
        );
        assert_eq!(active_emoji("hello :gri ", Some(6), 11), None);
        assert_eq!(active_emoji("hello :gri!", Some(6), 11), None);
        assert_eq!(active_emoji("hello gri", Some(6), 9), None);
    }

    /// A group chat with a member, for the triggers that need one.
    fn group_with_a_member() -> Chat {
        let mut chat = Chat::new("1234@g.us".into(), "Team".into());
        chat.kind = crate::model::ChatKind::Group;
        chat.participants = vec!["2@s.whatsapp.net".into()];
        chat
    }

    /// Runs what the composer does with an edit AppKit reported: the draft,
    /// the caret in egui's state, and the suggestion triggers.
    fn native_typing(
        app: &mut App,
        chat: &Chat,
        text: &str,
        caret: usize,
    ) -> (egui::Context, Option<(bool, EditKeys, usize)>) {
        let ctx = egui::Context::default();
        crate::macos::composer::fixture::typed(text, caret);
        let edit = native_edit(app, &ctx, composer_id());
        if let Some((changed, keys, cursor)) = edit {
            after_edit(app, chat, changed, cursor, keys);
        }
        (ctx, edit)
    }

    fn headless() -> (tempfile::TempDir, App) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        (directory, app)
    }

    #[test]
    fn list_typing_only_reaches_the_focused_native_composer() {
        use crate::macos::composer::{self, fixture};
        fixture::live("");
        let ctx = egui::Context::default();
        let letter = || egui::RawInput {
            events: vec![egui::Event::Text("é".into())],
            ..Default::default()
        };
        let mut raw = letter();
        composer_input(&ctx, &mut raw);
        assert_eq!(raw.events.len(), 1);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.memory_mut(|memory| memory.request_focus(composer_id()));
        });
        output.textures_delta.clear();
        let mut raw = letter();
        composer_input(&ctx, &mut raw);
        assert!(raw.events.is_empty());
        assert_eq!(fixture::inserted_text(), "é");
        composer::close();
    }

    #[test]
    fn native_typing_reaches_the_draft_the_caret_and_the_presence() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("");
        let (ctx, edit) = native_typing(&mut app, &chat, "hola 😀 ñ", 8);
        assert_eq!(app.composer, "hola 😀 ñ");
        assert_eq!(
            edit.map(|(changed, _, caret)| (changed, caret)),
            Some((true, 8))
        );
        // The caret every action reads is egui's state for the field.
        let state = egui::TextEdit::load_state(&ctx, composer_id()).unwrap();
        assert_eq!(state.cursor.char_range().unwrap().primary.index.0, 8);
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::Composing {
                composing: true,
                ..
            }
        )));
        crate::macos::composer::close();
    }

    #[test]
    fn native_typing_opens_the_emoji_list_closes_shortcodes_and_turns_faces() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        native_typing(&mut app, &chat, "hola :", 6);
        assert_eq!(app.emoji_start, Some(5));
        // A colon closing a real shortcode becomes the emoji at once.
        crate::macos::composer::fixture::live("hola :joy");
        app.composer = "hola :joy".into();
        app.actions.clear();
        native_typing(&mut app, &chat, "hola :joy:", 10);
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::InsertEmojiCompletion { emoji, .. } if emoji == "😂"
        )));
        // A typed face too.
        crate::macos::composer::fixture::live("hola :");
        app.composer = "hola :".into();
        app.actions.clear();
        native_typing(&mut app, &chat, "hola :D", 7);
        assert!(app.actions.iter().any(|action| matches!(
            action,
            Action::InsertEmojiCompletion { emoji, .. } if emoji == "😀"
        )));
        crate::macos::composer::close();
    }

    #[test]
    fn native_typing_opens_the_mention_list_in_a_group_only() {
        let (_dir, mut app) = headless();
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        native_typing(&mut app, &group_with_a_member(), "hola @", 6);
        assert_eq!(app.mention_start, Some(5));
        app.mention_start = None;
        crate::macos::composer::fixture::live("hola ");
        app.composer = "hola ".into();
        let plain = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        native_typing(&mut app, &plain, "hola @", 6);
        assert_eq!(app.mention_start, None);
        crate::macos::composer::close();
    }

    #[test]
    fn a_caret_move_is_not_an_edit_and_a_send_in_between_wins_over_a_late_edit() {
        let (_dir, mut app) = headless();
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        crate::macos::composer::fixture::live("abc");
        app.composer = "abc".into();
        let ctx = egui::Context::default();
        crate::macos::composer::fixture::moved("abc", 1);
        let (changed, _, caret) = native_edit(&mut app, &ctx, composer_id()).unwrap();
        assert!(!changed);
        assert_eq!(caret, 1);
        after_edit(&mut app, &chat, changed, caret, EditKeys::default());
        assert!(app.actions.is_empty(), "no presence for a caret move");
        // The draft was sent (cleared) before the late keystroke arrived.
        app.composer.clear();
        crate::macos::composer::fixture::typed("abcd", 4);
        assert!(native_edit(&mut app, &ctx, composer_id()).is_none());
        assert_eq!(app.composer, "");
        crate::macos::composer::close();
    }

    #[test]
    fn a_click_into_the_native_text_takes_egui_focus() {
        let (_dir, mut app) = headless();
        crate::macos::composer::fixture::live("");
        crate::macos::composer::fixture::focus_gained();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            native_edit(&mut app, ui.ctx(), composer_id());
            assert!(ui.memory(|memory| memory.has_focus(composer_id())));
        });
        output.textures_delta.clear();
        crate::macos::composer::close();
    }

    #[test]
    fn each_draft_has_its_own_owner_key_for_the_native_undo() {
        let (_dir, mut app) = headless();
        let first = app.composer_owner_key();
        assert_eq!(first, app.composer_owner_key());
        app.open_chat = Some("2@s.whatsapp.net".into());
        let second = app.composer_owner_key();
        assert_ne!(first, second);
        app.editing = Some("message".into());
        assert_ne!(second, app.composer_owner_key());
    }

    #[test]
    fn a_shortcode_closed_by_its_colon_becomes_its_emoji() {
        let joy = closed_shortcode("hola :joy:", 10).expect("a real shortcode");
        match joy {
            Action::InsertEmojiCompletion { emoji, start, end } => {
                assert_eq!(emoji, "😂");
                assert_eq!((start, end), (5, 10));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(closed_shortcode(":notarealemojiname:", 19).is_none());
        assert!(closed_shortcode("la hora es 12:30:", 17).is_none());
        assert!(closed_shortcode("http://a:joy:", 13).is_none());
        assert!(closed_shortcode("::", 2).is_none());
    }

    #[test]
    fn emoji_shortcodes_rank_ahead_of_name_matches() {
        let grinning = emojis::get("😀").expect("known emoji");
        assert_eq!(emoji_match_score(grinning, "grinning"), Some(0));
        assert_eq!(emoji_match_score(grinning, "grin"), Some(1));
        assert_eq!(emoji_match_score(grinning, "face"), Some(3));
        assert_eq!(emoji_match_score(grinning, "rocket"), None);
    }

    #[test]
    fn completion_offers_skin_tone_capable_emoji() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let offers = |query: &str, emoji: &str| {
            emoji_candidates(&app, query)
                .iter()
                .any(|suggestion| suggestion.emoji == emoji)
        };
        assert!(offers("pregnant", "🤰"));
        assert!(offers("thumbsup", "👍"));
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;
    use crate::model::{Delivery, Reaction};

    fn with_reactions(reactions: Vec<Reaction>) -> Message {
        Message {
            id: "m1".into(),
            chat: "a@s.whatsapp.net".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp: 0,
            content: Content::text("hi"),
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions,
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn reaction_groups_keep_every_person_and_rank_counts_with_stable_ties() {
        let message = with_reactions(vec![
            reaction(false, "❤️"),
            reaction(true, "👍"),
            reaction(false, "😂"),
            reaction(false, "👍"),
            reaction(false, "🙏"),
        ]);
        let groups = reaction_groups(&message);
        assert_eq!(
            groups
                .iter()
                .map(|(emoji, people)| (*emoji, people.len()))
                .collect::<Vec<_>>(),
            [("👍", 2), ("❤️", 1), ("😂", 1), ("🙏", 1)]
        );
        assert!(groups[0].1.iter().any(|reaction| reaction.from_me));
        assert_eq!(
            groups.iter().map(|(_, people)| people.len()).sum::<usize>(),
            5
        );
    }

    fn reaction(from_me: bool, emoji: &str) -> Reaction {
        Reaction {
            sender: if from_me { "me" } else { "them" }.into(),
            from_me,
            emoji: emoji.into(),
        }
    }

    /// The tail goes to a run's last bubble, past the messages drawn without
    /// one after it, and only to one in the same run.
    #[test]
    fn the_tail_goes_to_the_last_bubble_of_a_run() {
        let photo = Message {
            id: "photo".into(),
            content: Content::Image {
                caption: None,
                media: crate::model::Media {
                    album: None,
                    mime: "image/jpeg".into(),
                    size: 1,
                    width: None,
                    height: None,
                    path: None,
                    state: crate::model::MediaState::Idle,
                },
                motion: None,
            },
            ..with_reactions(Vec::new())
        };
        let text = with_reactions(Vec::new());
        let mine = Message {
            from_me: true,
            ..with_reactions(Vec::new())
        };
        let messages = Palette::messages();
        // Text, then a lone photo in the same run: the text keeps the tail.
        let run = [text.clone(), photo.clone()];
        assert!(last_bubble_of_run(&messages, &run, 0));
        // Text, text: only the second.
        let run = [text.clone(), text.clone()];
        assert!(!last_bubble_of_run(&messages, &run, 0));
        assert!(last_bubble_of_run(&messages, &run, 1));
        // A photo, then text of the other side: the run ends, the text tails.
        let run = [text.clone(), photo.clone(), mine, text.clone()];
        assert!(last_bubble_of_run(&messages, &run, 0));
        // WhatsApp frames the photo, so there it is the last bubble.
        assert!(!last_bubble_of_run(
            &Palette::dark(),
            &[text.clone(), photo.clone()],
            0
        ));
    }

    /// The avatar Messages puts beside a run goes to its last message,
    /// bubble or not, and a run ends with another sender or another day.
    #[test]
    fn a_run_ends_with_its_last_message() {
        let from = |sender: &str, timestamp: i64| Message {
            sender: sender.into(),
            timestamp,
            ..with_reactions(Vec::new())
        };
        let run = [
            from("a", 0),
            from("a", 60),
            from("b", 120),
            from("b", 2 * 86_400),
        ];
        assert!(!last_of_run(&run, 0));
        assert!(last_of_run(&run, 1));
        // Another day starts another run, from the same sender too.
        assert!(last_of_run(&run, 2));
        assert!(last_of_run(&run, 3));
    }

    #[test]
    fn quotes_keep_sender_colours_on_green_and_neutral_balloons() {
        let tint = Color32::from_rgb(0x80, 0x40, 0xc0);
        for palette in [
            Palette::messages(),
            Palette::messages_light(),
            Palette::dark(),
            Palette::light(),
        ] {
            for own in [true, false] {
                let bubble = palette.on_bubble(own);
                let quote = quote_colours(&bubble, || tint);
                assert_eq!((quote.name, quote.bar), (tint, tint));
                assert_eq!(quote.fill, bubble.tint(0.045));
                assert_eq!(quote.text, bubble.text.gamma_multiply(0.85));
            }
        }
    }

    #[test]
    fn only_lone_pictures_stand_without_a_bubble_in_messages() {
        let photo = |caption: Option<&str>| Message {
            content: Content::Image {
                caption: caption.map(Into::into),
                media: crate::model::Media {
                    album: None,
                    mime: "image/jpeg".into(),
                    size: 1,
                    width: None,
                    height: None,
                    path: None,
                    state: crate::model::MediaState::Idle,
                },
                motion: None,
            },
            ..with_reactions(Vec::new())
        };
        let messages = Palette::messages();
        assert!(bare_picture(&messages, &photo(None)));
        assert_eq!(
            picture_radius(&messages, &photo(None)),
            f32::from(widgets::MESSAGES_BUBBLE_RADIUS)
        );
        assert!(bare_picture(&Palette::messages_light(), &photo(None)));
        // WhatsApp's bubbles keep their frame around every picture.
        assert!(!bare_picture(&Palette::dark(), &photo(None)));
        assert_eq!(picture_radius(&Palette::dark(), &photo(None)), 6.0);
        // A caption, a quote or the forwarded label keep the bubble.
        assert!(!bare_picture(&messages, &photo(Some("Look"))));
        let mut forwarded = photo(None);
        forwarded.forwarded = true;
        assert!(!bare_picture(&messages, &forwarded));
        let mut quoting = photo(None);
        quoting.quoted = Some(crate::model::Quoted {
            labelled: None,
            chat: None,
            id: "q".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            summary: "hi".into(),
            mentions: Vec::new(),
        });
        assert!(!bare_picture(&messages, &quoting));
        assert!(!bare_picture(&messages, &with_reactions(Vec::new())));
    }

    #[test]
    fn only_our_own_reaction_counts_as_chosen() {
        let message = with_reactions(vec![reaction(false, "😂"), reaction(true, "❤️")]);
        assert_eq!(own_reaction(&message), Some("❤️"));
        assert_eq!(quick_reactions(&message, &[]), QUICK_REACTIONS.to_vec());
        assert_eq!(
            own_reaction(&with_reactions(vec![reaction(false, "😂")])),
            None
        );
    }

    #[test]
    fn quick_reactions_start_with_preferences_and_fill_with_unique_defaults() {
        let message = with_reactions(Vec::new());
        let preferred = vec![("🦀".into(), 5), ("👍".into(), 2), ("invalid".into(), 1)];
        let quick = quick_reactions(&message, &preferred);
        assert_eq!(&quick[..2], &["🦀", "👍"]);
        assert_eq!(quick.len(), 6);
        assert_eq!(quick.iter().filter(|&&emoji| emoji == "👍").count(), 1);
    }

    #[test]
    fn an_unusual_reaction_of_ours_joins_the_quick_row() {
        let message = with_reactions(vec![reaction(true, "🦀")]);
        let quick = quick_reactions(&message, &[]);
        assert_eq!(quick.len(), QUICK_REACTIONS.len() + 1);
        assert_eq!(quick.last(), Some(&"🦀"));
    }

    #[test]
    fn reaction_choice_toggles_or_replaces_our_emoji() {
        assert_eq!(reaction_choice(None, "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("🦀"), "🦀"), "");
        assert_eq!(reaction_choice(Some("👍"), "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("❤️"), "❤️"), "");
    }

    #[test]
    fn another_senders_custom_reaction_is_kept_on_the_message() {
        let message = with_reactions(vec![reaction(false, "🏆")]);
        assert_eq!(own_reaction(&message), None);
        assert_eq!(message.reactions[0].emoji, "🏆");
        assert!(!message.reactions[0].from_me);
        assert_eq!(quick_reactions(&message, &[]), QUICK_REACTIONS.to_vec());
    }

    /// A message as a list row draws its menu: starred or not, pinned or not.
    struct MenuRow {
        message: Message,
        marks: Marks,
        pinned: bool,
    }

    /// The accessible labels of the message menu for `row`, drawn in
    /// `locale` the way a right-click draws it.
    fn drawn_menu_labels(locale: crate::i18n::Locale, row: &MenuRow) -> Vec<String> {
        let message = &row.message;
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.locale = locale;
        if row.pinned {
            app.pins
                .insert(message.chat.clone(), HashSet::from([message.id.clone()]));
        }
        let chat = Chat::new(message.chat.clone(), "Ada".into());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            list_menu(&app, ui, &chat, message, row.marks, &mut actions);
        });
        output.textures_delta.clear();
        let tree = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        tree.nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect()
    }

    /// The labels of the message menu made of words: quick reactions are emoji.
    fn drawn_menu_words(locale: crate::i18n::Locale, row: &MenuRow) -> Vec<String> {
        drawn_menu_labels(locale, row)
            .into_iter()
            .filter(|label| label.chars().any(|c| c.is_alphabetic()))
            .collect()
    }

    /// Rows whose menus between them show every entry a list row can: our
    /// own fresh delivered text, starred and pinned, photos with and without
    /// their file and one downloading, a video and a sticker.
    fn menu_fixtures(file: &Path) -> Vec<MenuRow> {
        use MediaState::{Downloading, Idle};
        let mut own = with_reactions(Vec::new());
        own.from_me = true;
        own.timestamp = crate::util::now();
        own.status = Delivery::Delivered;
        let path = Some(file.to_path_buf());
        let media = |mime: &str, path: Option<PathBuf>, state| Media {
            mime: mime.into(),
            size: 1,
            width: None,
            height: None,
            album: None,
            path,
            state,
        };
        let row = |content: Content| {
            let mut message = with_reactions(Vec::new());
            message.content = content;
            MenuRow {
                message,
                marks: Marks { starred: false },
                pinned: false,
            }
        };
        let photo = |path: Option<PathBuf>, state| {
            row(Content::Image {
                caption: None,
                media: media("image/jpeg", path, state),
                motion: None,
            })
        };
        vec![
            MenuRow {
                message: own,
                marks: Marks { starred: true },
                pinned: true,
            },
            photo(path.clone(), Idle),
            photo(None, Idle),
            photo(None, Downloading),
            row(Content::Video {
                caption: None,
                media: media("video/mp4", path.clone(), Idle),
                seconds: None,
                gif: false,
                note: false,
            }),
            row(Content::Sticker {
                media: media("image/webp", path, Idle),
                animated: false,
                audio: None,
            }),
        ]
    }

    #[test]
    fn the_message_menu_speaks_the_interface_language() {
        // #552: the menu came out in English whatever the language.
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("photo.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        let mut labels = Vec::new();
        for row in menu_fixtures(&file) {
            let spanish = drawn_menu_words(crate::i18n::Locale::Spanish, &row);
            for english in drawn_menu_words(crate::i18n::Locale::English, &row) {
                assert!(!spanish.contains(&english), "{english} in {spanish:?}");
            }
            labels.extend(spanish);
        }
        for spanish in [
            "Responder",
            "Copiar texto",
            "Eliminar para mí",
            "Abrir archivo",
            "Mostrar en la carpeta",
            "Descargar",
        ] {
            assert!(
                labels.iter().any(|label| label == spanish),
                "{spanish} in {labels:?}"
            );
        }
    }

    #[test]
    fn every_message_menu_label_can_be_translated() {
        const TEMPLATE: &str = include_str!("../../assets/i18n/fs-whats.pot");
        // Line by line: a Windows checkout may end the template's lines in CRLF.
        let translatable = |text: &str| {
            let msgid = format!("msgid \"{text}\"");
            TEMPLATE.lines().any(|line| line == msgid)
        };
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("photo.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        let mut labels: Vec<String> = menu_fixtures(&file)
            .iter()
            .flat_map(|row| drawn_menu_words(crate::i18n::Locale::English, row))
            .collect();
        // The menu is as wide as the longest label it measures. The
        // reactions row above its items is named for screen readers, but
        // it is no item the width measures.
        let reactions_row = ["React with any emoji"];
        let measured = message_menu_labels(crate::i18n::Locale::English);
        for label in labels
            .iter()
            .filter(|label| !reactions_row.contains(&label.as_str()))
        {
            assert!(measured.contains(label), "menu width leaves out {label}");
        }
        // The fixtures reach every entry a list row's menu can show. A private
        // reply starts from the group on screen, and Copy link only appears
        // when right-clicking a link inside a chat bubble.
        let undrawn: Vec<&str> = measured
            .iter()
            .map(String::as_str)
            .filter(|label| !labels.iter().any(|drawn| drawn == label))
            .collect();
        assert_eq!(undrawn, ["Reply privately", "Copy link"]);
        // Hover texts are not in the accessibility tree (React with any
        // emoji is, as its button's name).
        labels.extend(["React with any emoji".into(), "Remove your reaction".into()]);
        labels.sort();
        labels.dedup();
        let untranslatable: Vec<_> = labels.iter().filter(|label| !translatable(label)).collect();
        assert!(
            untranslatable.is_empty(),
            "not translatable: {untranslatable:?}"
        );
        for label in message_menu_labels(crate::i18n::Locale::English) {
            assert!(
                translatable(&label),
                "menu width uses untranslatable {label}"
            );
        }
    }

    #[test]
    fn the_selection_delete_menu_speaks_the_interface_language() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            selection_delete_items(
                ui,
                &crate::theme::Palette::dark(),
                crate::i18n::Locale::Spanish,
                "chat",
                true,
                &["message".to_owned()],
                &mut actions,
            );
        });
        output.textures_delta.clear();
        let tree = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        let labels: Vec<_> = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label())
            .collect();
        assert!(labels.contains(&"Eliminar para todos"), "{labels:?}");
        assert!(labels.contains(&"Eliminar para mí"), "{labels:?}");
    }

    #[test]
    fn the_message_menu_measures_star_and_unstar() {
        let labels = message_menu_labels(crate::i18n::Locale::German);
        assert!(labels.iter().any(|label| label == "Markierung entfernen"));
        assert!(labels.iter().any(|label| label == "Markieren"));
    }
}

/// A photo's view-once choice stays beside its caption and Send, with the
/// same dashed-circle mark as on the phone. Its state is exposed to readers
/// and keyboard users as a checkbox, even though it is drawn as an icon.
fn view_once_button(app: &App, ui: &mut egui::Ui, native: bool) -> egui::Response {
    let palette = app.palette;
    let selected = app.pending_view_once;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(COMPOSER_CONTROL), Sense::click());
    theme::reveal_focus(&response);
    // In AppKit's capsule the ring is the capsule's, not egui's.
    theme::focus_outline(
        ui,
        response.id,
        if native { Rect::NOTHING } else { rect },
        COMPOSER_CONTROL / 2.0,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            ui.is_enabled(),
            selected,
            crate::i18n::gettext(app.locale, "View once"),
        )
    });
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || response.has_focus();
        let fill = if selected {
            if hovered {
                palette.accent_hover
            } else {
                palette.accent
            }
        } else if hovered {
            palette.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        let color = if selected {
            palette.on_accent
        } else {
            palette.secondary
        };
        let tip = crate::i18n::gettext(
            app.locale,
            "The recipient can open this photo only once, on their phone.",
        );
        if native {
            crate::macos::composer::describe_button(crate::macos::composer::ButtonSpec {
                rect: super::bounds(rect),
                ink: color.to_srgba_unmultiplied(),
                fill: fill.to_srgba_unmultiplied(),
                circle: true,
                ring: composer_ring(ui.ctx(), &response),
                size: 24.0,
                tooltip: tip.into_owned(),
                icon: Icon::ViewOnce.bytes(),
            });
            return response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        ui.painter()
            .circle_filled(rect.center(), COMPOSER_CONTROL / 2.0, fill);
        theme::paint_icon(ui, Icon::ViewOnce, rect, 24.0, color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::gettext(
            app.locale,
            "The recipient can open this photo only once, on their phone.",
        ))
}
