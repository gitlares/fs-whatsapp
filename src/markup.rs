//! WhatsApp message markup for egui.
//!
//! `*bold*`, `_italic_`, `~struck~`, `` `mono` ``, fenced blocks, `> `
//! quotes, `* ` lists, links, phone numbers, email addresses, and named
//! `@mentions`. Emoji go through [`crate::emoji`].

use std::ops::Range;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Pos2, Stroke, TextFormat};
use fastframe_text::snap_to_pixels;

use crate::bidi;
use crate::emoji;
use crate::theme;

/// WhatsApp mention id and display name.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub user: String,
    pub name: String,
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

#[derive(Clone, Debug, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    mono: bool,
    link: Option<String>,
    mention: bool,
    /// Paints a quoted line's bar and indent.
    quote: bool,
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
    let galley = bidi::layout_job(ui, job);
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
    let big = style.message_emoji && emoji::only_emoji(text).is_some_and(|count| count <= 3);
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
        let after = before + emoji::append(ui, &mut job, &mut placements, &span.text, &format);
        if style.message_emoji && !big {
            enlarge_emoji(&mut job, first_section);
        }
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
    emoji::paint(ui, &text.galley, pos, text.placements());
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
    let pos = Pos2::new(snap_to_pixels(pos.x, ppp), pos.y);
    let offset = pos.x - snap_to_pixels(column.min, ppp);
    for row in &mut galley.rows {
        row.pos.x += offset;
    }
    galley.rect.min.x = 0.0;
    galley.rect.max.x = column.span();
    galley.mesh_bounds = galley.mesh_bounds.translate(egui::vec2(offset, 0.0));
    let selection_pos = Pos2::new(snap_to_pixels(column.min, ppp), pos.y);
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        response,
        selection_pos,
        Arc::new(galley),
        fallback,
        egui::Stroke::NONE,
    );
    if visible {
        emoji::paint(ui, &text.galley, pos, text.placements());
    }
}

/// The web addresses in `text`, each once, in reading order, found the way
/// a bubble underlines them. Mail addresses are left out: they do not open
/// in a browser.
pub fn links(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for span in parse(text, &[]) {
        if let Some(link) = span.link
            && !link.starts_with("mailto:")
            && !found.contains(&link)
        {
            found.push(link);
        }
    }
    found
}

/// Plain text with resolved mentions, used in previews.
pub fn plain(text: &str, mentions: &[Mention]) -> String {
    parse(text, mentions)
        .into_iter()
        .map(|span| span.text)
        .collect()
}

/// Replaces mention ids with names without parsing other markup.
pub fn name_mentions(text: &str, mentions: &[Mention]) -> String {
    if mentions.is_empty() {
        return text.to_owned();
    }
    plain(text, mentions)
}

// Characters the scans have read. The tests count them, to keep the work
// per character of a message fixed (#1177).
#[cfg(test)]
thread_local! {
    static READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts what a scan read.
#[inline]
fn tally(read: usize) {
    #[cfg(test)]
    READS.with(|reads| reads.set(reads.get() + read as u64));
    let _ = read;
}

fn parse(text: &str, mentions: &[Mention]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut in_block = false;
    let mut first = true;
    for line in text.split('\n') {
        if !first {
            spans.push(Span {
                text: "\n".to_owned(),
                ..Default::default()
            });
        }
        first = false;
        let trimmed = line.trim_end();
        // A standalone ``` toggles a block. Inline ``` is handled below.
        if trimmed.trim() == "```" {
            in_block = !in_block;
            continue;
        }
        if in_block {
            spans.push(Span {
                text: line.to_owned(),
                mono: true,
                ..Default::default()
            });
            continue;
        }
        let mut quote = false;
        let mut content = line;
        if let Some(rest) = content.strip_prefix("> ") {
            quote = true;
            content = rest;
            spans.push(Span {
                text: "▎ ".to_owned(),
                quote: true,
                ..Default::default()
            });
        }
        let indent = content.len() - content.trim_start().len();
        let body = &content[indent..];
        let bullet = ["* ", "- ", "• ", "◦ "]
            .into_iter()
            .find_map(|marker| body.strip_prefix(marker));
        if let Some(rest) = bullet {
            spans.push(Span {
                text: format!("{}•  ", &content[..indent]),
                quote,
                ..Default::default()
            });
            content = rest;
        }
        for mut span in inline(content) {
            span.quote = quote;
            if span.mono {
                spans.push(span);
            } else {
                spans.extend(link_and_mention(span, mentions));
            }
        }
    }
    spans
}

#[derive(Clone, Copy)]
enum Inline {
    Text([bool; 3]),
    Code,
    Marker,
}

/// Bubbles omit the delimiters. Editors keep them at their original offsets.
fn inline(line: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    inline_runs(line, |range, kind| {
        let (mono, [bold, italic, strike]) = match kind {
            Inline::Marker => return,
            Inline::Code => (true, [false; 3]),
            Inline::Text(flags) => (false, flags),
        };
        spans.push(Span {
            text: line[range].to_owned(),
            bold,
            italic,
            strike,
            mono,
            ..Default::default()
        });
    });
    spans
}

/// Emit disjoint UTF-8 byte ranges in order, including the formatting marks.
fn inline_runs(line: &str, mut emit: impl FnMut(Range<usize>, Inline)) {
    let chars: Vec<char> = line.chars().collect();
    let literal = in_links(line);
    let last_closer = last_closers(&chars, &literal);
    let mut flags = [false; 3];
    let mut start = 0;
    let mut byte = 0;
    let mut i = 0;
    let triple = |at: usize| chars.get(at..at + 3) == Some(&['`'; 3]);
    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            let code = triple(i)
                .then(|| (i + 3..chars.len()).find(|&at| triple(at)))
                .flatten()
                .filter(|&end| end > i + 3)
                .map(|end| (end, 3))
                .or_else(|| {
                    (i + 1..chars.len())
                        .find(|&at| chars[at] == '`')
                        .filter(|&end| end > i + 1)
                        .map(|end| (end, 1))
                });
            if let Some((close, width)) = code {
                if start < byte {
                    emit(start..byte, Inline::Text(flags));
                }
                let body = byte + width;
                let end = body
                    + chars[i + width..close]
                        .iter()
                        .map(|c| c.len_utf8())
                        .sum::<usize>();
                emit(byte..body, Inline::Marker);
                emit(body..end, Inline::Code);
                emit(end..end + width, Inline::Marker);
                i = close + width;
                byte = end + width;
                start = byte;
                continue;
            }
        }
        if matches!(c, '*' | '_' | '~') && !literal[i] {
            let index = match c {
                '*' => 0,
                '_' => 1,
                _ => 2,
            };
            let toggle = if flags[index] {
                is_closer(&chars, i)
            } else {
                is_opener(&chars, i) && last_closer[index].is_some_and(|close| close > i)
            };
            if toggle {
                if start < byte {
                    emit(start..byte, Inline::Text(flags));
                }
                emit(byte..byte + 1, Inline::Marker);
                flags[index] = !flags[index];
                start = byte + 1;
            }
        }
        byte += c.len_utf8();
        i += 1;
    }
    if start < byte {
        emit(start..byte, Inline::Text(flags));
    }
}

