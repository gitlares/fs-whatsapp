//! WhatsApp message markup for egui.
//!
//! `*bold*`, `_italic_`, `~struck~`, `` `mono` ``, fenced blocks, `> `
//! quotes, `* ` lists, links, phone numbers, email addresses, and named
//! `@mentions`. The fallback renderer uses Apple Color Emoji then Noto.

pub use fs_whats_core::markup::*;
use std::ops::Range;
use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Pos2, Stroke, TextFormat};

use crate::theme;

/// Noto Color Emoji, behind the platform's font.
const BUNDLED: &[u8] = include_bytes!("../assets/fonts/NotoColorEmoji.ttf");

/// Also called by standalone layout fixtures which have no attached window.
fn configure_emoji() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        fastframe_emoji::EmojiSetup::default()
            .bundled(BUNDLED)
            .synchronous(cfg!(any(test, feature = "demo")))
            .install();
    });
}

/// Every window needs the plugin. Font discovery only needs one worker
/// across all window recreations. AppKit panels use their own system font.
pub(crate) fn install_emoji(ctx: &egui::Context) {
    configure_emoji();
    ctx.add_plugin(fastframe_emoji::EmojiPlugin::default());
    static WARM: std::sync::Once = std::sync::Once::new();
    WARM.call_once(|| {
        std::thread::Builder::new()
            .name("emoji-font".into())
            .spawn(fastframe_emoji::warm_up)
            .ok();
    });
}

/// Shape a run with emoji placeholders and apply SF tracking to the new sections.
pub(crate) fn append_emoji(
    ui: &egui::Ui,
    job: &mut LayoutJob,
    placements: &mut Vec<String>,
    text: &str,
    format: &TextFormat,
) -> usize {
    configure_emoji();
    let start = job.sections.len();
    let count = fastframe_emoji::append(ui, job, placements, text, format);
    theme::track_text(job, start);
    count
}

/// Lays out editor text without changing the logical buffer.
///
/// Emoji stay in the text so character offsets match the buffer. The returned
/// clusters are the ones the caller paints over the transparent glyphs.
pub(crate) fn layout_editor(
    ui: &egui::Ui,
    text: &str,
    format: &TextFormat,
    wrap: f32,
    multiline: bool,
) -> (Arc<Galley>, Vec<(usize, usize, String)>) {
    let (mut job, clusters) = draft_job(text, format);
    job.wrap.max_width = wrap;
    job.break_on_newline = multiline;
    job.keep_trailing_whitespace = true;
    let fixed_height =
        (!multiline).then(|| ui.fonts_mut(|fonts| fonts.row_height(&format.font_id)));
    for section in &mut job.sections {
        let style = &mut section.format;
        if fixed_height.is_some() {
            style.line_height = fixed_height;
        }
        if style.color == Color32::TRANSPARENT {
            style.font_id.size *= EMOJI_SCALE;
            style.line_height = style.line_height.map(|height| height * EMOJI_SCALE);
        }
    }
    let galley = fastframe_ui::bidi::reorder(ui.fonts_mut(|fonts| fonts.layout_job(job)));
    (galley, clusters)
}

/// Drafts keep the original characters so caret offsets and emoji ranges
/// survive both system font tracking and inline formatting.
pub(crate) fn draft_job(
    text: &str,
    format: &TextFormat,
) -> (LayoutJob, Vec<(usize, usize, String)>) {
    configure_emoji();
    let (mut job, clusters) = fastframe_emoji::editor_job(text, format);
    theme::track_text(&mut job, 0);
    style_draft(&mut job);
    (job, clusters)
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Chat bubbles enlarge emoji. Descriptions keep their usual line height.
    pub message_emoji: bool,
    pub size: f32,
    pub color: Color32,
    pub secondary: Color32,
    pub link: Color32,
    pub mention: Color32,
}

/// Message text prepared for painting.
pub struct Text {
    pub galley: Arc<Galley>,
    prepared: Arc<Prepared>,
    /// Whether the message is emoji-only and should use a larger size.
    pub big: bool,
}

impl Text {
    /// Emoji sequences represented by placeholder glyphs.
    pub fn placements(&self) -> &[String] {
        &self.prepared.placements
    }

    /// Character ranges linked to web addresses.
    pub fn links(&self) -> &[(Range<usize>, String)] {
        &self.prepared.links
    }

