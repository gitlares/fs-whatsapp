//! Native palette and vector assets shared by the AppKit views.

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::mpsc,
};

/// Premultiplied sRGB bytes. The on-disk representation stays `[r, g, b, a]`
/// so an existing account can still use its cached theme offline.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Color32([u8; 4]);

impl Color32 {
    pub const WHITE: Self = Self::from_gray(255);
    pub const BLACK: Self = Self::from_gray(0);
    pub const RED: Self = Self::from_rgb(255, 0, 0);
    pub const TRANSPARENT: Self = Self([0; 4]);

    pub const fn from_gray(v: u8) -> Self {
        Self::from_rgb(v, v, v)
    }
    pub const fn from_black_alpha(a: u8) -> Self {
        Self([0, 0, 0, a])
    }
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }
    pub fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        let premul = |v| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
        Self([premul(r), premul(g), premul(b), a])
    }
    pub const fn r(self) -> u8 {
        self.0[0]
    }
    pub const fn g(self) -> u8 {
        self.0[1]
    }
    pub const fn b(self) -> u8 {
        self.0[2]
    }
    pub const fn a(self) -> u8 {
        self.0[3]
    }
    pub const fn to_array(self) -> [u8; 4] {
        self.0
    }
    pub fn to_normalized_gamma_f32(self) -> [f32; 4] {
        self.0.map(|v| f32::from(v) / 255.0)
    }
    pub fn to_srgba_unmultiplied(self) -> [u8; 4] {
        let [r, g, b, a] = self.0;
        if a == 255 || a == 0 {
            return self.0;
        }
        let channel = |v| (f32::from(v) * 255.0 / f32::from(a)).round() as u8;
        [channel(r), channel(g), channel(b), a]
    }
    pub fn gamma_multiply(self, factor: f32) -> Self {
        Self(self.0.map(|v| (f32::from(v) * factor).round() as u8))
    }
    pub fn lerp_to_gamma(self, other: Self, t: f32) -> Self {
        Self(std::array::from_fn(|i| {
            let start = f32::from(self.0[i]);
            (start + (f32::from(other.0[i]) - start) * t).round() as u8
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset: [i8; 2],
    pub blur: u8,
    pub color: Color32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub filename: String,
    pub palette: Palette,
}

pub fn display_name(name: &str) -> &str {
    name.strip_suffix(".json").unwrap_or(name)
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub overlay: Color32,
    pub shadow: Color32,
    /// Conversation background behind message bubbles.
    pub chat: Color32,
    /// Incoming message bubble.
    pub bubble_in: Color32,
    /// Outgoing message bubble.
    pub bubble_out: Color32,
    pub link: Color32,
    /// Read-receipt blue.
    pub read: Color32,
    /// How message bubbles are shaped. Neither palette files nor the copy
    /// of a palette cached in settings can set it, so custom themes keep
    /// WhatsApp's: only the built-in Messages palettes choose another.
    #[serde(skip)]
    pub bubbles: BubbleStyle,
}

/// The shape of message bubbles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BubbleStyle {
    /// Softly rounded, lifted by a shadow, with a tail at the top of a run.
    #[default]
    WhatsApp,
    /// As macOS Messages draws them: rounder, flat, with a curled tail under
    /// the last message of a run.
    Messages,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            window: Color32::from_rgb(0x0b, 0x14, 0x1a),
            panel: Color32::from_rgb(0x11, 0x1b, 0x21),
            surface: Color32::from_rgb(0x20, 0x2c, 0x33),
            surface_hover: Color32::from_rgb(0x2a, 0x39, 0x42),
            surface_active: Color32::from_rgb(0x35, 0x44, 0x4d),
            outline: Color32::from_rgb(0x22, 0x2d, 0x34),
            text: Color32::from_rgb(0xe9, 0xed, 0xef),
            // Secondary and dim text reach WCAG AA (4.5:1) on the window,
            // panel, surface, and menu colours.
            secondary: Color32::from_rgb(0x97, 0xa5, 0xae),
            dim: Color32::from_rgb(0x8a, 0x98, 0x9f),
            accent: Color32::from_rgb(0x00, 0xa8, 0x84),
            accent_hover: Color32::from_rgb(0x06, 0xcf, 0x9c),
            on_accent: Color32::from_rgb(0x0b, 0x14, 0x1a),
            danger: Color32::from_rgb(0xf1, 0x5c, 0x6d),
            warning: Color32::from_rgb(0xff, 0xd2, 0x79),
            overlay: Color32::from_rgb(0x23, 0x31, 0x38),
            shadow: Color32::from_black_alpha(140),
            chat: Color32::from_rgb(0x0b, 0x14, 0x1a),
            bubble_in: Color32::from_rgb(0x20, 0x2c, 0x33),
            bubble_out: Color32::from_rgb(0x00, 0x5c, 0x4b),
            link: Color32::from_rgb(0x53, 0xbd, 0xeb),
            read: Color32::from_rgb(0x53, 0xbd, 0xeb),
            bubbles: BubbleStyle::WhatsApp,
        }
    }

    /// Native glass and rounded balloons with WhatsApp's dark palette.
    pub fn messages() -> Self {
        Self {
            bubbles: BubbleStyle::Messages,
            ..Self::dark()
        }
    }

    /// Keep the same chat colours whether the sidebar is glass or solid.
    pub fn messages_light() -> Self {
        Self {
            bubbles: BubbleStyle::Messages,
            ..Self::light()
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            window: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            panel: Color32::from_rgb(0xff, 0xff, 0xff),
            surface: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            surface_hover: Color32::from_rgb(0xe6, 0xe9, 0xec),
            surface_active: Color32::from_rgb(0xd9, 0xdd, 0xe1),
            outline: Color32::from_rgb(0xe9, 0xed, 0xef),
            text: Color32::from_rgb(0x11, 0x1b, 0x21),
            // Secondary and dim text reach WCAG AA (4.5:1) on the window,
            // panel, surface, chat, and menu colours. The accent is the green
            // WhatsApp uses in its light theme, readable as text on white and
            // under white button labels.
            secondary: Color32::from_rgb(0x51, 0x5f, 0x67),
            dim: Color32::from_rgb(0x63, 0x6b, 0x72),
            accent: Color32::from_rgb(0x00, 0x80, 0x69),
            accent_hover: Color32::from_rgb(0x00, 0x6e, 0x5a),
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xea, 0x00, 0x38),
            warning: Color32::from_rgb(0xa0, 0x6b, 0x00),
            overlay: Color32::from_rgb(0xff, 0xff, 0xff),
            shadow: Color32::from_black_alpha(LIGHT_SHADOW_ALPHA),
            chat: Color32::from_rgb(0xf5, 0xf2, 0xec),
            bubble_in: Color32::from_rgb(0xff, 0xff, 0xff),
            bubble_out: Color32::from_rgb(0xd9, 0xfd, 0xd3),
            link: Color32::from_rgb(0x02, 0x7e, 0xb5),
            // The lighter blue vanished on the green outgoing bubble.
            read: Color32::from_rgb(0x02, 0x7e, 0xb5),
            bubbles: BubbleStyle::WhatsApp,
        }
    }

    /// Whether this is the Messages theme's glass: a frosted header, glass
    /// pills and tints, in an AppKit window. Whether the desktop also shows
    /// through the window is [`crate::backdrop::active`].
    pub fn vibrant(&self) -> bool {
        self.bubbles == BubbleStyle::Messages
    }

    /// The chat list's background. Over a window's material it only darkens
    /// it a little; without one, it is the panel's own colour.
    pub fn sidebar(&self) -> Color32 {
        if self.vibrant() && crate::backdrop::active() {
            self.panel.gamma_multiply(SIDEBAR_TINT)
        } else {
            self.panel
        }
    }

    /// The navigation rail's background: the chat list's, one shade darker,
    /// so the two read as separate columns without a line between them. A
    /// translucent sidebar darkens the same way, with a little more of it
    /// opaque.
    pub fn rail(&self) -> Color32 {
        let sidebar = self.sidebar();
        let shade = if self.dark {
            DARK_RAIL_SHADE
        } else {
            RAIL_SHADE
        };
        let keep = 1.0 - shade;
        let channel = |value: u8| (f32::from(value) * keep).round() as u8;
        Color32::from_rgba_premultiplied(
            channel(sidebar.r()),
            channel(sidebar.g()),
            channel(sidebar.b()),
            (f32::from(sidebar.a()) + (255.0 - f32::from(sidebar.a())) * shade).round() as u8,
        )
    }

    /// The veil of a vibrant header over the frosted messages under it, a
    /// light one: its name and buttons sit on pills of their own.
    pub fn vibrant_header(&self, color: Color32) -> Color32 {
        // A light veil over dark content reads as fog where a dark one
        // reads as shade, so the light palette's is thinner.
        color.gamma_multiply(if self.dark {
            HEADER_TINT
        } else {
            LIGHT_HEADER_TINT
        })
    }

    /// A glass pill under a vibrant header's name or buttons: much more of
    /// `color` than the veil, so text on it reads over any picture.
    pub fn vibrant_pill(&self, color: Color32) -> Color32 {
        // White glass reads as an opaque box well before dark glass does.
        color.gamma_multiply(if self.dark {
            PILL_TINT
        } else {
            LIGHT_PILL_TINT
        })
    }

    /// A see-through tint of the text colour, for surfaces over a vibrant
    /// window's material: white in a dark palette and black in a light one,
    /// `strength` of the way to opaque, so the blur shows through.
    pub fn tint(&self, strength: f32) -> Color32 {
        let [r, g, b, _] = self.text.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, (strength * 255.0).round() as u8)
    }

    /// Glass: what floats over a vibrant conversation, such as the header's
    /// pills, the composer and the day chips.
    pub fn glass(&self) -> Color32 {
        self.vibrant_pill(self.chat)
    }

    /// The palette for a message bubble's contents. Secondary and dim text,
    /// and the read ticks, move toward the text colour just far enough to
    /// stay readable on the bubble: a grey that reads on the panel can vanish
    /// on the outgoing bubble. Works for custom themes as well.
    pub fn on_bubble(&self, own: bool) -> Self {
        let fill = if own { self.bubble_out } else { self.bubble_in };
        Self {
            secondary: readable_on(fill, self.secondary, self.text, 4.5),
            dim: readable_on(fill, self.dim, self.text, 4.5),
            read: readable_on(fill, self.read, self.text, 3.0),
            link: if self.vibrant() {
                readable_on(fill, self.link, self.text, 4.5)
            } else {
                self.link
            },
            ..*self
        }
    }

    /// The soft shadow that lifts message bubbles and date chips off the
    /// wallpaper: two points down with a short blur, a little denser than
    /// the palette's own shadow colour, so custom themes steer it. A shadow
    /// alone barely darkens a dark chat; [`Palette::raised_edge`] lights
    /// the top as well.
    pub fn bubble_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 2],
            blur: 6,
            color: denser(self.lift_shadow(), SHADOW_DENSITY),
        }
    }

    /// The palette's shadow colour, no heavier than the light theme's: a
    /// dark palette's own shadow is meant for popups and menus, and under
    /// every bubble it weighed on an otherwise flat theme.
    pub fn lift_shadow(&self) -> Color32 {
        let [r, g, b, a] = self.shadow.to_srgba_unmultiplied();
        Color32::from_rgba_unmultiplied(r, g, b, a.min(LIGHT_SHADOW_ALPHA))
    }

    /// The faint light along the top edge of a raised surface of colour
    /// `fill`. In a dark theme the fill moves a little toward the text
    /// colour, so it follows every dark palette, mid-dark ones included; in
    /// a light one, where the text is dark, it moves toward white instead,
    /// which shows on tinted surfaces and vanishes on white ones.
    pub fn raised_edge(&self, fill: Color32) -> Color32 {
        if self.dark {
            fill.lerp_to_gamma(self.text, DARK_EDGE_TINT)
        } else {
            fill.lerp_to_gamma(Color32::WHITE, LIGHT_EDGE_TINT)
        }
    }

    /// Group-sender color derived from the avatar hue.
    pub fn sender(&self, hue: f32) -> Color32 {
        if self.dark {
            hsl(hue, 0.6, 0.68)
        } else {
            hsl(hue, 0.65, 0.38)
        }
    }

    /// Avatar background derived from the chat hue.
    pub fn avatar(&self, hue: f32) -> Color32 {
        let (saturation, lightness) = if self.dark {
            (0.38, 0.42)
        } else {
            (0.45, 0.62)
        };
        hsl(hue, saturation, lightness)
    }
}