impl Inline {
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

/// Style bits of a draft run: the native composer styles its text with them.
pub(crate) mod draft_flags {
    pub const BOLD: u8 = 1;
    pub const ITALIC: u8 = 2;
    pub const STRIKE: u8 = 4;
    pub const MONO: u8 = 8;
    /// A formatting mark: drawn dimmed, still part of the text.
    pub const MARKER: u8 = 16;
}

/// The styled UTF-8 byte ranges of a draft, in order and disjoint, from the
/// same rules `style_draft` gives the egui editor. Marks stay in the text.
pub(crate) fn draft_runs(text: &str) -> Vec<(Range<usize>, u8)> {
    use draft_flags::*;
    const MARKERS: [char; 4] = ['*', '_', '~', '`'];
    let mut runs = Vec::new();
    if !text.contains(MARKERS) {
        return runs;
    }
    let mut offset = 0;
    let mut block = false;
    for line in text.split('\n') {
        let mut push = |range: Range<usize>, kind: Inline| {
            let flags = match kind {
                Inline::Marker => MARKER,
                Inline::Code => MONO,
                Inline::Text([bold, italic, strike]) => {
                    u8::from(bold) * BOLD + u8::from(italic) * ITALIC + u8::from(strike) * STRIKE
                }
            };
            if flags != 0 {
                runs.push((offset + range.start..offset + range.end, flags));
            }
        };
        if line.trim() == "```" {
            block = !block;
            push(0..line.len(), Inline::Marker);
        } else if block {
            push(0..line.len(), Inline::Code);
        } else if line.contains(MARKERS) {
            inline_runs(line, &mut push);
        }
        offset += line.len() + 1;
    }
    runs
}

/// Walk the draft and its emoji sections together. Only split a section
/// when formatting changes within it. Cursor positions remain logical.
pub(crate) fn style_draft(job: &mut LayoutJob) {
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

/// Where `*`, `_` and `~` last close in the line, in that order. An opener
/// has a closer after it exactly when that one lies past it; searching ahead
/// from every opener took quadratic time on a long line of openers that never
/// close (#1177). Markers inside a web address (`literal`) close nothing.
fn last_closers(chars: &[char], literal: &[bool]) -> [Option<usize>; 3] {
    ['*', '_', '~'].map(|marker| {
        (0..chars.len()).rfind(|&j| chars[j] == marker && !literal[j] && is_closer(chars, j))
    })
}

/// Which characters of `line` belong to a web address, so the markers in
/// `https://example.com/test~~/token~/` stay part of it (#810). Only words
/// holding a marker are looked at, each from its first letter or digit and
/// from its `http`, so a long line stays linear.
fn in_links(line: &str) -> Vec<bool> {
    let mut literal = Vec::with_capacity(line.len());
    let mut word_start = None;
    let mark = |literal: &mut Vec<bool>, start: usize, end: usize| {
        let word = &line[start..end];
        literal.extend(std::iter::repeat_n(false, word.chars().count()));
        if !word.contains(['*', '_', '~']) {
            return;
        }
        let first = word.find(|c: char| c.is_ascii_alphanumeric());
        let http = word.to_ascii_lowercase().find("http");
        let base = literal.len() - word.chars().count();
        // A scan of this word, its two candidates coming in order.
        let mut scan = LinkScan::default();
        let mut covered = 0;
        for offset in [first, http].into_iter().flatten() {
            if offset < covered {
                continue;
            }
            let before = word[..offset].chars().next_back();
            if before.is_some_and(char::is_alphanumeric) {
                continue;
            }
            if let Some((end, _)) = scan.link_at(word, offset) {
                let from = base + word[..offset].chars().count();
                let to = base + word[..end].chars().count();
                literal[from..to].fill(true);
                covered = end;
            }
        }
    };
    for (at, c) in line.char_indices() {
        if c.is_whitespace() {
            if let Some(start) = word_start.take() {
                mark(&mut literal, start, at);
            }
            literal.push(false);
        } else if word_start.is_none() {
            word_start = Some(at);
        }
    }
    if let Some(start) = word_start {
        mark(&mut literal, start, line.len());
    }
    literal
}

fn is_opener(chars: &[char], i: usize) -> bool {
    let before_ok = i == 0 || !chars[i - 1].is_alphanumeric();
    let after_ok = chars
        .get(i + 1)
        .is_some_and(|next| !next.is_whitespace() && *next != chars[i]);
    before_ok && after_ok
}

fn is_closer(chars: &[char], i: usize) -> bool {
    let before_ok = i > 0 && !chars[i - 1].is_whitespace() && chars[i - 1] != chars[i];
    let after_ok = chars.get(i + 1).is_none_or(|next| !next.is_alphanumeric());
    before_ok && after_ok
}

/// Splits a plain span around web addresses and mentions.
fn link_and_mention(span: Span, mentions: &[Mention]) -> Vec<Span> {
    let mut out = Vec::new();
    let text = span.text.as_str();
    let mut plain_start = 0;
    let mut i = 0;
    let bytes = text.as_bytes();
    let mut scan = LinkScan::default();
    // A number's run is probed once. A probe that finds no number in it has
    // said so for each of its later digits too: they end where it ended, with
    // fewer digits, or with the same character after them that made it no
    // number. An oversized number that ends in `@` is not stepped over, since
    // the mail address in it is looked for from each of its digits.
    let mut number_read_until = 0;
    while i < text.len() {
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let at_boundary = i == 0
            || !text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        if at_boundary {
            if bytes[i].is_ascii_digit() || matches!(bytes[i], b'+' | b'(') {
                // A date is stepped over, wherever in a number's run it starts.
                if let Some(end) = date_end(text, i) {
                    i = end;
                    continue;
                }
                if i >= number_read_until {
                    let (end, digits, valid) = phone_at(text, i);
                    if valid {
                        push_plain(&mut out, &span, &text[plain_start..i]);
                        out.push(Span {
                            text: text[i..end].to_owned(),
                            link: Some(format!("tel:{digits}")),
                            bold: span.bold,
                            italic: span.italic,
                            strike: span.strike,
                            quote: span.quote,
                            ..Default::default()
                        });
                        plain_start = end;
                        i = end;
                        continue;
                    }
                    // A run of brackets and dashes with no number in it is
                    // stepped over: reading it again from each bracket would cost
                    // the rest of the line.
                    if digits.is_empty() {
                        i = end.max(i + 1);
                        continue;
                    }
                    // Don't retry a suffix of an oversized number as a new link.
                    // Let the email parser inspect the whole token when it ends in @.
                    if digits.len() > 15 && !text[end..].starts_with('@') {
                        i = end;
                        continue;
                    }
                    // Not a number: its run is not probed again.
                    number_read_until = end;
                    // The brackets and spaces before its digits would each read
                    // the same number again, and none of them starts a link.
                    if bytes[i] == b'('
                        && end > i
                        && let Some(digits_at) = text[i + 1..end]
                            .bytes()
                            .position(|byte| byte.is_ascii_digit())
                    {
                        i += 1 + digits_at;
                        continue;
                    }
                }
            }
            if bytes[i] == b'@'
                && let Some((end, mention)) = mention_at(text, i, mentions)
            {
                push_plain(&mut out, &span, &text[plain_start..i]);
                out.push(Span {
                    text: format!("@{}", mention.name),
                    mention: true,
                    quote: span.quote,
                    ..Default::default()
                });
                plain_start = end;
                i = end;
                continue;
            }
            // Links start with a letter or digit. Skip punctuation runs.
            if bytes[i].is_ascii_alphanumeric()
                && let Some((end, url)) = scan.link_at(text, i)
            {
                push_plain(&mut out, &span, &text[plain_start..i]);
                out.push(Span {
                    text: text[i..end].to_owned(),
                    link: Some(url),
                    bold: span.bold,
                    italic: span.italic,
                    strike: span.strike,
                    quote: span.quote,
                    ..Default::default()
                });
                plain_start = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    push_plain(&mut out, &span, &text[plain_start..]);
    out
}

/// Where an ISO date that starts at `at` ends, as `2026-10-01` or
/// `(2026-10-01)`: the token after it may be a time or a separate phone
/// number.
fn date_end(text: &str, at: usize) -> Option<usize> {
    let date_at = at + usize::from(text[at..].starts_with('('));
    let date = text.as_bytes().get(date_at..date_at + 10)?;
    (date[4] == b'-'
        && date[7] == b'-'
        && date[..4].iter().all(u8::is_ascii_digit)
        && date[5..7].iter().all(u8::is_ascii_digit)
        && date[8..].iter().all(u8::is_ascii_digit))
    .then_some(date_at + 10)
}

/// Finds a phone candidate with optional spaces, hyphens, and parentheses.
/// Dots are excluded so formatted tax IDs such as XXX.XXX.XXX-XX stay plain.
/// The validity flag lets the caller skip an oversized number as one token.
/// Without digits the end is where the run of brackets, dashes and spaces
/// from `at` ends, so the caller can step over it instead of reading it
/// again from each bracket in it.
fn phone_at(text: &str, at: usize) -> (usize, String, bool) {
    if let Some(end) = date_end(text, at) {
        return (end, String::new(), false);
    }
    let mut end = at;
    let mut digits = String::new();
    for (offset, c) in text[at..].char_indices() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if matches!(c, '+' | ' ' | '-' | '(' | ')') {
            if c == '+' && offset != 0 {
                break;
            }
        } else {
            break;
        }
        end = at + offset + c.len_utf8();
    }
    let run_end = end;
    tally(end - at);
    while end > at && text[..end].ends_with([' ', '-', '(']) {
        end -= text[..end].chars().next_back().map_or(0, char::len_utf8);
    }
    let following = text[end..].chars().next();
    let valid = digits.len() >= 7
        && digits.len() <= 15
        && following.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '@');
    (
        if digits.is_empty() { run_end } else { end },
        if text[at..].starts_with('+') {
            format!("+{digits}")
        } else {
            digits
        },
        valid,
    )
}

fn push_plain(out: &mut Vec<Span>, template: &Span, text: &str) {
    if !text.is_empty() {
        out.push(Span {
            text: text.to_owned(),
            link: None,
            mention: false,
            ..template.clone()
        });
    }
}

fn mention_at<'m>(text: &str, at: usize, mentions: &'m [Mention]) -> Option<(usize, &'m Mention)> {
    if let Some(end) = crate::mentions::everyone_token_end(text, at)
        && let Some(mention) = mentions
            .iter()
            .find(|mention| mention.user == crate::mentions::ALL_USER)
    {
        return Some((end, mention));
    }
    let rest = &text[at + 1..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    tally(digits.len());
    if digits.len() < 5 {
        return None;
    }
    let mention = mentions.iter().find(|mention| mention.user == digits)?;
    Some((at + 1 + digits.len(), mention))
}

/// What [`link_and_mention`] has read of the text so far. Its candidates
/// come in order, and what one has read holds for those after it, so a long
/// token is read once rather than again from each of its letters (#1177).
#[derive(Default)]
struct LinkScan {
    tokens: Tokens,
    /// The last search for `@`, and for `/`: where it started and what it
    /// found from there on.
    at_sign: Option<(usize, Option<usize>)>,
    slash: Option<(usize, Option<usize>)>,
    /// Whether the address after a `@` is a host, asked once for the `@`,
    /// the token's end and the answer.
    host: Option<(usize, usize, bool)>,
    /// Where the address after a `@` ceases to be a host's characters,
    /// asked once for the `@`.
    host_stop: Option<(usize, usize)>,
    /// Whether the name before a port is a host, asked once for the `@`:
    /// every candidate that runs past the port has the same name.
    host_name: Option<(usize, usize, bool)>,
    /// Nothing that starts before this position is a host.
    not_a_host_before: usize,
}

impl LinkScan {
    /// A mail address or a site at `at`, a letter or digit, as a scan from
    /// `at` alone would read it.
    fn link_at(&mut self, text: &str, at: usize) -> Option<(usize, String)> {
        let end = self.tokens.stripped_end(text, at);
        let token = &text[at..end];
        if token.len() < 4 {
            return None;
        }
        let starts = |scheme: &str| {
            token
                .get(..scheme.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
        };
        if starts("http://") || starts("https://") {
            return (token.len() > 8).then(|| (end, token.to_owned()));
        }
        if starts("www.") {
            return Some((end, format!("https://{token}")));
        }
        if starts("mailto:") {
            return Some((end, token.to_owned()));
        }
        // A mail address: its user is what stands before the first `@` of
        // the token, and cannot contain a `/`.
        let at_sign = next_byte(text, at, b'@', &mut self.at_sign).filter(|at_sign| *at_sign < end);
        let slash = next_byte(text, at, b'/', &mut self.slash);
        if let Some(at_sign) = at_sign
            && slash.is_none_or(|slash| slash > at_sign)
            && self.host_is(text, at_sign + 1, end)
        {
            return Some((end, format!("mailto:{token}")));
        }
        // A host without its scheme, up to a `/`.
        if at >= self.not_a_host_before {
            let host_end = slash.filter(|slash| *slash < end).unwrap_or(end);
            match host_from(text, at, host_end) {
                Ok(()) => return Some((end, format!("https://{token}"))),
                Err(until) => self.not_a_host_before = self.not_a_host_before.max(until),
            }
        }
        None
    }

    /// Whether `text[from..end]` is a host, asked once for each `@`: every
    /// candidate before the same `@` has the same address after it. Where
    /// that address ceases to be a host's characters is asked once for the
    /// `@` too, whatever end each candidate's token has: candidates inside
    /// one another's brackets end at different places, and one with such a
    /// character in it is answered without being read. Where that character
    /// is the colon of a port, the name before it is judged once for the `@`.
    fn host_is(&mut self, text: &str, from: usize, end: usize) -> bool {
        if let Some((asked_from, asked_end, is_host)) = self.host
            && asked_from == from
            && asked_end == end
        {
            return is_host;
        }
        let stop = match self.host_stop {
            Some((asked_from, stop)) if asked_from == from => stop,
            _ => {
                let stop = host_stops_at(text, from);
                self.host_stop = Some((from, stop));
                stop
            }
        };
        let is_host = if stop < end {
            // A character that is not a host's ends the address there. The
            // colon of a port ends only the name, which may still be a host.
            text.as_bytes()[stop] == b':' && self.host_name_is(text, from, stop)
        } else {
            host_from(text, from, end).is_ok()
        };
        self.host = Some((from, end, is_host));
        is_host
    }

    /// Whether `text[from..colon]`, a name that ends at its port, is a host,
    /// asked once for the `@` it follows: every candidate that runs past the
    /// port has the same name, and reading it again for each of them is what
    /// the candidates inside one another's brackets used to do.
    fn host_name_is(&mut self, text: &str, from: usize, colon: usize) -> bool {
        if let Some((asked_from, asked_colon, is_host)) = self.host_name
            && asked_from == from
            && asked_colon == colon
        {
            return is_host;
        }
        let is_host = host_from(text, from, colon).is_ok();
        self.host_name = Some((from, colon, is_host));
        is_host
    }
}

/// The next `byte` at or after `at`. `last` is where the search before this
/// one started and what it found, which still holds from there on.
fn next_byte(
    text: &str,
    at: usize,
    byte: u8,
    last: &mut Option<(usize, Option<usize>)>,
) -> Option<usize> {
    if last.is_none_or(|(from, found)| at < from || found.is_some_and(|found| found < at)) {
        let found = text.as_bytes()[at..]
            .iter()
            .position(|found| *found == byte)
            .map(|found| found + at);
        tally(found.unwrap_or(text.len()) - at);
        *last = Some((at, found));
    }
    last.as_ref().and_then(|(_, found)| *found)
}

/// Whether `text[start..end]` is a host, as [`is_domain`] says of it. When
/// it is not, the error is a position up to which nothing that starts
/// earlier is a host either: everything the scan found wrong comes before
/// it, and is wrong for a host that starts earlier too, so the candidates in
/// between need not be read (#1177). That holds when `start` is a letter or
/// a digit.
fn host_from(text: &str, start: usize, end: usize) -> Result<(), usize> {
    let bytes = text.as_bytes();
    if start == end {
        return Err(start + 1);
    }
    // The name ends at a port, where `is_domain` cuts the host. The colon is
    // looked for among the name's own characters, not ahead of them: looked
    // for first, every candidate read to the end of its token before the
    // first character that is not a host's turned it away (#1177).
    let mut at = start;
    while at < end {
        match bytes[at] {
            b':' => break,
            // The label that ends here may not end with `-`, and the next
            // one may not be empty or start with one.
            b'.' => {
                if at + 1 < end && matches!(bytes[at + 1], b'.' | b'-') {
                    tally(at + 2 - start);
                    return Err(at + 2);
                }
                if at > start && bytes[at - 1] == b'-' {
                    tally(at + 1 - start);
                    return Err(at + 1);
                }
            }
            b'-' if at == start => {
                tally(1);
                return Err(start + 1);
            }
            byte if byte.is_ascii_alphanumeric() || byte == b'-' => {}
            _ => {
                tally(at + 1 - start);
                return Err(at + 1);
            }
        }
        at += 1;
    }
    let name = at;
    // Read once here and again by `is_domain`.
    tally(2 * (name - start));
    // `is_domain` cuts a host at its port: the name alone is the same
    // question, without reading what follows the port.
    if is_domain(&text[start..name]) {
        Ok(())
    } else if bytes[start].is_ascii_alphanumeric() {
        Err(name)
    } else {
        Err(start + 1)
    }
}

/// The first character at or after `from` that is not a host's, where an
/// address that starts there ceases to be a host's characters, or the end
/// of the text.
fn host_stops_at(text: &str, from: usize) -> usize {
    let stop = text.as_bytes()[from..]
        .iter()
        .position(|byte| !(byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.')))
        .map_or(text.len(), |stop| from + stop);
    tally(stop - from);
    stop
}

/// The token of the last candidate: from where to where it was read, and
/// where the token starting at each byte of it ends, which differs inside
/// its brackets.
#[derive(Default)]
struct Tokens {
    from: usize,
    end: usize,
    read: bool,
    /// `None` while no bracket closes inside the range: then every token in
    /// it ends where the range does.
    ends: Option<Vec<u32>>,
    /// Each end a token in the range can have, in order, and the same
    /// without the punctuation that closes a sentence.
    stripped: Vec<(usize, usize)>,
    closers: Vec<usize>,
}

impl Tokens {
    /// Where the token starting at `at` ends, without its closing punctuation.
    fn stripped_end(&mut self, text: &str, at: usize) -> usize {
        if !self.read || at < self.from || at >= self.end {
            self.read_token(text, at);
        }
        let end = match &self.ends {
            Some(ends) => ends[at - self.from] as usize,
            None => self.end,
        };
        let found = self
            .stripped
            .binary_search_by_key(&end, |&(raw, _)| raw)
            .expect("each end of the range is listed");
        self.stripped[found].1
    }

    /// Reads the token from `at` to its end, as a scan from `at` alone
    /// would, and notes where the tokens starting inside it end.
    fn read_token(&mut self, text: &str, at: usize) {
        // Brackets opened inside the address belong to it, as in
        // `https://en.wikipedia.org/wiki/Rust_(programming_language)`; a closing
        // one without its opener closes the text around it: `(see example.com)`.
        let (mut parens, mut squares) = (0usize, 0usize);
        self.closers.clear();
        let mut end = text.len();
        for (offset, c) in text[at..].char_indices() {
            let depth = match c {
                '(' | ')' => &mut parens,
                '[' | ']' => &mut squares,
                _ => {
                    if c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '{' | '}') {
                        end = at + offset;
                        break;
                    }
                    continue;
                }
            };
            if matches!(c, '(' | '[') {
                *depth += 1;
            } else if *depth > 0 {
                *depth -= 1;
                self.closers.push(at + offset);
            } else {
                end = at + offset;
                break;
            }
        }
        tally(end - at);
        self.from = at;
        self.end = end;
        self.read = true;
        if self.closers.is_empty() {
            self.ends = None;
        } else {
            // A token starting inside a pair of brackets ends at the bracket
            // that closes it, each kind of bracket counted as the scan above
            // counts it.
            let ends = self.ends.get_or_insert_with(Vec::new);
            ends.clear();
            ends.resize(end - at, end as u32);
            for (open, close) in [(b'(', b')'), (b'[', b']')] {
                let (mut enclosing, mut outer) = (end, Vec::new());
                for position in (at..end).rev() {
                    match text.as_bytes()[position] {
                        byte if byte == close => {
                            outer.push(enclosing);
                            enclosing = position;
                        }
                        byte if byte == open => enclosing = outer.pop().unwrap_or(enclosing),
                        _ => {}
                    }
                    ends[position - at] = ends[position - at].min(enclosing as u32);
                }
                tally(end - at);
            }
        }
        self.stripped.clear();
        for raw in self.closers.iter().copied().chain([end]) {
            let mut stripped = raw;
            while stripped > at
                && matches!(
                    text.as_bytes()[stripped - 1],
                    b'.' | b',' | b';' | b':' | b'!' | b'?' | b'*' | b'_' | b'~'
                )
            {
                stripped -= 1;
            }
            self.stripped.push((raw, stripped));
            tally(raw - stripped);
        }
    }
}

/// Whether a token is a hostname without a scheme.
fn is_domain(host: &str) -> bool {
    let host = host.split_once(':').map_or(host, |(name, _)| name);
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty()) {
        return false;
    }
    if !labels.iter().all(|label| {
        label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    }) {
        return false;
    }
    let tld = labels[labels.len() - 1].to_ascii_lowercase();
    if !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    match tld.len() {
        0..=1 => false,
        2 => !matches!(
            tld.as_str(),
            "js" | "rs"
                | "py"
                | "ts"
                | "md"
                | "sh"
                | "go"
                | "rb"
                | "cs"
                | "cc"
                | "hs"
                | "ml"
                | "so"
        ),
        _ => KNOWN_TLDS.contains(&tld.as_str()),
    }
}

const KNOWN_TLDS: &[&str] = &[
    "com",
    "net",
    "org",
    "edu",
    "gov",
    "mil",
    "int",
    "info",
    "biz",
    "name",
    "pro",
    "app",
    "dev",
    "io",
    "ai",
    "xyz",
    "site",
    "online",
    "tech",
    "cloud",
    "page",
    "shop",
    "store",
    "blog",
    "news",
    "berlin",
    "rocks",
    "world",
    "live",
    "life",
    "media",
    "email",
    "digital",
    "design",
    "studio",
    "agency",
    "club",
    "social",
    "space",
    "wiki",
    "zone",
    "today",
    "art",
    "fun",
    "one",
    "top",
    "link",
    "lol",
    "eu",
    "asia",
    "travel",
    "museum",
    "coop",
    "jobs",
    "mobi",
    "tel",
    "aero",
    "photos",
    "pics",
    "video",
    "music",
    "games",
    "team",
    "run",
    "ninja",
    "guru",
    "expert",
    "chat",
    "codes",
    "cool",
    "events",
    "health",
    "house",
    "land",
    "law",
    "money",
    "network",
    "party",
    "pub",
    "rest",
    "school",
    "science",
    "software",
    "solutions",
    "systems",
    "tools",
    "toys",
    "works",
    "academy",
    "bar",
    "beer",
    "bio",
    "cafe",
    "camp",
    "care",
    "center",
    "city",
    "coffee",
    "company",
    "fit",
    "fitness",
    "gallery",
    "group",
    "help",
    "host",
    "kitchen",
    "love",
    "market",
    "pizza",
    "press",
    "recipes",
    "review",
    "sale",
    "style",
    "tips",
    "vision",
    "watch",
    "wine",
    "yoga",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str) -> LayoutJob {
        let format = TextFormat::simple(theme::regular(14.0), Color32::WHITE);
        let (mut job, _) = emoji::editor_job(text, &format);
        style_draft(&mut job);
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

    fn kinds(text: &str) -> Vec<(String, bool, bool, bool, bool)> {
        parse(text, &[])
            .into_iter()
            .map(|span| (span.text, span.bold, span.italic, span.strike, span.mono))
            .collect()
    }

    #[test]
    fn inline_markers_pair_up() {
        assert_eq!(
            kinds("a *bold* and _it_ and ~no~ and `code`"),
            vec![
                ("a ".into(), false, false, false, false),
                ("bold".into(), true, false, false, false),
                (" and ".into(), false, false, false, false),
                ("it".into(), false, true, false, false),
                (" and ".into(), false, false, false, false),
                ("no".into(), false, false, true, false),
                (" and ".into(), false, false, false, false),
                ("code".into(), false, false, false, true),
            ]
        );
    }

    #[test]
    fn the_last_closer_answers_what_a_search_ahead_did() {
        // The search each opener used to run, to check the shortcut against.
        fn closer_after(chars: &[char], from: usize, marker: char) -> bool {
            (from..chars.len()).any(|j| chars[j] == marker && is_closer(chars, j))
        }
        let alphabet = ['*', '_', '~', 'a', ' ', '1', '.'];
        let mut seed = 12_345_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize
        };
        for _ in 0..3000 {
            let len = next() % 14;
            let line: Vec<char> = (0..len)
                .map(|_| alphabet[next() % alphabet.len()])
                .collect();
            let last = last_closers(&line, &vec![false; line.len()]);
            for (index, marker) in ['*', '_', '~'].into_iter().enumerate() {
                for i in 0..line.len() {
                    assert_eq!(
                        last[index].is_some_and(|close| close > i),
                        closer_after(&line, i + 1, marker),
                        "{line:?} at {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_long_line_of_openers_that_never_close_parses_quickly() {
        // 270,000 characters: searching ahead from each opener checked about
        // 10^10 of them, so this took minutes; it now takes milliseconds.
        let line = "*a _a ~a ".repeat(30_000);
        let started = std::time::Instant::now();
        assert_eq!(plain(&line, &[]), line);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn stray_markers_stay_literal() {
        assert_eq!(plain("2 * 3 = 6", &[]), "2 * 3 = 6");
        assert_eq!(plain("snake_case_name", &[]), "snake_case_name");
        assert_eq!(plain("*unclosed", &[]), "*unclosed");
        assert_eq!(plain("* Guestlist", &[]), "•  Guestlist");
    }

    #[test]
    fn markers_inside_addresses_stay_in_them() {
        let url = "https://example.com/test~~/token~/example";
        assert_eq!(links(&format!("see {url} now")), vec![url]);
        assert_eq!(plain(url, &[]), url);
        assert_eq!(
            links("example.com/_a/b_ and www.x.org/*c*/d"),
            vec!["https://example.com/_a/b", "https://www.x.org/*c*/d"]
        );
        // Markup around an address still applies, and one inside it closes nothing.
        assert_eq!(
            kinds("~https://a.com/x~y~ gone~"),
            vec![
                ("https://a.com/x~y".into(), false, false, true, false),
                (" gone~".into(), false, false, false, false),
            ]
        );
        assert_eq!(
            kinds("~x https://a.com/a~/b"),
            vec![
                ("~x ".into(), false, false, false, false),
                ("https://a.com/a~/b".into(), false, false, false, false),
            ]
        );
    }

    #[test]
    fn blocks_and_lists() {
        let spans = parse("> quoted\n- one\n```\nlet x = 1;\n```", &[]);
        assert_eq!(spans[0].text, "▎ ");
        assert!(spans[0].quote);
        assert_eq!(spans[1].text, "quoted");
        assert!(spans.iter().any(|span| span.text == "•  "));
        assert!(
            spans
                .iter()
                .any(|span| span.mono && span.text == "let x = 1;")
        );
    }

    #[test]
    fn greater_than_without_a_space_stays_literal() {
        for text in [">.<", ">", ">quoted", ">= 3", ">\ttext", "hello\n>.<"] {
            assert_eq!(plain(text, &[]), text);
            assert!(parse(text, &[]).iter().all(|span| !span.quote));
        }
    }

    #[test]
    fn a_quote_requires_a_greater_than_and_space_at_line_start() {
        let spans = parse("> *quoted*\n> >.<\n> ", &[]);
        assert_eq!(plain("> *quoted*\n> >.<\n> ", &[]), "▎ quoted\n▎ >.<\n▎ ");
        assert!(
            spans
                .iter()
                .any(|span| span.quote && span.bold && span.text == "quoted")
        );
        assert!(spans.iter().any(|span| span.quote && span.text == ">.<"));
        for text in ["text > quoted", " > quoted"] {
            assert_eq!(plain(text, &[]), text);
            assert!(parse(text, &[]).iter().all(|span| !span.quote));
        }
    }

    #[test]
    fn addresses_are_found_with_and_without_a_scheme() {
        let links = |text: &str| -> Vec<String> {
            parse(text, &[])
                .into_iter()
                .filter_map(|span| span.link)
                .collect()
        };
        assert_eq!(links("see https://a.b/c?d=1."), vec!["https://a.b/c?d=1"]);
        assert_eq!(
            links("go to spotifast.rocks!"),
            vec!["https://spotifast.rocks"]
        );
        assert_eq!(
            links("mail hello@section8berlin.com or dm"),
            vec!["mailto:hello@section8berlin.com"]
        );
        assert_eq!(
            links("(www.rust-lang.org)"),
            vec!["https://www.rust-lang.org"]
        );
        assert!(links("version 0.3.0 of main.rs and e.g. this").is_empty());
        assert!(links("abchttp://x").is_empty());
    }

    #[test]
    fn addresses_keep_the_brackets_they_open() {
        let links = |text: &str| -> Vec<String> {
            parse(text, &[])
                .into_iter()
                .filter_map(|span| span.link)
                .collect()
        };
        assert_eq!(
            links("https://example.com/testing(testing)"),
            vec!["https://example.com/testing(testing)"]
        );
        assert_eq!(
            links("read https://en.wikipedia.org/wiki/Foo_(bar)."),
            vec!["https://en.wikipedia.org/wiki/Foo_(bar)"]
        );
        assert_eq!(
            links("(see https://en.wikipedia.org/wiki/Foo_(bar))"),
            vec!["https://en.wikipedia.org/wiki/Foo_(bar)"]
        );
        assert_eq!(
            links("(see https://example.com)"),
            vec!["https://example.com"]
        );
        assert_eq!(
            links("[https://example.com/a[1]]"),
            vec!["https://example.com/a[1]"]
        );
        assert_eq!(
            links("example.com/a(b)c, then"),
            vec!["https://example.com/a(b)c"]
        );
        let spans = parse("(see https://example.com)", &[]);
        assert_eq!(spans.last().map(|span| span.text.as_str()), Some(")"));
    }

    #[test]
    fn phone_numbers_become_links_without_linking_tax_ids() {
        let links = |text: &str| -> Vec<String> {
            parse(text, &[])
                .into_iter()
                .filter_map(|span| span.link)
                .collect()
        };
        assert_eq!(
            links("CPF 000.000.000-00; call 000 0000-0000 or +00 (00) 00000-0000."),
            vec!["tel:00000000000", "tel:+0000000000000"]
        );
        assert_eq!(links("Call (212) 555-1212"), vec!["tel:2125551212"]);
        assert_eq!(
            parse("Call (212) 555-1212", &[])
                .into_iter()
                .find(|span| span.link.is_some())
                .unwrap()
                .text,
            "(212) 555-1212"
        );
        assert_eq!(links("Call +1 (212) 555-1212"), vec!["tel:+12125551212"]);
        let spans = parse("Call +1 (212) 555-1212", &[]);
        assert_eq!(
            spans.iter().find(|span| span.link.is_some()).unwrap().text,
            "+1 (212) 555-1212"
        );
        assert!(links("Date 2026-10-01").is_empty());
        assert!(links("Date (2026-10-01)").is_empty());
        assert!(links("Date 2026-10-01 12:30").is_empty());
        assert_eq!(links("Date 2026-10-01 1234567"), vec!["tel:1234567"]);
        assert!(links("Reference 12345678-90123456").is_empty());
        assert_eq!(
            links("1234567@example.com"),
            vec!["mailto:1234567@example.com"]
        );
        assert_eq!(
            links("1234567890123456@example.com"),
            vec!["mailto:1234567890123456@example.com"]
        );
        assert!(links("id 000000; long id 0000000000000000").is_empty());
        assert!(links("abc00000000000").is_empty());
    }

    #[test]
    fn mentions_become_names() {
        let mentions = [Mention {
            user: "174057861464188".into(),
            name: "+49 176 31141665".into(),
        }];
        let spans = parse("20:00 @174057861464188 (no pronouns)", &mentions);
        let mention = spans.iter().find(|span| span.mention).expect("mention");
        assert_eq!(mention.text, "@+49 176 31141665");
        assert_eq!(
            plain("hi @174057861464188", &mentions),
            "hi @+49 176 31141665"
        );
        assert_eq!(plain("hi @123", &mentions), "hi @123");
    }

    #[test]
    fn everyone_is_highlighted_only_with_its_mention() {
        let everyone = [Mention {
            user: "all".into(),
            name: "all".into(),
        }];
        let spans = parse("heading over @all tonight", &everyone);
        let mention = spans.iter().find(|span| span.mention).expect("mention");
        assert_eq!(mention.text, "@all");
        assert!(
            parse("heading over @all tonight", &[])
                .iter()
                .all(|span| !span.mention)
        );
        assert!(
            parse("mail@all.com and @alligator", &everyone)
                .iter()
                .all(|span| !span.mention)
        );
        assert_eq!(plain("ping @all", &everyone), "ping @all");
    }

    /// The links in `text`: where each starts and ends, and where it goes.
    fn links_in(text: &str) -> Vec<(usize, usize, String)> {
        let mut at = 0;
        parse(text, &[])
            .into_iter()
            .filter_map(|span| {
                let found = span.link.map(|target| (at, at + span.text.len(), target));
                at += span.text.len();
                found
            })
            .collect()
    }

    /// A mail address or a site at `at`, read from `at` alone.
    fn address_at(text: &str, at: usize) -> Option<(usize, String)> {
        let rest = &text[at..];
        let (mut parens, mut squares) = (0usize, 0usize);
        let token_end = rest
            .find(|c: char| {
                let depth = match c {
                    '(' | ')' => &mut parens,
                    '[' | ']' => &mut squares,
                    _ => {
                        return c.is_whitespace()
                            || matches!(c, '<' | '>' | '"' | '\'' | '{' | '}');
                    }
                };
                if matches!(c, '(' | '[') {
                    *depth += 1;
                    false
                } else if *depth > 0 {
                    *depth -= 1;
                    false
                } else {
                    true
                }
            })
            .unwrap_or(rest.len());
        let mut token = &rest[..token_end];
        while let Some(stripped) = token.strip_suffix(['.', ',', ';', ':', '!', '?', '*', '_', '~'])
        {
            token = stripped;
        }
        if token.len() < 4 {
            return None;
        }
        let lower = token.to_ascii_lowercase();
        let end = at + token.len();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return (token.len() > 8).then(|| (end, token.to_owned()));
        }
        if lower.starts_with("www.") {
            return Some((end, format!("https://{token}")));
        }
        if lower.starts_with("mailto:") {
            return Some((end, token.to_owned()));
        }
        if let Some((user, host)) = token.split_once('@')
            && !user.is_empty()
            && !user.contains('/')
            && is_domain(host)
        {
            return Some((end, format!("mailto:{token}")));
        }
        let (host, _) = token.split_once('/').unwrap_or((token, ""));
        is_domain(host).then(|| (end, format!("https://{token}")))
    }

    /// The links of a scan that reads the whole token from every candidate
    /// it stops at, which is how `link_and_mention` read a span before
    /// #1177.
    fn links_read_from_every_candidate(text: &str) -> Vec<(usize, usize, String)> {
        let bytes = text.as_bytes();
        let mut found = Vec::new();
        let mut i = 0;
        while i < text.len() {
            if !text.is_char_boundary(i) {
                i += 1;
                continue;
            }
            let at_boundary = i == 0
                || !text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric());
            if at_boundary {
                if bytes[i].is_ascii_digit() || matches!(bytes[i], b'+' | b'(') {
                    if let Some(end) = date_end(text, i) {
                        i = end;
                        continue;
                    }
                    let (end, digits, valid) = phone_at(text, i);
                    // Without digits the scan had nothing to say about `i`.
                    if !digits.is_empty() {
                        if valid {
                            found.push((i, end, format!("tel:{digits}")));
                            i = end;
                            continue;
                        }
                        if digits.len() > 15 && !text[end..].starts_with('@') {
                            i = end;
                            continue;
                        }
                    }
                }
                if bytes[i].is_ascii_alphanumeric()
                    && let Some((end, url)) = address_at(text, i)
                {
                    found.push((i, end, url));
                    i = end;
                    continue;
                }
            }
            i += 1;
        }
        found
    }

    /// Text made of the characters the scanner decides by, from a seed, so
    /// that a failure repeats.
    fn decided_text(seed: u64, length: usize) -> String {
        let marks = "ab1é.-@/:()[]<>\"{} ,;!?htpswmoc";
        let marks: Vec<char> = marks.chars().collect();
        let mut state = seed;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as usize
        };
        (0..length).map(|_| marks[next() % marks.len()]).collect()
    }

    /// #1177: the scanner reads a long token once, and finds what a scan
    /// from every candidate found: the same links, in the same places.
    #[test]
    fn links_are_what_a_scan_from_every_candidate_finds() {
        let mut texts: Vec<String> = [
            "see https://a.b/c?d=1.",
            "go to spotifast.rocks!",
            "mail hello@section8berlin.com or dm",
            "(www.rust-lang.org)",
            "version 0.3.0 of main.rs and e.g. this",
            "abchttp://x",
            "https://example.com/testing(testing)",
            "read https://en.wikipedia.org/wiki/Foo_(bar).",
            "(see https://en.wikipedia.org/wiki/Foo_(bar))",
            "(see https://example.com)",
            "[https://example.com/a[1]]",
            "example.com/a(b)c, then",
            "CPF 000.000.000-00; call 000 0000-0000 or +00 (00) 00000-0000.",
            "Call (212) 555-1212",
            "Call +1 (212) 555-1212",
            "Date 2026-10-01",
            "Date (2026-10-01)",
            "Date 2026-10-01 12:30",
            "Date 2026-10-01 1234567",
            "Reference 12345678-90123456",
            "1234567@example.com",
            "1234567890123456@example.com",
            "id 000000; long id 0000000000000000",
            "abc00000000000",
            "HTTP://EXAMPLE.COM",
            "Https://x.y",
            "http://x",
            "www.x",
            "mailto:a@b.co",
            "a.b:8080/x",
            "a-.b.com",
            "a.-b.com",
            "a..b.com",
            "-a.b.com",
            "a_b.com",
            "a(b.c)d",
            "a[b.c]d",
            "a(b.c",
            "a((b.c))",
            "a([b.c)]",
            "see(https://x.com/a)",
            "12345678901234567890@b.com",
            "( ( 5551234x",
            "((",
            "a)b.com",
            "x.com)",
            "x.com.",
            "x.com/.",
            "a@b.com.",
            "a@b.com/x",
            "a/b.com",
            "ab.cd)e.fg",
            "ab.cd-.e)f",
            "a(a(a(x)y)y)y)y)",
            "a([a)]a)",
            "aa.bb:cc.dd)e.fg",
            "x_y@a.b",
            "x.y@z@w.com",
            "a@-b.com",
            "a@.b.com",
            "a@b.c:80",
            "see.https://x.com",
            "cp1-c.pb",
            "a-b.com",
            "x-y.z-w.com/p-q",
            "a@b-c.com",
            "a.b-c",
            "ab-.cd.com",
        ]
        .iter()
        .map(|text| (*text).to_owned())
        .collect();
        for unit in [
            "a.a",
            "a_a.",
            "a@b.",
            "( ",
            "- ",
            "a(a",
            "a(a)",
            "a.a)",
            "a-",
            "https://",
            "a(.....",
            "(a.b.c)",
            "x@aa.bb(",
            "12 34 ",
            "( 5551234x ",
            "a)b",
            "a[",
            "]{",
            "a,.",
            "mail:",
            "wa.me/",
            "a@b.c:80",
            "ab.cd-.e)f",
            "a([a)]",
            "a.a.aaaa",
            "12:34.56.78",
            "((",
            "))",
            "+ + ",
            "@1.",
            "a@1.2.3.4",
        ] {
            texts.push(unit.repeat(40));
        }
        // Read again from every candidate before, each of these.
        for text in [
            format!("{}b.com", "a_".repeat(40)),
            format!(
                "{}a@{}b.com{}",
                "a(".repeat(30),
                "b".repeat(30),
                ")".repeat(30)
            ),
            format!("{}1234567890123456@example.com", "1 ".repeat(30)),
            format!("{}1234567890123456@example.com", "( ".repeat(30)),
            // A date inside an oversized number's run, a port that every
            // candidate shares, and a short number's run before a `@`.
            "1234567890123456 2026-10-01@example.com".to_owned(),
            format!(
                "{}a@{}b.invalid:80{}",
                "a(".repeat(30),
                "b".repeat(30),
                ")".repeat(30)
            ),
            format!("{}{}@example.com", "1-".repeat(8), " ".repeat(40)),
        ] {
            texts.push(text);
        }
        for seed in 1..=20_000 {
            let text = decided_text(seed, seed as usize * 7 % 61);
            // A line that starts with `- ` is a list item and one that
            // starts with `> ` a quote: `parse` replaces either beginning
            // with a sign of its own, which is not what this test is about.
            if !text.starts_with("- ") && !text.starts_with("> ") {
                texts.push(text);
            }
        }
        for text in &texts {
            assert_eq!(
                links_in(text),
                links_read_from_every_candidate(text),
                "{text:?}"
            );
        }
        // A date inside an oversized number's run is stepped over, as before:
        // the date is no address, and the address after it is found.
        assert_eq!(
            links_in("1234567890123456 2026-10-01@example.com")
                .iter()
                .map(|(.., target)| target.as_str())
                .collect::<Vec<_>>(),
            vec!["https://example.com"]
        );
        // The mail address an oversized number runs into is still found.
        for before in ["1 ".repeat(30), "( ".repeat(30), String::new()] {
            let text = format!("{before}1234567890123456@example.com");
            assert_eq!(
                links_in(&text).last().map(|(.., target)| target),
                Some(&"mailto:1234567890123456@example.com".to_owned()),
                "{text:?}"
            );
        }
    }

    /// #1177: a long line is read a fixed number of times over, whatever it
    /// is made of, not once per letter, bracket or marker in it.
    #[test]
    fn a_long_line_is_read_a_fixed_number_of_times() {
        let mut lines: Vec<String> = [
            "*a ",
            "_a ~b ",
            "a.",
            "a_a.",
            "a@b.",
            "( ",
            "- ",
            "a(a",
            "a(a)",
            "a.a)",
            "a-",
            "https://",
            "a`.",
            "a(.....",
            "a@b.c@d.e",
            "(a.b.c)",
            "x@aa.bb(",
            "12 34 ",
            "( 5551234x ",
            "a)b",
            "a[",
            "]{",
            "mail:",
            "wa.me/",
            "a@b.c:80",
            "ab.cd-.e)f",
            "a([a)]",
            "a.a.aaaa",
            "12:34.56.78",
            "((",
            "))",
            "+ + ",
            "```a",
            "a`b`c`d`e`f`g`h`i`j`k`l`m`n`o`p`",
            "2 * 3 = 6 * 7 = 42 * 11 = 121 * ",
        ]
        .iter()
        .map(|unit| unit.repeat(2_000))
        .collect();
        lines.push(format!("{}x_y.zzz.{}", "a.".repeat(4_000), "com"));
        lines.push(format!("({}.com)", "a.".repeat(6_000)));
        lines.push(format!("{}zz.com", "@b.".repeat(6_000)));
        lines.push(format!("({}.com)", "@b.".repeat(6_000)));
        lines.push(format!("{}a-.com", "a.a".repeat(6_000)));
        // Each of these had something read again from every candidate in
        // it: the rest of the token, for its colon; the address after one
        // `@`, for each candidate inside another's brackets; an oversized
        // number before a `@`.
        lines.push("a@b.".repeat(6_000));
        lines.push(format!("{}b.com", "a_".repeat(24_000)));
        lines.push(format!(
            "{}a@{}b.com{}",
            "a(".repeat(2_000),
            "b".repeat(6_000),
            ")".repeat(2_000)
        ));
        lines.push(format!(
            "{}1234567890123456@example.com",
            "1 ".repeat(12_000)
        ));
        // A short number's run before a `@`, probed again from each of its
        // digits; a port that every candidate inside another's brackets
        // shares; a date inside an oversized number's run.
        lines.push(format!(
            "{}{}@example.com",
            "1-".repeat(15),
            " ".repeat(10_000)
        ));
        lines.push(format!(
            "{}a@{}b.invalid:80{}",
            "a(".repeat(2_000),
            "b".repeat(6_000),
            ")".repeat(2_000)
        ));
        lines.push(format!(
            "{}2026-10-01@example.com",
            "1234567890123456 ".repeat(2_000)
        ));
        for seed in 1..=12 {
            lines.push(decided_text(seed, 3_000));
        }
        for seed in 1..=4 {
            lines.push(decided_text(seed, 9_000));
        }
        for line in &lines {
            READS.with(|reads| reads.set(0));
            parse(line, &[]);
            let reads = READS.with(std::cell::Cell::get);
            let characters = line.chars().count() as u64;
            let head: String = line.chars().take(24).collect();
            assert!(
                reads <= 16 * characters,
                "{reads} characters read in a line of {characters}: {head:?}"
            );
        }
    }

    /// #1177: a long line full of candidates parses quickly, whatever work
    /// the scans leave uncounted. Each of these had something read again from
    /// every candidate in it, which took a long time where the read counter
    /// saw none of it: the rest of the token, for its colon; the address
    /// after one `@`, for each candidate inside another's brackets, and the
    /// name before its port for each of them again.
    #[test]
    fn a_long_line_of_candidates_parses_quickly() {
        let brackets =
            |host: &str| format!("{}a@{}{}", "a(".repeat(20_000), host, ")".repeat(20_000));
        for line in [
            "a@b.".repeat(200_000),
            format!("{}b.com", "a_".repeat(400_000)),
            brackets("b".repeat(40_000).as_str()),
            brackets(&format!("{}b.invalid:80", "b".repeat(40_000))),
        ] {
            let started = std::time::Instant::now();
            parse(&line, &[]);
            assert!(
                started.elapsed() < std::time::Duration::from_secs(5),
                "{:?} in a line of {} characters",
                started.elapsed(),
                line.len()
            );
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
                emoji::append(ui, &mut job, &mut placements, "hi 😀", &format);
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