    /// Returns the link at a character index.
    pub fn link_at(&self, character: usize) -> Option<&str> {
        self.links()
            .iter()
            .find(|(range, _)| range.contains(&character))
            .map(|(_, url)| url.as_str())
    }
}

/// Lays text out within `max_width`.
pub fn layout(
    ui: &egui::Ui,
    text: &str,
    mentions: &[Mention],
    style: &Style,
    max_width: f32,
) -> Text {
    layout_rows(ui, text, mentions, style, max_width, usize::MAX)
}

/// Limit a reply preview after wrapping, including explicit paragraph breaks.
pub(crate) fn layout_rows(
    ui: &egui::Ui,
    text: &str,
    mentions: &[Mention],
    style: &Style,
    max_width: f32,
    max_rows: usize,
) -> Text {
    let prepared = prepared(ui, text, mentions, style);
    let mut job = prepared.job.clone();
    job.wrap.max_width = max_width;
    job.wrap.max_rows = max_rows;
    // egui keeps the galley for a job it laid out last frame, and lays it out
    // again when its fonts change, so only the parse above is cached here.
    let galley = fastframe_ui::bidi::layout_job(ui, job);
    Text {
        galley,
        big: prepared.big,
        prepared,
    }
}

/// A message's text parsed into styled runs, before it is wrapped to a width.
struct Prepared {
    job: LayoutJob,
    placements: Vec<String>,
    links: Vec<(Range<usize>, String)>,
    big: bool,
    accessible_text: String,
}

impl Prepared {
    /// Estimate owned heap allocations once at insertion. Font faces are shared.
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.job.text.capacity()
            + self.accessible_text.capacity()
            + self.job.sections.capacity() * size_of::<egui::text::LayoutSection>()
            + self.links.capacity() * size_of::<(Range<usize>, String)>()
            + self
                .links
                .iter()
                .map(|(_, url)| url.capacity())
                .sum::<usize>()
            + self.placements.capacity() * size_of::<String>()
            + self.placements.iter().map(String::capacity).sum::<usize>()
    }
}

/// Parsed texts kept between frames. Scrolling a chat of long messages spent
/// a third of each frame parsing markup, links and emoji it had parsed the
/// frame before.
#[derive(Default)]
struct Cache {
    entries: std::collections::HashMap<u64, (Arc<Prepared>, u64)>,
    bytes: usize,
    last_trim: Option<u64>,
}

/// Parsed texts kept before the ones not drawn in the last two frames go.
const CACHE_ENTRIES: usize = 512;
const CACHE_BYTES: usize = 512 * 1024;

impl Cache {
    fn trim(&mut self, frame: u64) {
        if self.last_trim == Some(frame) {
            return;
        }
        self.last_trim = Some(frame);
        self.entries.retain(|_, (prepared, used)| {
            if used.saturating_add(1) >= frame {
                return true;
            }
            self.bytes -= prepared.bytes();
            false
        });
    }
}

pub(crate) fn cached_bytes(ctx: &egui::Context) -> usize {
    cache(ctx).lock().unwrap_or_else(|p| p.into_inner()).bytes
}

pub(crate) fn trim_inactive(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    cache(ctx)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .trim(frame);
}

fn cache(ctx: &egui::Context) -> Arc<std::sync::Mutex<Cache>> {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<std::sync::Mutex<Cache>>>(egui::Id::unique(
            "fs-whats-markup-cache",
        ))
        .clone()
    })
}

/// Drops every parsed text: the emoji placeholders were measured with the
/// fonts in place when they were parsed.
pub fn fonts_changed(ctx: &egui::Context) {
    clear_cache(ctx);
}

pub(crate) fn clear_cache(ctx: &egui::Context) {
    *cache(ctx)
        .lock()
        .unwrap_or_else(|poison| poison.into_inner()) = Cache::default();
}

/// What a parse depends on: everything but the width it is wrapped to.
fn cache_key(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    for mention in mentions {
        mention.user.hash(&mut hasher);
        mention.name.hash(&mut hasher);
    }
    mentions.len().hash(&mut hasher);
    style.message_emoji.hash(&mut hasher);
    style.size.to_bits().hash(&mut hasher);
    for color in [style.color, style.secondary, style.link, style.mention] {
        color.to_array().hash(&mut hasher);
    }
    ui.pixels_per_point().to_bits().hash(&mut hasher);
    hasher.finish()
}