impl Palette {
    fn set(&mut self, name: &str, color: Color32) -> bool {
        match name {
            "window" => self.window = color,
            "panel" => self.panel = color,
            "surface" => self.surface = color,
            "surface_hover" => self.surface_hover = color,
            "surface_active" => self.surface_active = color,
            "outline" => self.outline = color,
            "text" => self.text = color,
            "secondary" => self.secondary = color,
            "dim" => self.dim = color,
            "accent" => self.accent = color,
            "accent_hover" => self.accent_hover = color,
            "on_accent" => self.on_accent = color,
            "danger" => self.danger = color,
            "warning" => self.warning = color,
            "overlay" => self.overlay = color,
            "shadow" => self.shadow = color,
            "chat" => self.chat = color,
            "bubble_in" => self.bubble_in = color,
            "bubble_out" => self.bubble_out = color,
            "link" => self.link = color,
            "read" => self.read = color,
            _ => return false,
        }
        true
    }

    /// Spotifast palettes share the sixteen interface colours. Derive the
    /// chat-only colours when importing one, while keeping explicit FS Whats
    /// overrides.
    fn derive(&mut self, given: &std::collections::BTreeSet<&str>) {
        if given.contains("window") && !given.contains("chat") {
            self.chat = self.window;
        }
        // Bubbles stand a little further from the chat than the interface's
        // surfaces do, keeping text on them at 4.5:1 in every shared palette.
        if given.contains("surface") && !given.contains("bubble_in") {
            self.bubble_in = self.surface.lerp_to_gamma(self.text, 0.05);
        }
        if given.contains("accent") {
            if !given.contains("bubble_out") {
                // Less of the accent where that much would leave the text
                // under 4.5:1 (Catppuccin Frappe's mauve).
                let mut tint = 0.24;
                self.bubble_out = self.surface.lerp_to_gamma(self.accent, tint);
                while tint > 0.1 && contrast(self.text, self.bubble_out) < 4.5 {
                    tint -= 0.02;
                    self.bubble_out = self.surface.lerp_to_gamma(self.accent, tint);
                }
            }
            if !given.contains("link") {
                self.link = self.accent;
            }
            if !given.contains("read") {
                self.read = self.accent;
            }
        }
        if given.contains("panel") && !given.contains("overlay") {
            self.overlay = self.panel;
        }
    }
}