fn prepared(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> Arc<Prepared> {
    let key = cache_key(ui, text, mentions, style);
    let frame = ui.ctx().cumulative_frame_nr();
    let cache = cache(ui.ctx());
    if let Some((prepared, used)) = cache
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .entries
        .get_mut(&key)
    {
        *used = frame;
        return Arc::clone(prepared);
    }
    let prepared = Arc::new(prepare(ui, text, mentions, style));
    let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
    let bytes = prepared.bytes();
    if cache.entries.len() >= CACHE_ENTRIES || cache.bytes + bytes > CACHE_BYTES {
        cache.trim(frame);
    }
    if let Some((existing, used)) = cache.entries.get_mut(&key) {
        *used = frame;
        return Arc::clone(existing);
    }
    cache.bytes += bytes;
    cache.entries.insert(key, (Arc::clone(&prepared), frame));
    prepared
}

/// How much larger an emoji among words is drawn than the words, in a
/// message and in the composer. The placeholder carries the emoji's width and
/// the row's height, so scaling it scales the picture painted over it.
pub(crate) const EMOJI_SCALE: f32 = 1.5;

/// How many times the text size a message of up to three emoji and nothing
/// else is set in.
const BIG_EMOJI_SIZE: f32 = 3.0;

/// Enlarges the emoji placeholders appended since section `from`.
fn enlarge_emoji(job: &mut LayoutJob, from: usize) {
    let placeholder = fastframe_emoji::PLACEHOLDER.to_string();
    for section in &mut job.sections[from..] {
        if job.text[section.byte_range.start.0..section.byte_range.end.0] == placeholder {
            section.format.font_id.size *= EMOJI_SCALE;
            section.format.line_height = section.format.line_height.map(|h| h * EMOJI_SCALE);
        }
    }
}

fn prepare(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> Prepared {
    let big =
        style.message_emoji && fastframe_emoji::only_emoji(text).is_some_and(|count| count <= 3);
    let size = if big {
        style.size * BIG_EMOJI_SIZE
    } else {
        style.size
    };
    let mut job = LayoutJob::default();
    let mut placements = Vec::new();
    let mut links = Vec::new();
    let mut characters = 0;
    let mut accessible_text = String::with_capacity(text.len());
    for span in parse(text, mentions) {
        accessible_text.push_str(&span.text);
        let font_id = if span.mono {
            FontId::monospace(size * 0.95)
        } else if span.bold || span.mention {
            theme::bold(size)
        } else {
            theme::regular(size)
        };
        let color = if span.link.is_some() {
            style.link
        } else if span.mention {
            style.mention
        } else if span.quote && span.text.starts_with('▎') {
            style.secondary
        } else {
            style.color
        };
        let format = TextFormat {
            font_id,
            color,
            italics: span.italic,
            underline: if span.link.is_some() {
                Stroke::new(1.0, style.link)
            } else {
                Stroke::NONE
            },
            strikethrough: if span.strike {
                Stroke::new(1.0, color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        };
        let before = characters;
        let first_section = job.sections.len();
        let count = if style.message_emoji {
            let count = append_emoji(ui, &mut job, &mut placements, &span.text, &format);
            if !big {
                enlarge_emoji(&mut job, first_section);
            }
            count
        } else {
            // Descriptions keep Unicode in the selectable text and use
            // the ordinary label emoji renderer. Link offsets use that
            // same text, including variation selectors and joiners.
            job.append(&span.text, 0.0, format);
            theme::track_text(&mut job, first_section);
            span.text.chars().count()
        };
        let after = before + count;
        if let Some(url) = span.link {
            links.push((before..after, url));
        }
        characters = after;
    }
    if job.text.is_empty() {
        job.append(
            " ",
            0.0,
            TextFormat::simple(theme::regular(size), style.color),
        );
    }
    Prepared {
        job,
        placements,
        links,
        big,
        accessible_text,
    }
}

/// Paints laid-out text at `pos`.
pub fn paint(ui: &egui::Ui, text: &Text, pos: Pos2, fallback: Color32) {
    ui.painter().galley(pos, text.galley.clone(), fallback);
    fastframe_emoji::paint(ui, &text.galley, pos, text.placements());
}

/// Paints selectable text. The response must sense clicks and drags. Set
/// `visible` false for off-screen galleys kept only for selection state.
pub fn paint_selectable(
    ui: &egui::Ui,
    text: &Text,
    response: &egui::Response,
    pos: Pos2,
    fallback: Color32,
    visible: bool,
) {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Label,
            ui.is_enabled(),
            &text.prepared.accessible_text,
        )
    });
    // egui treats non-overlapping text bounds as separate columns. Incoming
    // and outgoing bubbles are one transcript even when both contain short
    // text. Give selection a shared column while keeping every glyph in its
    // original screen position; layout, hit targets, and link offsets stay put.
    let mut galley = (*text.galley).clone();
    let column = ui.clip_rect().x_range();
    // Both ends on whole physical pixels: egui rounds where it paints the
    // galley, not this shift, so a fractional offset left every glyph of a
    // bubble between pixels and blurred it (0.21 px at 133%).
    let ppp = ui.pixels_per_point();
    let pos = Pos2::new(pos.x.round_to_pixels(ppp), pos.y);
    let selection_pos = Pos2::new(column.min.round_to_pixels(ppp), pos.y);
    let offset = pos.x - selection_pos.x;
    for row in &mut galley.rows {
        row.pos.x += offset;
    }
    galley.rect.min.x = 0.0;
    galley.rect.max.x = column.span();
    galley.mesh_bounds = galley.mesh_bounds.translate(egui::vec2(offset, 0.0));
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        response,
        selection_pos,
        Arc::new(galley),
        fallback,
        egui::Stroke::NONE,
    );
    if visible {
        fastframe_emoji::paint(ui, &text.galley, pos, text.placements());
    }
}

trait Apply {
    fn apply(self, fmt: &mut TextFormat);
}
impl Apply for Inline {
    fn apply(self, fmt: &mut TextFormat) {
        if fmt.color == Color32::TRANSPARENT {
            return;
        }
        match self {
            Self::Marker => fmt.color = fmt.color.gamma_multiply(0.6),
            Self::Code => {
                fmt.font_id = FontId::monospace(fmt.font_id.size * 0.95);
                fmt.extra_letter_spacing = 0.0;
            }
            Self::Text([bold, italic, strike]) => {
                if bold {
                    fmt.font_id = theme::bold(fmt.font_id.size);
                }
                fmt.italics = italic;
                if strike {
                    fmt.strikethrough = Stroke::new(1.0, fmt.color);
                }
            }
        }
    }
}

/// Walk the draft and its emoji sections together. Only split a section
/// when formatting changes within it. Cursor positions remain logical.
fn style_draft(job: &mut LayoutJob) {
    const MARKERS: [char; 4] = ['*', '_', '~', '`'];
    if !job.text.contains(MARKERS) {
        return;
    }
    let mut sections = std::mem::take(&mut job.sections).into_iter().peekable();
    let mut append = |end: usize, kind: Option<Inline>| {
        while let Some(section) = sections.peek_mut() {
            if section.byte_range.start.0 >= end {
                break;
            }
            let mut part = if section.byte_range.end.0 <= end {
                sections.next().unwrap()
            } else {
                let mut part = section.clone();
                part.byte_range.end.0 = end;
                section.byte_range.start.0 = end;
                section.leading_space = 0.0;
                part
            };
            if let Some(style) = kind {
                style.apply(&mut part.format);
            }
            job.sections.push(part);
        }
    };
    let mut offset = 0;
    let mut block = false;
    for line in job.text.split('\n') {
        let mut style = |range: Range<usize>, kind| {
            if !matches!(kind, Inline::Text([false, false, false])) {
                append(offset + range.start, None);
                append(offset + range.end, Some(kind));
            }
        };
        if line.trim() == "```" {
            block = !block;
            style(0..line.len(), Inline::Marker);
        } else if block {
            style(0..line.len(), Inline::Code);
        } else if line.contains(MARKERS) {
            inline_runs(line, &mut style);
        }
        offset += line.len() + 1;
    }
    job.sections.extend(sections);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bundled font alone, as a Mac falls back to it.
    fn bundled() -> fastframe_emoji::Emoji {
        fastframe_emoji::EmojiSetup::default()
            .system(false)
            .bundled(BUNDLED)
            .load()
    }

    #[test]
    fn the_bundled_font_renders_colour_emoji() {
        let picture = bundled().render("\u{1F600}", 72).expect("grinning face");
        assert_eq!(picture.size[1], 72);
        assert!(picture.has_colour());
    }

    #[test]
    fn the_bundled_font_joins_sequences() {
        let emoji = bundled();
        for sequence in ["🇩🇪", "👍🏽", "👨‍👩‍👧", "#️⃣", "🏳️‍🌈"]
        {
            let joined = emoji.render(sequence, 72).expect("a picture");
            let first: String = sequence.chars().take(1).collect();
            assert_ne!(
                Some(joined),
                emoji.render(&first, 72),
                "{sequence} fell back to its first part"
            );
        }
    }

    /// Every emoji a picker offers has the bundled font's own picture: not
    /// nothing, and not the first part of a sequence the font can't join.
    #[test]
    fn the_bundled_font_draws_every_offered_emoji() {
        let emoji = bundled();
        let mut missing = Vec::new();
        for offered in crate::emoji::catalogue() {
            let text = offered.as_str();
            let picture = emoji.render(text, 16);
            let parts = text.chars().filter(|c| *c != '\u{FE0F}').count();
            let first: String = text.chars().take(1).collect();
            if picture.is_none() || (parts > 1 && picture == emoji.render(&first, 16)) {
                missing.push(format!("{text} {}", offered.name()));
            }
        }
        assert!(missing.is_empty(), "the bundled font lacks {missing:?}");
    }

    #[test]
    fn placeholders_line_up_with_placements() {
        let mut job = LayoutJob::default();
        let mut placements = Vec::new();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            append_emoji(
                ui,
                &mut job,
                &mut placements,
                "a 😀 b",
                &TextFormat::default(),
            );
        });
        output.textures_delta.clear();
        assert!(
            fastframe_emoji::available(),
            "the bundled font is always there"
        );
        assert_eq!(placements, vec!["😀".to_owned()]);
        assert_eq!(job.text.matches(fastframe_emoji::PLACEHOLDER).count(), 1);
    }

    #[test]
    fn an_editor_job_keeps_the_text_and_places_the_emoji() {
        let format =
            egui::TextFormat::simple(egui::FontId::proportional(14.0), egui::Color32::WHITE);
        let text = "hi 😊 and 👍🏽!";
        let (job, clusters) = draft_job(text, &format);
        assert_eq!(job.text, text, "the galley must mirror the buffer");
        assert_eq!(clusters.len(), 2);
        for (start, length, cluster) in &clusters {
            assert_eq!(
                text.chars().skip(*start).take(*length).collect::<String>(),
                *cluster
            );
        }
    }

    #[test]
    fn emoji_only_messages_are_counted() {
        assert_eq!(fastframe_emoji::only_emoji("😂"), Some(1));
        assert_eq!(fastframe_emoji::only_emoji("😂 🙏"), Some(2));
        assert_eq!(fastframe_emoji::only_emoji("ok 😂"), None);
    }

    fn draft(text: &str) -> LayoutJob {
        let format = TextFormat::simple(theme::regular(14.0), Color32::WHITE);
        let (job, _) = draft_job(text, &format);
        assert_eq!(job.text, text);
        let mut cursor = 0;
        for section in &job.sections {
            assert_eq!(section.byte_range.start.0, cursor);
            cursor = section.byte_range.end.0;
            assert!(text.is_char_boundary(cursor));
        }
        assert_eq!(cursor, text.len());
        job
    }

    fn format_at<'a>(job: &'a LayoutJob, needle: &str) -> &'a TextFormat {
        let byte = job.text.find(needle).unwrap();
        &job.sections
            .iter()
            .find(|s| s.byte_range.start.0 <= byte && byte < s.byte_range.end.0)
            .unwrap()
            .format
    }

    #[test]
    fn draft_previews_styles_without_changing_emoji_or_edit_offsets() {
        let job =
            draft("¡Hola! *café 👍🏽 _sí_* ~ayer~ `día` ```漢字```\n```\n*literal*\n```\nnormal");
        assert_eq!(format_at(&job, "café").font_id, theme::bold(14.0));
        assert_eq!(format_at(&job, "👍").color, Color32::TRANSPARENT);
        assert_eq!(format_at(&job, "sí").font_id, theme::bold(14.0));
        assert!(format_at(&job, "sí").italics);
        assert_ne!(format_at(&job, "ayer").strikethrough, Stroke::NONE);
        for word in ["día", "漢字", "literal"] {
            assert_eq!(
                format_at(&job, word).font_id.family,
                egui::FontFamily::Monospace
            );
        }
        assert_eq!(format_at(&job, "normal").font_id, theme::regular(14.0));
        assert_ne!(format_at(&job, "*").color, Color32::WHITE);
    }

    #[test]
    fn draft_reverts_when_a_marker_is_removed_and_leaves_urls_alone() {
        let job = draft("*text*");
        assert_eq!(format_at(&job, "text").font_id, theme::bold(14.0));
        for text in [
            "*text",
            "text*",
            "https://example.org/_file_/a",
            "a_b_c",
            "* list",
        ] {
            let job = draft(text);
            assert!(job.sections.iter().all(|s| !s.format.italics
                && s.format.font_id == theme::regular(14.0)
                && s.format.color == Color32::WHITE));
        }
    }
}
#[cfg(test)]
mod monospace_tests {
    use super::*;