/// How strong the tint of a field over a vibrant window is, and of a row
/// under the pointer and a selected one.
pub const TINT_FIELD: f32 = 0.08;
pub const TINT_HOVER: f32 = 0.06;
pub const TINT_SELECTED: f32 = 0.12;
/// How opaque a vibrant theme's header is over the messages under it.
const HEADER_TINT: f32 = 0.3;
/// The same in a light palette, where a veil over dark content reads as fog.
const LIGHT_HEADER_TINT: f32 = 0.2;
/// How opaque the glass pills under a vibrant header's name and buttons are.
const PILL_TINT: f32 = 0.72;
/// The same in a light palette.
const LIGHT_PILL_TINT: f32 = 0.5;
/// How much of the panel colour tints a vibrant sidebar.
const SIDEBAR_TINT: f32 = 0.35;
/// How much black the rail lays over the chat list's colour in a light
/// palette.
const RAIL_SHADE: f32 = 0.05;
/// The same in a dark palette, whose panel is already near black.
const DARK_RAIL_SHADE: f32 = 0.22;
/// How much denser than the palette's shadow colour a bubble's shadow is.
const SHADOW_DENSITY: f32 = 1.04;
/// How far a dark theme's raised edge moves from the surface toward the text.
const DARK_EDGE_TINT: f32 = 0.128;
/// The light palette's shadow opacity, the most a raised surface casts.
const LIGHT_SHADOW_ALPHA: u8 = 50;
/// How far a light theme's raised edge moves from the surface toward white.
const LIGHT_EDGE_TINT: f32 = 0.48;
/// How thick the raised edge is, in points.
pub const RAISED_EDGE: f32 = 1.0;

/// `color` with its opacity scaled by `factor`, up to opaque.
fn denser(color: Color32, factor: f32) -> Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let alpha = (f32::from(a) * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// Converts HSL to color bytes for native drawing.
pub fn hsl_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let color = hsl(hue, saturation, lightness);
    [color.r(), color.g(), color.b()]
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let channel = |value: f32| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

pub const RADIUS: u8 = 8;
pub const RADIUS_SMALL: u8 = 4;
pub const FOCUS_STROKE_WIDTH: f32 = 1.0;
pub const ROW_HEIGHT: f32 = 68.0;
pub const TOP_BAR_HEIGHT: f32 = 60.0;

pub const ICON_BUTTON_PAD: f32 = 12.0;
/// Mixes two colors; `t = 1` returns `b`.
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// WCAG contrast ratio between two opaque colours, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color`, blended toward `toward` only as far as needed to reach `target`
/// contrast on `background`.
pub fn readable_on(background: Color32, color: Color32, toward: Color32, target: f32) -> Color32 {
    let mut step = 0.0;
    loop {
        let candidate = blend(color, toward, step);
        if step >= 1.0 || contrast(candidate, background) >= target {
            return candidate;
        }
        step = (step + 0.05_f32).min(1.0);
    }
}

/// Files can override any subset of a light or dark palette. Never infer
/// an arbitrary field from saved settings or accept a typo as a valid theme.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    #[serde(default)]
    base: Option<String>,
    colors: std::collections::BTreeMap<String, String>,
}

fn parse_palette(text: &str) -> Result<Palette, &'static str> {
    let file: ThemeFile = serde_json::from_str(text).map_err(|_| "Invalid theme JSON")?;
    let mut palette = match file.base.as_deref() {
        Some("light") => Palette::light(),
        Some("dark") | None => Palette::dark(),
        _ => return Err("Unknown theme base"),
    };
    for (name, value) in &file.colors {
        let hex = value.strip_prefix('#').ok_or("Missing #")?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Expected #RRGGBB or #RRGGBBAA");
        }
        let rgb = u32::from_str_radix(hex, 16).map_err(|_| "Invalid color")?;
        let [r, g, b, a] = if hex.len() == 6 {
            (rgb << 8) | 255
        } else {
            rgb
        }
        .to_be_bytes();
        if !palette.set(name, Color32::from_rgba_unmultiplied(r, g, b, a)) {
            return Err("Unknown color name");
        }
    }
    palette.derive(&file.colors.keys().map(String::as_str).collect());
    Ok(palette)
}

fn preset_json(dark: bool, rgb: &[u32; 14]) -> String {
    let colors = [
        "window",
        "panel",
        "surface",
        "surface_hover",
        "surface_active",
        "outline",
        "text",
        "secondary",
        "dim",
        "accent",
        "accent_hover",
        "on_accent",
        "danger",
        "warning",
    ]
    .into_iter()
    .zip(rgb)
    .map(|(name, value)| (name.to_owned(), format!("#{value:06x}")))
    .collect();
    serde_json::to_string_pretty(&ThemeFile {
        base: Some(if dark { "dark" } else { "light" }.into()),
        colors,
    })
    .expect("only string keys and values")
}

pub fn presets() -> impl Iterator<Item = CustomTheme> {
    PRESETS.iter().map(|&(name, dark, ref colors)| CustomTheme {
        filename: format!("{name}.json"),
        palette: parse_palette(&preset_json(dark, colors)).expect("built-in palette"),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Unreadable,
    TooManyEntries,
    TooManyThemes,
    LoaderFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Loading,
    SelectedUnavailable,
    Problem(Problem),
}

#[derive(Default)]
struct Listing {
    files: Vec<CustomTheme>,
    problem: Option<Problem>,
}

struct Request {
    directory: PathBuf,
    selected: Option<String>,
    wake: Box<dyn FnOnce() + Send>,
}

#[derive(Default)]
pub struct Catalog {
    desktop: bool,
    list: Listing,
    loading: Option<mpsc::Receiver<Listing>>,
    pending: Option<Request>,
}

/// Normal launches may populate the local palette folder. Offline previews
/// and tests receive their palette list in memory and never write presets.
pub struct DesktopThemes {
    install_presets: bool,
}
pub const DESKTOP_THEMES: DesktopThemes = DesktopThemes {
    install_presets: true,
};

impl Catalog {
    pub fn preview(themes: Vec<CustomTheme>, _follow_system: bool) -> Self {
        Self {
            list: Listing {
                files: themes,
                problem: None,
            },
            ..Self::default()
        }
    }

    pub fn enable_desktop_themes(&mut self, options: DesktopThemes) {
        self.desktop = options.install_presets;
    }

    pub fn find(&self, name: &str) -> Option<&CustomTheme> {
        self.list.files.iter().find(|theme| theme.filename == name)
    }

    pub fn picker_themes(&self) -> impl Iterator<Item = &CustomTheme> {
        self.list.files.iter()
    }

    pub fn status(&self, selected: Option<&str>) -> Option<Status> {
        if self.loading.is_some() {
            return Some(Status::Loading);
        }
        if selected.is_some_and(|name| self.find(name).is_none()) {
            return Some(Status::SelectedUnavailable);
        }
        self.list.problem.map(Status::Problem)
    }

    /// Keep at most one scan in flight, coalescing reloads until it completes.
    pub fn start(
        &mut self,
        directory: PathBuf,
        selected: Option<String>,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let request = Request {
            directory,
            selected,
            wake: Box::new(wake),
        };
        if self.loading.is_some() {
            self.pending = Some(request);
        } else {
            self.scan(request);
        }
    }

    fn scan(&mut self, request: Request) {
        let (tx, rx) = mpsc::channel();
        let desktop = self.desktop;
        let started = std::thread::Builder::new()
            .name("themes".into())
            .spawn(move || {
                let result = load(&request.directory, request.selected.as_deref(), desktop);
                if tx.send(result).is_ok() {
                    (request.wake)();
                }
            });
        if started.is_ok() {
            self.loading = Some(rx);
        } else {
            self.list.problem = Some(Problem::LoaderFailed);
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.loading else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            result => result,
        };
        self.loading = None;
        if let Some(request) = self.pending.take() {
            self.scan(request);
            return false;
        }
        match result {
            Ok(list) => self.list = list,
            Err(_) => self.list.problem = Some(Problem::LoaderFailed),
        }
        true
    }
}

const MAX_BYTES: u64 = 64 * 1024;

/// Cap the read itself as well as checking the opened file. A symlink may
/// point to a palette elsewhere, but a pipe must never block the loader.
fn read_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let metadata = path.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut bytes = String::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut bytes)?;
    if bytes.len() > MAX_BYTES as usize {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn palette_file(folder: &Path, filename: &str) -> Option<CustomTheme> {
    if !filename.ends_with(".json") || filename.starts_with('.') || filename.contains('/') {
        return None;
    }
    let text = read_file(&folder.join(filename)).ok()?;
    match parse_palette(&text) {
        Ok(palette) => Some(CustomTheme {
            filename: filename.to_owned(),
            palette,
        }),
        Err(reason) => {
            log::warn!("Skipping local theme: {reason}");
            None
        }
    }
}

/// The existing marker records palettes installed on first launch. Respect
/// both edited and deliberately removed palettes. Never overwrite a theme.
fn install_presets(folder: &Path) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(folder)?;
    let marker = folder.join(".installed-palettes");
    let previous = match read_file(&marker) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut known: BTreeSet<_> = previous.lines().map(str::to_owned).collect();
    let mut changed = false;
    for (name, dark, rgb) in PRESETS {
        let filename = format!("{name}.json");
        if !known.insert(filename.clone()) {
            continue;
        }
        let target = folder.join(filename);
        if !target.try_exists()? {
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            file.write_all(preset_json(*dark, rgb).as_bytes())?;
            if let Err(e) = file.persist_noclobber(&target)
                && e.error.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(e.error);
            }
        }
        changed = true;
    }
    if changed {
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        for name in known {
            writeln!(file, "{name}")?;
        }
        file.persist(marker).map_err(|e| e.error)?;
    }
    Ok(())
}