    fn mono(text: &str) -> Vec<(String, bool)> {
        parse(text, &[])
            .into_iter()
            .map(|span| (span.text, span.mono))
            .collect()
    }

    #[test]
    fn triple_backticks_mark_monospace_on_a_line() {
        assert_eq!(
            mono("say ```hello``` now"),
            vec![
                ("say ".into(), false),
                ("hello".into(), true),
                (" now".into(), false),
            ]
        );
        assert_eq!(mono("```hello```"), vec![("hello".into(), true)]);
        // Preserve all text after an unmatched marker.
        assert_eq!(
            mono("```a```\nb"),
            vec![
                ("a".into(), true),
                ("\n".into(), false),
                ("b".into(), false)
            ]
        );
    }

    #[test]
    fn a_fence_line_still_opens_a_block() {
        let spans = mono("```\ncode\n```\nafter");
        assert!(spans.iter().any(|(text, mono)| text == "code" && *mono));
        assert!(spans.iter().any(|(text, mono)| text == "after" && !*mono));
    }

    #[test]
    fn web_links_are_listed_once_without_mail_addresses() {
        assert_eq!(
            links("see https://a.b/c, then spotifast.rocks and https://a.b/c again"),
            vec!["https://a.b/c", "https://spotifast.rocks"]
        );
        assert!(links("mail hello@section8berlin.com or nothing").is_empty());
        assert!(links("version 0.3.0 of main.rs").is_empty());
    }