fn load(folder: &Path, selected: Option<&str>, desktop: bool) -> Listing {
    let mut list = Listing::default();
    if desktop && install_presets(folder).is_err() {
        log::warn!("Unable to install local palettes");
        list.problem = Some(Problem::Unreadable);
        list.files
            .extend(presets().filter(|theme| !folder.join(&theme.filename).exists()));
    }
    if let Some(theme) = selected.and_then(|name| palette_file(folder, name)) {
        list.files.push(theme);
    }
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                list.problem = Some(Problem::Unreadable);
            }
            return list;
        }
    };
    let mut names = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i >= 512 {
            list.problem = Some(Problem::TooManyEntries);
            return list;
        }
        let Ok(entry) = entry else {
            list.problem = Some(Problem::Unreadable);
            return list;
        };
        if let Ok(name) = entry.file_name().into_string()
            && Some(name.as_str()) != selected
            && name.ends_with(".json")
        {
            names.push(name);
        }
    }
    names.sort_unstable();
    for name in names {
        if let Some(theme) = palette_file(folder, &name) {
            if list.files.len() >= 128 {
                list.problem = Some(Problem::TooManyThemes);
                break;
            }
            list.files.push(theme);
        }
    }
    list.files.sort_by(|a, b| a.filename.cmp(&b.filename));
    list
}

// Color values of the twelve existing community palettes, in preset_json order.
#[rustfmt::skip]
const PRESETS: &[(&str,bool,[u32;14])] = &[
    ("Alucard", false, [0xFFFBEB, 0xEFEDDC, 0xECE9DF, 0xDEDCCF, 0xCFCFDE, 0xCECCC0, 0x1F1F1F, 0x6C664B, 0x6C664B, 0x644AC9, 0xA3144D, 0xFFFBEB, 0xDE5735, 0xA39514]),
    ("Catppuccin Frappe", true, [0x303446, 0x292c3c, 0x414559, 0x51576d, 0x626880, 0x737994, 0xc6d0f5, 0xa5adce, 0x838ba7, 0x8caaee, 0xbabbf1, 0x303446, 0xe78284, 0xe5c890]),
    ("Catppuccin Latte", false, [0xeff1f5, 0xeaecf1, 0xe2e4ea, 0xdbdee4, 0xd2d4dc, 0xced1d9, 0x4c4f69, 0x7d8093, 0x9ea0af, 0x1e66f5, 0x2563e0, 0xeff1f5, 0xd20f39, 0xdf8e1d]),
    ("Catppuccin Macchiato", true, [0x24273a, 0x1e2030, 0x363a4f, 0x494d64, 0x5b6078, 0x6e738d, 0xcad3f5, 0xa5adcb, 0x8087a2, 0x8aadf4, 0xb7bdf8, 0x24273a, 0xed8796, 0xeed49f]),
    ("Catppuccin", true, [0x1e1e2e, 0x232434, 0x2c2d3e, 0x333446, 0x3e3f52, 0x414356, 0xcdd6f4, 0x999fb9, 0x767a91, 0x89b4fa, 0x93b9f9, 0x1e1e2e, 0xf38ba8, 0xf9e2af]),
    ("Dracula", true, [0x282A36, 0x21222C, 0x30323F, 0x3A3D4B, 0x44475A, 0x44475A, 0xF8F8F2, 0xB6B7C9, 0x9295A5, 0xBD93F9, 0xD6ACFF, 0x282A36, 0xFF5555, 0xFFB86C]),
    ("Nord", true, [0x2e3440, 0x333945, 0x3c424e, 0x424854, 0x4d535e, 0x505662, 0xd8dee9, 0xa5abb6, 0x838995, 0x81a1c1, 0x8eaac7, 0x2e3440, 0xbf616a, 0xebcb8b]),
    ("Ristretto", true, [0x2c2525, 0x322a2a, 0x3b3334, 0x423b3b, 0x4d4546, 0x514949, 0xe6d9db, 0xaea3a4, 0x897f80, 0xf38d70, 0xf19880, 0x2c2525, 0xfd6883, 0xf9cc6c]),
    ("Rose Pine Dawn", false, [0xfaf4ed, 0xfffaf3, 0xf2e9e1, 0xdfdad9, 0xcecacd, 0xdfdad9, 0x575279, 0x797593, 0x9893a5, 0x907aa9, 0x575279, 0xfaf4ed, 0xb4637a, 0xea9d34]),
    ("Rose Pine Moon", true, [0x232136, 0x2a273f, 0x393552, 0x44415a, 0x56526e, 0x44415a, 0xe0def4, 0x908caa, 0x6e6a86, 0xc4a7e7, 0xf0cdcb, 0x232136, 0xeb6f92, 0xf6c177]),
    ("Rose Pine", true, [0x191724, 0x1f1d2e, 0x26233a, 0x403d52, 0x524f67, 0x403d52, 0xe0def4, 0x908caa, 0x6e6a86, 0xc4a7e7, 0xf0cdcb, 0x191724, 0xeb6f92, 0xf6c177]),
    ("Tokyo Night", true, [0x1a1b26, 0x1e202b, 0x252734, 0x2b2d3b, 0x343646, 0x373949, 0xa9b1d6, 0x7e84a1, 0x62667e, 0x7aa2f7, 0x81a4f2, 0x1a1b26, 0xf7768e, 0xe0af68]),
];

/// Template images for AppKit, at the same 24-point view box as the
/// original artwork. The host tints these masks for the active appearance.
macro_rules! symbol {
    ($path:literal) => { concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d=""##, $path, r#""/></svg>"#).as_bytes() };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Archive,
    ArrowLeft,
    Bell,
    Calendar,
    Check,
    ChevronRight,
    ChevronUp,
    CircleAlert,
    CircleDashed,
    Ellipsis,
    Image,
    Inbox,
    Link,
    Lock,
    LockOpen,
    Maximize,
    MessageCircle,
    Mic,
    MicOff,
    Minimize,
    Phone,
    PhoneIncoming,
    PhoneMissed,
    PhoneOff,
    PhoneOutgoing,
    Pin,
    Plus,
    Refresh,
    Search,
    Send,
    Settings,
    Smartphone,
    Smile,
    SquarePen,
    Star,
    StickyNote,
    Timer,
    User,
    Users,
    Video,
    VideoOff,
    ViewOnce,
    Volume2,
    VolumeX,
    WifiOff,
}
impl Icon {
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Archive => include_bytes!("../assets/icons/archive.svg"),
            Self::ArrowLeft => symbol!("M20 12H4m7-7-7 7 7 7"),
            Self::Bell => include_bytes!("../assets/icons/bell.svg"),
            Self::Check => symbol!("M4 12l5 5L20 6"),
            Self::ChevronRight => symbol!("M9 6l6 6-6 6"),
            Self::ChevronUp => symbol!("M6 15l6-6 6 6"),
            Self::CircleAlert => symbol!("M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 7v5m0 4v.1"),
            Self::Calendar => include_bytes!("../assets/icons/calendar-clock.svg"),
            Self::CircleDashed => include_bytes!("../assets/icons/circle-dashed.svg"),
            Self::Ellipsis => symbol!("M4 12h.2M12 12h.2M20 12h.2"),
            Self::Image => include_bytes!("../assets/icons/image.svg"),
            Self::Inbox => include_bytes!("../assets/icons/inbox.svg"),
            Self::Link => include_bytes!("../assets/icons/link.svg"),
            Self::Lock => {
                symbol!("M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2ZM7 10V7a5 5 0 0 1 10 0v3")
            }
            Self::LockOpen => include_bytes!("../assets/icons/lock-open.svg"),
            Self::Maximize => symbol!("M14 4h6v6M20 4l-6 6M10 20H4v-6M4 20l6-6"),
            Self::MessageCircle => include_bytes!("../assets/icons/message-circle.svg"),
            Self::Mic => symbol!("M9 5a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0ZM5 11a7 7 0 0 0 14 0M12 18v4"),
            Self::MicOff => include_bytes!("../assets/icons/mic-off.svg"),
            Self::Minimize => symbol!("M20 4l-6 6h6m-6 0V4M4 20l6-6H4m6 0v6"),
            Self::Phone => include_bytes!("../assets/icons/phone.svg"),
            Self::PhoneIncoming => include_bytes!("../assets/icons/phone-incoming.svg"),
            Self::PhoneMissed => include_bytes!("../assets/icons/phone-missed.svg"),
            Self::PhoneOff => include_bytes!("../assets/icons/phone-off.svg"),
            Self::PhoneOutgoing => include_bytes!("../assets/icons/phone-outgoing.svg"),
            Self::Pin => symbol!("M7 3h10m-9 0v6c0 3-4 2-4 7h16c0-5-4-4-4-7V3M12 16v6"),
            Self::Plus => symbol!("M4 12h16M12 4v16"),
            Self::Refresh => symbol!("M21 4v6h-6M3 20v-6h6m12-4A9 9 0 0 0 4 8m-1 6a9 9 0 0 0 17 2"),
            Self::Search => symbol!("M18 10.5a7.5 7.5 0 1 1-15 0a7.5 7.5 0 1 1 15 0M16 16l5 5"),
            Self::Send => include_bytes!("../assets/icons/send.svg"),
            Self::Settings => symbol!(
                "M9.5 4l.8-2h3.4l.8 2 2.1.9 2.2-.7 2.4 2.4-.8 2.2.8 2 1.3.5v2.5l-2 1-.9 2 .5 2.1-2.3 2.2-2.2-.7-2 .8-.6 1h-2.8L9 20.5l-2-.8-1.8.6-2.1-2.6.7-2.2-.8-2-1.2-.6v-2.5l2-1 .8-2-.8-2L6 3.5l1.8 1.2ZM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0"
            ),
            Self::Smartphone => {
                symbol!("M7 2h10q2 0 2 2v16q0 2-2 2H7q-2 0-2-2V4q0-2 2-2ZM12 18h.1")
            }
            Self::Smile => include_bytes!("../assets/icons/smile.svg"),
            Self::SquarePen => symbol!(
                "M12 4H5q-2 0-2 2v13q0 2 2 2h13q2 0 2-2v-7M10 11l8-8a2 2 0 1 1 3 3l-8 8-4 1Z"
            ),
            Self::Star => include_bytes!("../assets/icons/star.svg"),
            Self::StickyNote => include_bytes!("../assets/icons/sticky-note.svg"),
            Self::Timer => include_bytes!("../assets/icons/timer.svg"),
            Self::User => symbol!("M16 7a4 4 0 1 1-8 0a4 4 0 1 1 8 0M4 21v-1q0-5 5-5h6q5 0 5 5v1"),
            Self::Users => symbol!(
                "M13 7a4 4 0 1 1-8 0a4 4 0 1 1 8 0M2 21v-1q0-5 5-5h4q5 0 5 5v1M17 3.5q5 3.5 0 7M19 15.5q3 1 3 5"
            ),
            Self::Video => include_bytes!("../assets/icons/video.svg"),
            Self::VideoOff => include_bytes!("../assets/icons/video-off.svg"),
            Self::ViewOnce => include_bytes!("../assets/icons/view-once.svg"),
            Self::Volume2 => symbol!("M3 9h4l5-5v16l-5-5H3ZM16 9q3 3 0 6M19 5q6 7 0 14"),
            Self::VolumeX => symbol!("M3 9h4l5-5v16l-5-5H3ZM16 9l6 6m0-6-6 6"),
            Self::WifiOff => include_bytes!("../assets/icons/wifi-off.svg"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_colors_keep_their_premultiplied_bytes() {
        let c = Color32::from_rgba_unmultiplied(255, 128, 0, 128);
        assert_eq!(serde_json::to_string(&c).unwrap(), "[128,64,0,128]");
        assert_eq!(c.to_srgba_unmultiplied(), [255, 128, 0, 128]);
        assert_eq!(Color32::TRANSPARENT.to_srgba_unmultiplied(), [0; 4]);
    }

    #[test]
    fn edits_and_deletions_survive_a_catalog_reload() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert_eq!(load(root, None, true).files.len(), 12);
        std::fs::remove_file(root.join("Nord.json")).unwrap();
        std::fs::write(
            root.join("Dracula.json"),
            r##"{"colors":{"accent":"#234567"}}"##,
        )
        .unwrap();
        let loaded = load(root, Some("Dracula.json"), true);
        assert_eq!(loaded.files.len(), 11);
        assert!(!root.join("Nord.json").exists());
        let catalog = Catalog::preview(loaded.files, false);
        assert_eq!(
            catalog.find("Dracula.json").unwrap().palette.accent,
            Color32::from_rgb(35, 69, 103)
        );
        assert_eq!(
            catalog.status(Some("Nord.json")),
            Some(Status::SelectedUnavailable)
        );
    }

    #[test]
    fn invalid_or_oversized_palettes_never_replace_a_selection() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for text in [
            r##"{"colors":{"accent":"#123"}}"##,
            r#"{"colors":{},"unexpected":true}"#,
            r##"{"base":"broken","colors":{"text":"#445566"}}"##,
        ] {
            assert!(parse_palette(text).is_err());
        }
        std::fs::write(
            root.join("oversize.json"),
            " ".repeat(MAX_BYTES as usize + 1),
        )
        .unwrap();
        assert!(read_file(&root.join("oversize.json")).is_err());
        assert!(palette_file(root, "../outside.json").is_none());
        assert!(load(root, Some("oversize.json"), false).files.is_empty());
    }

    #[test]
    fn raised_surfaces_get_a_lit_edge_and_a_denser_shadow() {
        let preset = |name: &str| {
            crate::theme::presets()
                .find(|theme| theme.filename == name)
                .unwrap()
                .palette
        };
        // A mid-dark custom palette follows too.
        let mut mid = Palette::dark();
        mid.chat = Color32::from_rgb(0x3a, 0x3f, 0x4b);
        mid.bubble_in = Color32::from_rgb(0x4c, 0x52, 0x60);
        let palettes = [
            Palette::dark(),
            preset("Catppuccin.json"),
            mid,
            Palette::light(),
            preset("Catppuccin Latte.json"),
        ];
        let luminance = |color: Color32| contrast(color, Color32::BLACK);
        for palette in palettes {
            for fill in [palette.bubble_in, palette.bubble_out, palette.panel] {
                let edge = palette.raised_edge(fill);
                // Lighter than the surface, or the same where it is white.
                assert!(
                    luminance(edge) > luminance(fill) || fill == Color32::WHITE,
                    "{fill:?} -> {edge:?}"
                );
                if palette.dark {
                    // Close to a bubble: a hint, not an outline.
                    if fill != palette.panel {
                        let lift = contrast(edge, palette.chat) / contrast(fill, palette.chat);
                        assert!(lift > 1.05 && lift < 1.6, "{fill:?} -> {edge:?}: {lift}");
                    }
                } else {
                    // Toward white, never toward the dark text.
                    assert_eq!(edge, fill.lerp_to_gamma(Color32::WHITE, LIGHT_EDGE_TINT));
                }
            }
            // The same lift in every theme, as heavy as the light theme's.
            let shadow = palette.bubble_shadow();
            assert_eq!((shadow.offset, shadow.blur), ([0, 2], 6));
            assert_eq!(
                shadow.color,
                Palette::light().bubble_shadow().color,
                "{:?}",
                palette.shadow
            );
        }
    }
    fn assert_readable(name: &str, pairs: &[(&str, Color32, Color32)], target: f32) {
        for (what, color, background) in pairs {
            let ratio = contrast(*color, *background);
            assert!(
                ratio >= target,
                "{name}: {what} is {ratio:.2}:1, needs {target}:1"
            );
        }
    }

    /// Secondary and dim carry real content: previews, times, numbers,
    /// hints. They must reach WCAG AA wherever the built-in themes put them.
    #[test]
    fn built_in_text_colours_reach_aa() {
        for (name, p) in [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ] {
            let mut pairs = Vec::new();
            for (surface, background) in [
                ("window", p.window),
                ("panel", p.panel),
                ("surface", p.surface),
                ("menu", p.overlay),
            ] {
                pairs.push((
                    "secondary on ".to_owned() + surface,
                    p.secondary,
                    background,
                ));
                pairs.push(("dim on ".to_owned() + surface, p.dim, background));
            }
            pairs.push(("accent text on panel".into(), p.accent, p.panel));
            pairs.push(("button label on accent".into(), p.on_accent, p.accent));
            let pairs: Vec<_> = pairs
                .iter()
                .map(|(what, color, background)| (what.as_str(), *color, *background))
                .collect();
            assert_readable(name, &pairs, 4.5);
        }
        let light = Palette::light();
        assert_readable(
            "light",
            &[
                ("secondary on chat", light.secondary, light.chat),
                ("dim on chat", light.dim, light.chat),
            ],
            4.5,
        );
    }

    /// Links in others' Messages bubbles reach WCAG AA, as does their
    /// secondary text.
    #[test]
    fn links_read_on_messages_bubbles() {
        for palette in [Palette::messages(), Palette::messages_light()] {
            let fill = palette.bubble_in;
            let inside = palette.on_bubble(false);
            for (what, color) in [("link", inside.link), ("secondary", inside.secondary)] {
                let ratio = contrast(color, fill);
                assert!(ratio >= 4.5, "dark {}, {what}: {ratio:.2}:1", palette.dark);
            }
        }
    }

    #[test]
    fn glass_keeps_whatsapp_colours() {
        for (glass, classic) in [
            (Palette::messages(), Palette::dark()),
            (Palette::messages_light(), Palette::light()),
        ] {
            assert!(glass.vibrant());
            assert_eq!(glass.chat, classic.chat);
            assert_eq!(glass.accent, classic.accent);
            assert_eq!(glass.bubble_in, classic.bubble_in);
            assert_eq!(glass.bubble_out, classic.bubble_out);
            assert!(contrast(glass.on_bubble(true).link, glass.bubble_out) >= 4.5);
        }
    }

    /// The bubble style never comes from a stored palette, so a cached or
    /// edited one cannot turn a custom theme into the Messages style.
    #[test]
    fn stored_palettes_keep_whatsapp_bubbles() {
        let mut stored = serde_json::to_value(Palette::messages()).unwrap();
        stored["bubbles"] = "messages".into();
        let palette: Palette = serde_json::from_value(stored).unwrap();
        assert_eq!(palette.bubbles, BubbleStyle::WhatsApp);
    }

    /// Bubble contents stay readable for every palette, custom ones included.
    #[test]
    fn bubble_text_is_readable_in_every_palette() {
        let palettes = [
            ("dark", Palette::dark()),
            ("light", Palette::light()),
            ("messages", Palette::messages()),
            ("messages light", Palette::messages_light()),
        ]
        .into_iter()
        .map(|(name, palette)| (name.to_owned(), palette))
        .chain(presets().map(|theme| (theme.filename.clone(), theme.palette)));
        for (name, palette) in palettes {
            for own in [false, true] {
                let fill = if own {
                    palette.bubble_out
                } else {
                    palette.bubble_in
                };
                let bubble = palette.on_bubble(own);
                let name = format!("{name}, {} bubble", if own { "own" } else { "their" });
                assert_readable(
                    &name,
                    &[
                        ("text", bubble.text, fill),
                        ("secondary", bubble.secondary, fill),
                        ("dim", bubble.dim, fill),
                    ],
                    4.5,
                );
                assert_readable(&name, &[("read ticks", bubble.read, fill)], 3.0);
            }
        }
    }

    #[test]
    fn spotifast_palettes_also_colour_the_conversation() {
        let themes: Vec<_> = presets().collect();
        assert_eq!(themes.len(), 12);
        for theme in themes {
            let palette = theme.palette;
            assert_eq!(palette.chat, palette.window);
            assert_eq!(
                palette.bubble_in,
                palette.surface.lerp_to_gamma(palette.text, 0.05)
            );
            assert_ne!(palette.bubble_out, palette.bubble_in);
            assert_eq!(palette.link, palette.accent);
            // Bubbles stand out from the chat more than surfaces do, and
            // their text stays readable.
            let name = &theme.filename;
            assert!(
                contrast(palette.bubble_in, palette.chat) > contrast(palette.surface, palette.chat),
                "{name}: incoming bubbles stand out"
            );
            assert!(
                contrast(palette.bubble_out, palette.chat) > 1.35,
                "{name}: outgoing bubbles stand out"
            );
            for bubble in [palette.bubble_in, palette.bubble_out] {
                assert!(
                    contrast(palette.text, bubble) >= 4.5,
                    "{name}: text on {bubble:?} is readable"
                );
            }
            assert_eq!(
                palette.dark,
                !matches!(
                    theme.filename.as_str(),
                    "Alucard.json" | "Catppuccin Latte.json" | "Rose Pine Dawn.json"
                )
            );
        }
    }

    #[test]
    fn rose_pine_dawn_hovered_primary_buttons_keep_readable_content() {
        let palette = presets()
            .find(|theme| theme.filename == "Rose Pine Dawn.json")
            .unwrap()
            .palette;
        let ratio = contrast(palette.on_accent, palette.accent_hover);
        assert!(ratio >= 4.5, "hover contrast is only {ratio:.2}:1");
    }

    /// Every colour FS Whats has can be set by name, including the chat
    /// colours Spotifast's palettes lack; explicit ones win over derived ones.
    #[test]
    fn palette_files_set_every_colour_and_keep_explicit_chat_colours() {
        let palette: Palette = parse_palette(
            r##"{"base":"light","colors":{"window":"#101010","accent":"#203040","chat":"#010203","bubble_out":"#040506","shadow":"#00000080"}}"##,
        )
        .unwrap();
        assert!(!palette.dark);
        assert_eq!(palette.chat, Color32::from_rgb(1, 2, 3));
        assert_eq!(palette.bubble_out, Color32::from_rgb(4, 5, 6));
        assert_eq!(palette.link, Color32::from_rgb(0x20, 0x30, 0x40));
        assert_eq!(palette.shadow, Color32::from_black_alpha(128));
        assert_eq!(palette.panel, Palette::light().panel);
        for name in [
            "window",
            "panel",
            "surface",
            "surface_hover",
            "surface_active",
            "outline",
            "text",
            "secondary",
            "dim",
            "accent",
            "accent_hover",
            "on_accent",
            "danger",
            "warning",
            "overlay",
            "shadow",
            "chat",
            "bubble_in",
            "bubble_out",
            "link",
            "read",
        ] {
            let mut palette = Palette::dark();
            assert!(palette.set(name, Color32::RED), "{name}");
        }
        assert!(parse_palette(r##"{"colors":{"typo":"#ffffff"}}"##).is_err());
    }

    #[test]
    fn readable_on_leaves_a_readable_colour_alone() {
        let light = Palette::light();
        assert_eq!(
            readable_on(light.bubble_in, light.secondary, light.text, 4.5),
            light.secondary
        );
    }

    #[test]
    fn hsl_hits_the_primaries() {
        assert_eq!(hsl(0.0, 1.0, 0.5), Color32::from_rgb(255, 0, 0));
        assert_eq!(hsl(120.0, 1.0, 0.5), Color32::from_rgb(0, 255, 0));
        assert_eq!(hsl(240.0, 1.0, 0.5), Color32::from_rgb(0, 0, 255));
    }
}