    fn style() -> Style {
        Style {
            message_emoji: true,
            size: 14.0,
            color: Color32::WHITE,
            secondary: Color32::GRAY,
            link: Color32::LIGHT_BLUE,
            mention: Color32::GREEN,
        }
    }

    #[test]
    fn selectable_description_keeps_emoji_and_link_positions() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut description = style();
            description.message_emoji = false;
            let prefix = "Team 👩🏽‍💻 ";
            let link = "https://example.org/team";
            let text = format!("{prefix}{link}");
            let laid = layout(ui, &text, &[], &description, 400.0);
            assert_eq!(laid.galley.text(), text);
            assert!(laid.placements().is_empty());
            assert_eq!(laid.link_at(prefix.chars().count() - 1), None);
            assert_eq!(laid.link_at(prefix.chars().count()), Some(link));
        });
        output.textures_delta.clear();
    }

    fn cached(ctx: &egui::Context) -> usize {
        cache(ctx).lock().unwrap().entries.len()
    }

    #[test]
    #[ignore = "manual rich text footprint probe"]
    fn parsed_message_footprint() {
        let ctx = egui::Context::default();
        let body = "*headline* _detail_ ~old~ https://example.org/test ".repeat(28);
        for batch in 0..48 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for i in 0..10 {
                    let text = format!("{batch} {i} {body}");
                    std::hint::black_box(prepared(ui, &text, &[], &style()));
                }
            });
            output.textures_delta.clear();
        }
        println!("retained {} prepared messages", cached(&ctx));
        std::thread::sleep(std::time::Duration::from_secs(2));
        std::hint::black_box(ctx);
    }

    /// A text drawn frame after frame is parsed once, at any width, and lays
    /// out the same as a fresh parse; another text, style or mention list is
    /// a parse of its own.
    #[test]
    fn a_drawn_text_is_parsed_once_and_laid_out_the_same() {
        let ctx = egui::Context::default();
        let text = "*bold* and https://example.com with @Ada 😀";
        let mentions = [Mention {
            user: "ada".into(),
            name: "Ada".into(),
        }];
        let mut laid = Vec::new();
        for width in [300.0, 300.0, 120.0] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let text = layout(ui, text, &mentions, &style(), width);
                laid.push((
                    text.galley.text().to_owned(),
                    text.galley.rows.len(),
                    text.links().to_vec(),
                    text.placements().to_vec(),
                    text.prepared.accessible_text.clone(),
                ));
            });
            output.textures_delta.clear();
        }
        assert_eq!(cached(&ctx), 1, "one parse for one text");
        assert_eq!(laid[0], laid[1]);
        assert!(laid[2].1 > laid[0].1, "the narrower width wraps more");
        let fresh = {
            let mut fresh = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let prepared = prepare(ui, text, &mentions, &style());
                fresh = Some((prepared.job.text, prepared.links, prepared.placements));
            });
            output.textures_delta.clear();
            fresh.unwrap()
        };
        assert_eq!(
            fresh,
            (laid[0].0.clone(), laid[0].2.clone(), laid[0].3.clone())
        );

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            layout(ui, "another text", &mentions, &style(), 300.0);
            layout(ui, text, &[], &style(), 300.0);
            let bigger = Style {
                size: 20.0,
                ..style()
            };
            layout(ui, text, &mentions, &bigger, 300.0);
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), 4);
        fonts_changed(&ctx);
        assert_eq!(cached(&ctx), 0, "new fonts parse again");
    }

    /// Emoji among words are drawn larger than the words, in width and in the
    /// row's height, and the words are left alone. A message of only emoji is
    /// set in the bigger size instead, without scaling twice.
    #[test]
    fn emoji_in_a_message_are_larger_than_the_words() {
        let ctx = egui::Context::default();
        let mut sizes = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let plain = {
                let mut job = LayoutJob::default();
                let mut placements = Vec::new();
                let format = TextFormat {
                    font_id: theme::regular(style().size),
                    ..Default::default()
                };
                append_emoji(ui, &mut job, &mut placements, "hi 😀", &format);
                job
            };
            let prepared = prepare(ui, "hi 😀", &[], &style());
            sizes = Some((plain, prepared.job));
        });
        output.textures_delta.clear();
        let (plain, scaled) = sizes.unwrap();
        let placeholder = fastframe_emoji::PLACEHOLDER.to_string();
        let find = |job: &LayoutJob, emoji: bool| {
            job.sections
                .iter()
                .find(|section| {
                    (job.text[section.byte_range.start.0..section.byte_range.end.0] == placeholder)
                        == emoji
                })
                .map(|section| section.format.clone())
                .expect("the message has the section")
        };
        let (before, after) = (find(&plain, true), find(&scaled, true));
        assert!((after.font_id.size / before.font_id.size - EMOJI_SCALE).abs() < 1e-4);
        if let (Some(before), Some(after)) = (before.line_height, after.line_height) {
            assert!((after / before - EMOJI_SCALE).abs() < 1e-4);
        }
        assert_eq!(
            find(&plain, false).font_id.size,
            find(&scaled, false).font_id.size,
            "the words around the emoji keep their size"
        );
    }

    #[test]
    fn large_parses_evict_old_text_even_below_the_entry_limit() {
        let ctx = egui::Context::default();
        let body = "*bold* _detail_ 😀 https://example.org/test ".repeat(24);
        let mut held = None;
        for frame in 0..6 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for i in 0..10 {
                    let text = format!("{frame} {i} {body}");
                    let p = prepared(ui, &text, &[], &style());
                    assert_eq!(p.accessible_text, plain(&text, &[]));
                }
                let visible = prepared(ui, "visible", &[], &style());
                if let Some(old) = &held {
                    assert!(Arc::ptr_eq(old, &visible));
                }
                held = Some(visible);
            });
            output.textures_delta.clear();
        }
        assert!(cached(&ctx) < 61);
        assert!(cached_bytes(&ctx) > 0);
        clear_cache(&ctx);
        assert_eq!(cached_bytes(&ctx), 0);
    }

    /// The cache stays bounded: past its size, texts not drawn in the last
    /// two frames go, and the ones on screen stay.
    #[test]
    fn the_parse_cache_keeps_only_what_is_drawn_once_full() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for index in 0..CACHE_ENTRIES {
                layout(ui, &format!("old {index}"), &[], &style(), 300.0);
            }
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), CACHE_ENTRIES);
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                layout(ui, "on screen", &[], &style(), 300.0);
            });
            output.textures_delta.clear();
        }
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            layout(ui, "on screen", &[], &style(), 300.0);
            layout(ui, "new", &[], &style(), 300.0);
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), 2, "only what the last frames drew stays");
    }
}
