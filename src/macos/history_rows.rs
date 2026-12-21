//! What the native history draws, as plain rows built from a chat's real
//! messages, and the decision whether it may draw a chat at all.
//!
//! Swift can also draw parsed spans. Keep the old text-only gate in builds
//! with the Objective-C renderer. Swift also accepts individual attachments.
use crate::model::{Content, Delivery, Message};
use std::collections::HashSet;

/// What kind of row this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Message,
    /// A day's pill.
    Separator,
    /// The "N unread messages" pill.
    Divider,
    /// A system notice drawn as a pill, such as a disappearing-messages timer change.
    Notice,
}

/// The state of an outgoing message's ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    None,
    Pending,
    Sent,
    Delivered,
    Read,
    Failed,
}

#[cfg(feature = "swift")]
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub name: String,
    pub sender: String,
    pub direct: bool,
    pub mine: bool,
    pub spans: Box<[crate::markup::Span]>,
}

/// Presentation only. Rust resolves action indices against the live message.
#[cfg(feature = "swift")]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub label: String,
    pub hint: String,
    pub kind: u8,
    pub enabled: bool,
    pub selected: bool,
    pub count: usize,
    pub voters: usize,
    pub code: i32,
}

/// One child of a carousel. Negative event codes are local to the parent row.
/// The first two address the picture (click and automatic download).
#[cfg(feature = "swift")]
#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    pub spans: Box<[crate::markup::Span]>,
    pub buttons: Box<[Choice]>,
    pub picture: i32,
    pub picture_label: String,
}

#[cfg(feature = "swift")]
fn slides(message: &Message, ctx: &Context<'_>) -> Box<[Slide]> {
    use crate::model::{InteractiveAction, MediaState};
    let Content::Interactive {
        card: Some(parent), ..
    } = &message.content
    else {
        return Box::default();
    };
    if parent.carousel.is_empty() {
        return Box::default();
    }
    let refs = mentions(&message.mentions, ctx);
    let label = |s| crate::i18n::gettext(ctx.locale, s).into_owned();
    let mut codes = (i32::MIN + 1..0).rev();
    parent
        .carousel
        .iter()
        .map(|card| {
            let picture = codes.next().expect("bounded carousel");
            codes.next();
            let picture_label = card.image.as_ref().map_or_else(String::new, |media| {
                label(match (&media.path, &media.state) {
                    (Some(_), _) => "Open card image",
                    (_, MediaState::Failed(_)) => "Retry card image download",
                    (_, MediaState::Downloading) => "Downloading card image",
                    _ => "Download card image",
                })
            });
            let mut buttons = Vec::with_capacity(card.buttons.len());
            for button in &card.buttons {
                // Never send a reply using a child index as a parent option.
                let kind = if button.url.is_some() {
                    5
                } else if matches!(button.action, InteractiveAction::Copy(_)) {
                    7
                } else {
                    9
                };
                buttons.push(Choice {
                    kind,
                    label: button.label.clone(),
                    enabled: kind != 9,
                    hint: if kind == 9 {
                        label("Open this option in WhatsApp Web or on your phone")
                    } else {
                        String::new()
                    },
                    code: codes.next().expect("bounded carousel"),
                    ..Choice::default()
                });
            }
            if card.needs_phone || !card.carousel.is_empty() {
                buttons.push(Choice {
                    kind: 10,
                    label: label("More content in WhatsApp Web or on your phone"),
                    ..Choice::default()
                });
            }
            Slide {
                spans: crate::markup::parse(&card.body, &refs).into_boxed_slice(),
                buttons: buttons.into_boxed_slice(),
                picture,
                picture_label,
            }
        })
        .collect()
}

/// One row of the native history.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Stable id of the row: a hash of the message id, or of the day.
    pub key: u64,
    pub kind: Kind,
    /// The message id, for actions; empty for pills.
    pub id: String,
    pub own: bool,
    pub timestamp: i64,
    /// The body, or the pill's words.
    pub text: String,
    /// Styled messages use these spans instead of a duplicate body string.
    #[cfg(feature = "swift")]
    pub spans: Box<[crate::markup::Span]>,
    /// Revision only. No second copy of file contents or thumbnails.
    #[cfg(feature = "swift")]
    pub media: Option<u64>,
    /// The sender's name above an incoming group message.
    pub name: Option<String>,
    pub name_hue: f32,
    #[cfg(not(feature = "swift"))]
    pub quote: Option<String>,
    #[cfg(feature = "swift")]
    pub quote: Option<Box<Quote>>,
    #[cfg(feature = "swift")]
    pub flags: u8,
    #[cfg(feature = "swift")]
    pub choices: Box<[Choice]>,
    #[cfg(feature = "swift")]
    pub slides: Box<[Slide]>,
    #[cfg(feature = "swift")]
    pub album_len: u8,
    #[cfg(feature = "swift")]
    pub revision: u64,
    #[cfg(feature = "swift")]
    pub call_detail: Option<Box<str>>,
    /// "❤️ 2  😂 1".
    pub reactions: String,
    pub edited: bool,
    pub starred: bool,
    /// "edited 10:42 PM": the footer's words before the ticks.
    pub footer: String,
    pub tick: Tick,
    /// The `[22:41, 8/18/2026] Ada: ` header a copy of several messages adds.
    pub copy_header: String,
}

/// What the rows need from the app.
pub struct Context<'a> {
    pub group: bool,
    pub locale: crate::i18n::Locale,
    #[cfg(feature = "swift")]
    pub mention_name: &'a dyn Fn(&str) -> String,
    pub name_of: &'a dyn Fn(&str, Option<&str>) -> String,
    #[cfg(feature = "swift")]
    pub me: Option<&'a str>,
    #[cfg(feature = "swift")]
    pub chat_name: &'a str,
    pub my_name: &'a str,
    pub starred: Option<&'a HashSet<String>>,
    /// The first unread message's id and how many are unread.
    pub divider: Option<(&'a str, u32)>,
}

/// FNV-1a, the key of a row.
pub fn key_of(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash | 1
}

/// Whether `text` is plain: nothing egui would draw as a link, a mention or
/// formatting.
#[cfg(not(feature = "swift"))]
fn plain(text: &str) -> bool {
    crate::markup::links(text).is_empty()
        && !text.chars().any(|c| matches!(c, '*' | '_' | '~' | '`'))
}

#[cfg(feature = "swift")]
pub(crate) fn media_revision(message: &Message) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let content = &message.content;
    // Skip the hasher for ordinary text. This runs for every loaded message
    // on a frame, even when no rows are sent to AppKit.
    if content.media().is_none()
        && !matches!(
            content,
            Content::Text {
                preview: Some(_),
                ..
            } | Content::Location { .. }
                | Content::LiveLocation { .. }
        )
    {
        return None;
    }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(content).hash(&mut hash);
    // Compressed thumbnails are immutable once attached. Avoid scanning every JPEG per frame.
    message
        .thumbnail
        .as_ref()
        .map(|v| (v.as_ptr(), v.len()))
        .hash(&mut hash);
    if let Some(m) = content.media() {
        (
            &m.path,
            m.width,
            m.height,
            m.size,
            &m.mime,
            &m.album,
            std::mem::discriminant(&m.state),
        )
            .hash(&mut hash);
    }
    match content {
        Content::Text {
            preview: Some(p), ..
        } => (&p.url, &p.title, &p.description).hash(&mut hash),
        Content::Audio {
            seconds,
            waveform,
            voice_note,
            ..
        } => (seconds, waveform, voice_note).hash(&mut hash),
        Content::Interactive {
            card: Some(card), ..
        } if card.image.is_some() => {
            card.thumbnail
                .as_ref()
                .map(|v| (v.as_ptr(), v.len()))
                .hash(&mut hash);
        }
        // The preview identity is already hashed above. The current position,
        // timestamp and label belong to the action revision.
        Content::Location { .. } | Content::LiveLocation { .. }
            if message
                .thumbnail
                .as_ref()
                .is_some_and(|data| (1..=65536).contains(&data.len())) => {}
        Content::Image { caption, .. } => caption.hash(&mut hash),
        Content::Video {
            seconds,
            caption,
            gif,
            note,
            ..
        } => (seconds, caption, gif, note).hash(&mut hash),
        Content::Sticker { animated, .. } => animated.hash(&mut hash),
        Content::Document {
            file_name,
            pages,
            caption,
            ..
        } => (file_name, pages, caption).hash(&mut hash),
        _ => return None,
    }
    if let Content::Image {
        motion: Some(extra),
        ..
    }
    | Content::Sticker {
        audio: Some(extra), ..
    } = content
    {
        (&extra.path, std::mem::discriminant(&extra.state)).hash(&mut hash);
    }
    Some(hash.finish())
}

#[cfg(feature = "swift")]
pub fn shared_card(content: &Content) -> bool {
    matches!(
        content,
        Content::Contact { .. }
            | Content::Location { .. }
            | Content::LiveLocation { .. }
            | Content::PhoneOnly { .. }
            | Content::Unsupported { .. }
            | Content::StickerPack { .. }
    )
}

// Only the old Objective-C experiment is text-only. Swift matches
// Content exhaustively below and has no per-chat renderer switch.
#[cfg(not(feature = "swift"))]
fn plain_message(message: &Message) -> bool {
    !message.forwarded
        && message.mentions.is_empty()
        && message.thumbnail.is_none()
        && message.quoted.as_ref().is_none_or(|quoted| {
            quoted.chat.is_none()
                && quoted.labelled == Some(false)
                && quoted.mentions.is_empty()
                && plain(&quoted.summary)
        })
        && match &message.content {
            Content::Text { text, preview } => preview.is_none() && plain(text),
            Content::Revoked | Content::DisappearingTimer { .. } => true,
            _ => false,
        }
}

fn chat_supported(messages: &[Message]) -> bool {
    #[cfg(not(feature = "swift"))]
    if !messages.iter().all(plain_message) {
        return false;
    }
    !messages.is_empty()
}

#[cfg(test)]
fn supported(message: &Message) -> bool {
    chat_supported(std::slice::from_ref(message))
}

fn tick_of(message: &Message) -> Tick {
    if !message.from_me {
        return Tick::None;
    }
    match message.status {
        Delivery::None => Tick::None,
        Delivery::Pending => Tick::Pending,
        Delivery::Sent => Tick::Sent,
        Delivery::Delivered => Tick::Delivered,
        Delivery::Read | Delivery::Played => Tick::Read,
        Delivery::Failed => Tick::Failed,
    }
}

#[cfg(feature = "swift")]
pub fn interaction_revision(message: &Message) -> u64 {
    use std::hash::{Hash, Hasher};
    if message.quoted.is_none()
        && !shared_card(&message.content)
        && message.reactions.is_empty()
        && !matches!(
            message.content,
            Content::Poll { .. } | Content::Interactive { .. }
        )
    {
        return 0;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match &message.content {
        Content::Contact {
            display_name,
            vcard,
        } => (display_name, vcard).hash(&mut h),
        Content::StickerPack {
            name,
            publisher,
            count,
            caption,
        } => (name, publisher, count, caption).hash(&mut h),
        Content::Location {
            latitude,
            longitude,
            name,
            address,
        } => (latitude.to_bits(), longitude.to_bits(), name, address).hash(&mut h),
        Content::LiveLocation {
            latitude,
            longitude,
            accuracy_m,
            speed_mps,
            updated,
            sequence,
            ended,
            newer_on_phone,
            ..
        } => (
            latitude.to_bits(),
            longitude.to_bits(),
            accuracy_m,
            speed_mps.map(f32::to_bits),
            updated,
            sequence,
            ended,
            newer_on_phone,
            message.timestamp,
        )
            .hash(&mut h),
        Content::PhoneOnly {
            view_once,
            once,
            live_location,
        } => (view_once, once.map(|kind| kind as u8), live_location).hash(&mut h),
        Content::Unsupported { what } => what.hash(&mut h),
        Content::Poll {
            question,
            options,
            state: s,
        } => {
            (
                question,
                options,
                s.selectable,
                s.voters,
                &s.counts,
                &s.selected,
                s.can_vote,
                s.history_complete,
                s.refresh_needed,
                s.refreshing,
                s.refresh_failed,
            )
                .hash(&mut h);
        }
        Content::Interactive { text, card } => {
            (text, message.edited, message.from_me).hash(&mut h);
            if let Some(c) = card {
                (&c.body, &c.buttons, c.needs_phone).hash(&mut h);
                for slide in &c.carousel {
                    (
                        &slide.body,
                        &slide.buttons,
                        slide.needs_phone,
                        slide.thumbnail.as_ref().map(|v| (v.as_ptr(), v.len())),
                        slide.image.as_ref().map(|m| {
                            (
                                &m.path,
                                m.size,
                                m.width,
                                m.height,
                                std::mem::discriminant(&m.state),
                            )
                        }),
                    )
                        .hash(&mut h);
                }
            }
        }
        _ => {}
    }
    if let Some(q) = &message.quoted {
        (&q.chat, &q.id, &q.sender, &q.summary).hash(&mut h);
    }
    for r in &message.reactions {
        (&r.sender, r.from_me, &r.emoji).hash(&mut h);
    }
    h.finish()
}

#[cfg(feature = "swift")]
fn reaction_line(message: &Message) -> String {
    if message.reactions.is_empty() {
        return String::new();
    }
    let mut label = String::new();
    for (emoji, _) in crate::ui::conversation::reaction_groups(message)
        .into_iter()
        .take(3)
    {
        label.push_str(emoji);
        label.push(' ');
    }
    label.push_str(&message.reactions.len().to_string());
    label
}

/// Reactions grouped by emoji, in the order they first appear.
#[cfg(not(feature = "swift"))]
fn reaction_line(message: &Message) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for reaction in &message.reactions {
        match counts
            .iter_mut()
            .find(|(emoji, _)| *emoji == reaction.emoji)
        {
            Some((_, count)) => *count += 1,
            None => counts.push((&reaction.emoji, 1)),
        }
    }
    counts
        .iter()
        .map(|(emoji, count)| {
            if *count > 1 {
                format!("{emoji} {count}")
            } else {
                (*emoji).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("  ")
}

/// One position in the transcript. Never retain a second copy of the
/// message body, quote, sender or formatted timestamp outside the window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    pub key: u64,
    pub(crate) source: usize,
    pub kind: Kind,
}

pub(crate) fn index(
    messages: &[Message],
    locale: crate::i18n::Locale,
    divider: Option<&str>,
) -> Option<Vec<Slot>> {
    if !chat_supported(messages) {
        return None;
    }
    let mut slots = Vec::with_capacity(messages.len() + 8);
    let mut day = None;
    for (source, message) in messages.iter().enumerate() {
        let date = crate::util::day_key(message.timestamp);
        if day != Some(date) {
            let label = crate::util::day_label(locale, message.timestamp);
            slots.push(Slot {
                key: key_of(&format!("day:{label}:{}", message.id)),
                source,
                kind: Kind::Separator,
            });
            day = Some(date);
        }
        if divider == Some(message.id.as_str()) {
            slots.push(Slot {
                key: key_of(&format!("divider:{}", message.id)),
                source,
                kind: Kind::Divider,
            });
        }
        slots.push(Slot {
            key: key_of(&message.id),
            source,
            kind: Kind::Message,
        });
    }
    Some(slots)
}

/// Resolve just the requested range. Layout may have changed the active
/// conversation since the index was built, so reject an obsolete range.
pub(crate) fn materialize(
    slots: &[Slot],
    messages: &[Message],
    context: &Context<'_>,
) -> Option<Vec<Row>> {
    let mut rows = Vec::with_capacity(slots.len());
    for slot in slots {
        let message = messages.get(slot.source)?;
        if slot.kind == Kind::Message && slot.key != key_of(&message.id) {
            return None;
        }
        rows.push(row(slot, message, messages, context));
    }
    #[cfg(feature = "swift")]
    group_tiles(&mut rows, slots, messages);
    Some(rows)
}

// The grid owns presentation only. Every tile keeps its own row key and
// revision. Never fold a separator, second caption, quote or reaction away.
#[cfg(feature = "swift")]
fn group_tiles(rows: &mut [Row], slots: &[Slot], messages: &[Message]) {
    let mut i = 0;
    while i < rows.len() {
        let slot = &slots[i];
        if slot.kind == Kind::Message
            && let Some(run) = crate::ui::conversation::album_run(messages, slot.source)
        {
            let count = rows[i..]
                .iter()
                .take(run.len().min(u8::MAX as usize))
                .enumerate()
                .take_while(|(offset, r)| {
                    r.kind == Kind::Message
                        && r.media.is_some()
                        && (*offset == 0
                            || (r.text.is_empty()
                                && r.spans.is_empty()
                                && r.quote.is_none()
                                && r.reactions.is_empty()
                                && r.flags & 4 == 0
                                && !r.starred
                                && !r.edited
                                && r.tick != Tick::Failed))
                })
                .count();
            if count > 1 {
                rows[i].album_len = count as u8;
                i += count;
                continue;
            }
        }
        i += 1;
    }
}

#[cfg(feature = "swift")]
fn mentions(
    refs: &[crate::model::MentionRef],
    context: &Context<'_>,
) -> Vec<crate::markup::Mention> {
    refs.iter()
        .map(|m| crate::markup::Mention {
            user: m.user.clone(),
            name: (context.mention_name)(&m.id),
        })
        .collect()
}

#[cfg(feature = "swift")]
fn styled_body(
    text: &str,
    message: &Message,
    context: &Context<'_>,
) -> (String, Box<[crate::markup::Span]>) {
    let mut spans = crate::markup::parse(text, &mentions(&message.mentions, context));
    if let [span] = spans.as_mut_slice()
        && !span.bold
        && !span.italic
        && !span.strike
        && !span.mono
        && !span.mention
        && span.link.is_none()
        && !span.quote
    {
        return (std::mem::take(&mut span.text), Box::default());
    }
    (String::new(), spans.into_boxed_slice())
}

fn row(slot: &Slot, message: &Message, _loaded: &[Message], context: &Context<'_>) -> Row {
    if slot.kind == Kind::Separator {
        return Row {
            key: slot.key,
            kind: Kind::Separator,
            id: String::new(),
            own: false,
            timestamp: message.timestamp,
            text: crate::util::day_label(context.locale, message.timestamp),
            #[cfg(feature = "swift")]
            spans: Box::default(),
            #[cfg(feature = "swift")]
            media: None,
            name: None,
            name_hue: 0.0,
            quote: None,
            #[cfg(feature = "swift")]
            flags: 0,
            #[cfg(feature = "swift")]
            choices: Box::default(),
            #[cfg(feature = "swift")]
            slides: Box::default(),
            #[cfg(feature = "swift")]
            album_len: 0,
            #[cfg(feature = "swift")]
            revision: 0,
            #[cfg(feature = "swift")]
            call_detail: None,
            reactions: String::new(),
            edited: false,
            starred: false,
            footer: String::new(),
            tick: Tick::None,
            copy_header: String::new(),
        };
    }
    if slot.kind == Kind::Divider {
        let count = context.divider.map_or(0, |(_, count)| count);
        return Row {
            key: slot.key,
            kind: Kind::Divider,
            id: String::new(),
            own: false,
            timestamp: message.timestamp,
            text: crate::i18n::ngettext(
                context.locale,
                "{} unread message",
                "{} unread messages",
                count,
            )
            .replace("{}", &count.to_string()),
            #[cfg(feature = "swift")]
            spans: Box::default(),
            #[cfg(feature = "swift")]
            media: None,
            name: None,
            name_hue: 0.0,
            quote: None,
            #[cfg(feature = "swift")]
            flags: 0,
            #[cfg(feature = "swift")]
            choices: Box::default(),
            #[cfg(feature = "swift")]
            slides: Box::default(),
            #[cfg(feature = "swift")]
            album_len: 0,
            #[cfg(feature = "swift")]
            revision: 0,
            #[cfg(feature = "swift")]
            call_detail: None,
            reactions: String::new(),
            edited: false,
            starred: false,
            footer: String::new(),
            tick: Tick::None,
            copy_header: String::new(),
        };
    }
    let who = if message.from_me {
        context.my_name.to_owned()
    } else {
        (context.name_of)(&message.sender, message.sender_name.as_deref())
    };
    if let Content::DisappearingTimer { seconds } = &message.content {
        // The notice names who changed the timer, as egui's chip does.
        let name = if message.from_me {
            crate::i18n::gettext(context.locale, "You").into_owned()
        } else {
            who.clone()
        };
        return Row {
            key: slot.key,
            kind: Kind::Notice,
            id: String::new(),
            own: false,
            timestamp: message.timestamp,
            text: crate::util::disappearing_change(context.locale, &name, *seconds),
            #[cfg(feature = "swift")]
            spans: Box::default(),
            #[cfg(feature = "swift")]
            media: None,
            name: None,
            name_hue: 0.0,
            quote: None,
            #[cfg(feature = "swift")]
            flags: 0,
            #[cfg(feature = "swift")]
            choices: Box::default(),
            #[cfg(feature = "swift")]
            slides: Box::default(),
            #[cfg(feature = "swift")]
            album_len: 0,
            #[cfg(feature = "swift")]
            revision: 0,
            #[cfg(feature = "swift")]
            call_detail: None,
            reactions: String::new(),
            edited: false,
            starred: false,
            footer: String::new(),
            tick: Tick::None,
            copy_header: String::new(),
        };
    }
    #[cfg(feature = "swift")]
    let call = crate::ui::calls::Entry::of(message);
    #[cfg(feature = "swift")]
    let (text, spans) = match &message.content {
        Content::Text { text, .. } | Content::Interactive { text, card: None } => {
            styled_body(text, message, context)
        }
        Content::Poll { question, .. } => (question.clone(), Box::default()),
        Content::Interactive { card: Some(c), .. }
            if c.body.is_empty() && c.image.is_none() && c.carousel.is_empty() =>
        {
            (
                crate::i18n::gettext(context.locale, "Interactive message").into_owned(),
                Box::default(),
            )
        }
        Content::Interactive { card: Some(c), .. } => styled_body(&c.body, message, context),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => {
            styled_body(caption.as_deref().unwrap_or_default(), message, context)
        }
        Content::Contact { .. }
        | Content::Location { .. }
        | Content::LiveLocation { .. }
        | Content::StickerPack { .. }
        | Content::PhoneOnly { .. }
        | Content::Unsupported { .. } => (String::new(), Box::default()),
        Content::Audio { .. } | Content::Sticker { .. } => (String::new(), Box::default()),
        Content::Call { .. } => (call.unwrap().title(context.locale), Box::default()),
        Content::DisappearingTimer { .. } => unreachable!("timer rows are emitted above"),
        Content::Revoked => (
            crate::i18n::gettext(context.locale, "This message was deleted").into_owned(),
            Box::default(),
        ),
    };
    #[cfg(not(feature = "swift"))]
    let text = match &message.content {
        Content::Text { text, .. } => text.clone(),
        _ => crate::i18n::gettext(context.locale, "This message was deleted").into_owned(),
    };
    #[cfg(feature = "swift")]
    let quote = message.quoted.as_ref().map(|q| {
        use crate::ui::conversation::{loaded_quote_preview, preferred_quote_name};
        let direct = !context.group
            && q.sender == message.chat
            && q.chat.as_ref().is_none_or(|id| id == &message.chat);
        let mine = context.me == Some(q.sender.as_str());
        let name = if mine {
            crate::i18n::gettext(context.locale, "You").into_owned()
        } else {
            preferred_quote_name(
                q,
                (context.name_of)(&q.sender, q.sender_name.as_deref()),
                direct,
                context.chat_name,
            )
        };
        let summary = loaded_quote_preview(_loaded, &message.chat, context.locale, q);
        let end = summary
            .char_indices()
            .nth(384)
            .map_or(summary.len(), |(i, _)| i);
        Box::new(Quote {
            name,
            sender: q.sender.clone(),
            mine,
            direct,
            spans: crate::markup::parse(&summary[..end], &mentions(&q.mentions, context))
                .into_boxed_slice(),
        })
    });
    #[cfg(not(feature = "swift"))]
    let quote = message.quoted.as_ref().map(|quoted| {
        let name = quoted
            .sender_name
            .clone()
            .unwrap_or_else(|| (context.name_of)(&quoted.sender, None));
        let summary = &quoted.summary;
        let summary: String = summary.chars().take(120).collect();
        format!("{name}: {summary}")
    });
    Row {
        key: slot.key,
        kind: Kind::Message,
        id: message.id.clone(),
        own: message.from_me,
        timestamp: message.timestamp,
        text,
        #[cfg(feature = "swift")]
        spans,
        #[cfg(feature = "swift")]
        media: media_revision(message),
        name: (context.group && !message.from_me).then(|| who.clone()),
        name_hue: crate::util::hue(&message.sender),
        quote,
        #[cfg(feature = "swift")]
        choices: Box::default(),
        #[cfg(feature = "swift")]
        slides: slides(message, context),
        #[cfg(feature = "swift")]
        album_len: 0,
        #[cfg(feature = "swift")]
        flags: (u8::from(message.forwarded) << 2)
            | (u8::from(message.reactions.iter().any(|r| r.from_me)) << 3)
            | (u8::from(call.is_some()) << 4)
            | (u8::from(call.is_some_and(|e| e.video)) << 5)
            | (u8::from(call.is_some_and(|e| e.status.is_bad())) << 6)
            | (u8::from(
                slot.source > 0 && !crate::ui::conversation::last_of_run(_loaded, slot.source - 1),
            ) << 7),
        #[cfg(feature = "swift")]
        revision: interaction_revision(message),
        #[cfg(feature = "swift")]
        call_detail: call
            .and_then(|entry| entry.detail(context.locale))
            .map(String::into_boxed_str),
        reactions: reaction_line(message),
        edited: message.edited,
        footer: if message.edited {
            format!(
                "{} {}",
                crate::i18n::gettext(context.locale, "edited"),
                crate::util::clock(message.timestamp)
            )
        } else {
            crate::util::clock(message.timestamp)
        },
        starred: context
            .starred
            .is_some_and(|starred| starred.contains(&message.id)),
        tick: tick_of(message),
        copy_header: format!("[{}] {}: ", crate::util::copy_stamp(message.timestamp), who),
    }
}

#[cfg(test)]
fn build(messages: &[Message], context: &Context<'_>) -> Option<Vec<Row>> {
    let slots = index(messages, context.locale, context.divider.map(|(id, _)| id))?;
    materialize(&slots, messages, context)
}

/// How two row lists differ, for the cheapest update of the native view.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    /// New rows at the end only.
    Append(usize),
    /// New rows at the start only.
    Prepend(usize),
    /// Anything else: the view rebuilds, keeping its place by row key.
    Reset,
}

/// Compares the rows the view has with the rows now.
pub fn diff(old: &[Row], new: &[Row]) -> Change {
    if old == new {
        return Change::Same;
    }
    if new.len() > old.len() && new[..old.len()] == *old {
        return Change::Append(new.len() - old.len());
    }
    if new.len() > old.len() && new[new.len() - old.len()..] == *old {
        let added = new.len() - old.len();
        // A prepend sends only the new prefix over the ABI. An album that
        // absorbs a previously standalone tile needs the old rows too.
        #[cfg(feature = "swift")]
        if new[..added]
            .iter()
            .enumerate()
            .any(|(i, row)| usize::from(row.album_len) > added - i)
        {
            return Change::Reset;
        }
        return Change::Prepend(added);
    }
    Change::Reset
}

/// How many rows the native view holds at most around what is on screen.
pub const WINDOW: usize = 300;

/// The window the native view held last time, by row keys, so it survives older
/// rows being added above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub first: u64,
    pub last: u64,
    /// The window reaches the newest row, so it grows with new messages.
    pub tail: bool,
}

/// What the view shows and asks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// Key of the row at the top and at the bottom of the view.
    pub top: Option<u64>,
    pub bottom: Option<u64>,
    /// The view reached the first row it holds and wants older ones.
    pub edge_up: bool,
    /// The view reached the last row it holds and wants newer ones.
    pub edge_down: bool,
    /// A row that must be in the window (a jump), and whether the end must be.
    pub target: Option<u64>,
    pub want_tail: bool,
}

fn index_of(rows: &[Slot], key: u64) -> Option<usize> {
    rows.iter().position(|row| row.key == key)
}

fn around(rows: &[Slot], at: usize) -> (usize, usize) {
    let first = at
        .saturating_sub(WINDOW / 2)
        .min(rows.len().saturating_sub(WINDOW));
    (first, (first + WINDOW).min(rows.len()))
}

/// The slice of `rows` the native view should hold: the newest rows when there
/// is no window yet, the window it had while the reader stays inside it, and a
/// window centred on the reader when they come near its edge or jump.
pub(crate) fn window(rows: &[Slot], held: Option<Held>, look: Look) -> (usize, usize, Held) {
    let total = rows.len();
    let make = |first: usize, last: usize| {
        (
            first,
            last,
            Held {
                first: rows[first].key,
                last: rows[last - 1].key,
                tail: last == total,
            },
        )
    };
    let newest = (total.saturating_sub(WINDOW), total);
    let (first, last) = if look.want_tail {
        newest
    } else if let Some(at) = look.target.and_then(|key| index_of(rows, key)) {
        around(rows, at)
    } else if let Some(held) = held {
        let first = index_of(rows, held.first);
        let last = index_of(rows, held.last);
        match (first, last) {
            (Some(first), Some(last)) if first <= last => {
                let last = if held.tail { total } else { last + 1 };
                let visible = look.top.and_then(|key| index_of(rows, key));
                if look.edge_up
                    && let Some(at) = visible
                {
                    around(rows, at)
                } else if look.edge_down
                    && let Some(at) = look.bottom.and_then(|key| index_of(rows, key))
                {
                    around(rows, at)
                } else if last - first > 2 * WINDOW {
                    if held.tail {
                        newest
                    } else {
                        around(rows, visible.unwrap_or(first))
                    }
                } else {
                    (first, last)
                }
            }
            _ => newest,
        }
    } else {
        newest
    };
    make(first, last.max(first + 1))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::model::{Quoted, Reaction};

    fn message(id: &str, from_me: bool, timestamp: i64, content: Content) -> Message {
        Message {
            id: id.to_owned(),
            chat: "chat".to_owned(),
            sender: if from_me { "me" } else { "them" }.to_owned(),
            sender_name: None,
            from_me,
            timestamp,
            history_order: None,
            content,
            status: if from_me {
                Delivery::Read
            } else {
                Delivery::None
            },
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

    pub(crate) fn text(id: &str, from_me: bool, timestamp: i64, body: &str) -> Message {
        message(id, from_me, timestamp, Content::text(body.to_owned()))
    }

    fn context<'a>(
        name_of: &'a dyn Fn(&str, Option<&str>) -> String,
        divider: Option<(&'a str, u32)>,
    ) -> Context<'a> {
        Context {
            group: false,
            locale: crate::i18n::Locale::English,
            name_of,
            #[cfg(feature = "swift")]
            mention_name: &|id| id.to_owned(),
            #[cfg(feature = "swift")]
            me: Some("me"),
            #[cfg(feature = "swift")]
            chat_name: "Ada",
            my_name: "Me",
            starred: None,
            divider,
        }
    }

    #[test]
    fn plain_text_and_deleted_messages_are_supported() {
        assert!(supported(&text("1", false, 1, "hello there")));
        assert!(supported(&message("2", true, 2, Content::Revoked)));
    }

    #[test]
    fn a_timer_change_is_a_notice_row_naming_who_changed_it() {
        let name = |_: &str, hint: Option<&str>| hint.unwrap_or("Ada").to_owned();
        let timer = message(
            "t",
            false,
            5,
            Content::DisappearingTimer { seconds: 86_400 },
        );
        assert!(supported(&timer));
        let rows = build(&[text("1", true, 1, "hi"), timer], &context(&name, None)).unwrap();
        let notice = rows.iter().find(|row| row.kind == Kind::Notice).unwrap();
        assert!(notice.text.contains("Ada"), "{}", notice.text);
        assert!(notice.id.is_empty(), "a notice has no message actions");
    }

    #[test]
    fn only_swift_accepts_rich_text_and_forwards() {
        assert_eq!(
            supported(&text("1", false, 1, "see https://example.com")),
            cfg!(feature = "swift")
        );
        assert_eq!(
            supported(&text("2", false, 1, "this is *bold*")),
            cfg!(feature = "swift")
        );
        let mut forwarded = text("3", false, 1, "hi");
        forwarded.forwarded = true;
        assert_eq!(supported(&forwarded), cfg!(feature = "swift"));
        let mut mentioned = text("4", false, 1, "hi @1234");
        mentioned.mentions.push(crate::model::MentionRef {
            user: "1234".into(),
            id: "1234@s.whatsapp.net".into(),
        });
        assert_eq!(supported(&mentioned), cfg!(feature = "swift"));
        let other = message("5", false, 1, Content::Unsupported { what: "x".into() });
        assert_eq!(supported(&other), cfg!(feature = "swift"));
    }

    #[test]
    fn swift_renders_a_notice_for_unknown_messages() {
        let name = |id: &str, _: Option<&str>| id.to_owned();
        let mut rows = vec![text("1", false, 1, "a"), text("2", true, 2, "b")];
        assert!(build(&rows, &context(&name, None)).is_some());
        rows.push(message(
            "3",
            false,
            3,
            Content::Unsupported {
                what: "media".into(),
            },
        ));
        assert_eq!(
            build(&rows, &context(&name, None)).is_some(),
            cfg!(feature = "swift")
        );
        assert!(!chat_supported(&[]), "an empty chat has nothing to draw");
    }

    #[test]
    fn swift_also_supports_labelled_and_legacy_quotes() {
        let mut quoted = text("1", false, 1, "yes");
        quoted.quoted = Some(Quoted {
            chat: None,
            id: "0".into(),
            sender: "them".into(),
            sender_name: Some("Ada".into()),
            summary: "are you coming".into(),
            labelled: Some(false),
            mentions: Vec::new(),
        });
        assert!(supported(&quoted));
        quoted.quoted.as_mut().unwrap().labelled = Some(true);
        assert_eq!(supported(&quoted), cfg!(feature = "swift"));
        quoted.quoted.as_mut().unwrap().labelled = None;
        assert_eq!(supported(&quoted), cfg!(feature = "swift"));
    }

    #[test]
    fn rows_carry_days_the_divider_reactions_ticks_and_copy_headers() {
        let name = |id: &str, hint: Option<&str>| hint.unwrap_or(id).to_owned();
        let day = 86_400;
        let mut with_reaction = text("2", false, day * 3 + 10, "second");
        with_reaction.reactions = vec![
            Reaction {
                sender: "a".into(),
                from_me: false,
                emoji: "❤️".into(),
            },
            Reaction {
                sender: "b".into(),
                from_me: false,
                emoji: "❤️".into(),
            },
            Reaction {
                sender: "c".into(),
                from_me: true,
                emoji: "😂".into(),
            },
        ];
        let messages = [
            text("1", true, day * 3, "first"),
            with_reaction,
            text("3", true, day * 5, "third"),
        ];
        let rows = build(&messages, &context(&name, Some(("2", 2)))).unwrap();
        let kinds: Vec<Kind> = rows.iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Separator,
                Kind::Message,
                Kind::Divider,
                Kind::Message,
                Kind::Separator,
                Kind::Message
            ]
        );
        assert_eq!(rows[2].text, "2 unread messages");
        assert_eq!(
            rows[3].reactions,
            if cfg!(feature = "swift") {
                "❤️ 😂 3"
            } else {
                "❤️ 2  😂"
            }
        );
        assert_eq!(rows[1].tick, Tick::Read);
        assert_eq!(rows[3].tick, Tick::None);
        assert!(
            rows[1].copy_header.ends_with("] Me: "),
            "{}",
            rows[1].copy_header
        );
        assert!(rows[1].key != rows[3].key);
        assert_eq!(rows[1].key, key_of("1"));
    }

    #[test]
    fn a_group_names_the_senders_of_incoming_messages_only() {
        let name = |id: &str, hint: Option<&str>| hint.unwrap_or(id).to_owned();
        let mut incoming = text("1", false, 1, "hi");
        incoming.sender_name = Some("Ada".into());
        let outgoing = text("2", true, 2, "hello");
        let mut context = context(&name, None);
        context.group = true;
        let rows = build(&[incoming, outgoing], &context).unwrap();
        assert_eq!(rows[1].name.as_deref(), Some("Ada"));
        assert_eq!(rows[2].name, None);
    }

    #[test]
    fn the_update_is_the_cheapest_that_fits() {
        let name = |id: &str, _: Option<&str>| id.to_owned();
        let all: Vec<Message> = (0..6)
            .map(|i| text(&i.to_string(), i % 2 == 0, i, "x"))
            .collect();
        let build_of =
            |range: std::ops::Range<usize>| build(&all[range], &context(&name, None)).unwrap();
        let old = build_of(2..4);
        assert_eq!(diff(&old, &old), Change::Same);
        assert!(matches!(diff(&old, &build_of(2..6)), Change::Append(_)));
        assert!(matches!(
            diff(&old, &build_of(0..4)),
            Change::Prepend(_) | Change::Reset
        ));
        assert_eq!(diff(&old, &build_of(3..5)), Change::Reset);
    }

    #[cfg(feature = "swift")]
    #[test]
    fn continuing_a_run_does_not_reset_the_document() {
        let name = |id: &str, _: Option<&str>| id.to_owned();
        let ctx = context(&name, None);
        let messages = [text("1", true, 1, "a"), text("2", true, 2, "b")];
        let old = build(&messages[..1], &ctx).unwrap();
        let new = build(&messages, &ctx).unwrap();
        assert_eq!(diff(&old, &new), Change::Append(1));
        assert_eq!(new[1].flags & 128, 0);
        assert_ne!(new[2].flags & 128, 0);
    }

    #[test]
    fn row_keys_are_stable_and_never_zero() {
        assert_eq!(key_of("abc"), key_of("abc"));
        assert_ne!(key_of("abc"), key_of("abd"));
        assert_ne!(key_of(""), 0);
    }

    fn numbered(count: usize) -> Vec<Slot> {
        let messages: Vec<Message> = (0..count)
            .map(|i| text(&i.to_string(), i % 2 == 0, 100 + i as i64, "x"))
            .collect();
        let rows = index(&messages, crate::i18n::Locale::English, None).unwrap();
        rows.into_iter()
            .filter(|row| row.kind == Kind::Message)
            .collect()
    }

    #[test]
    fn only_the_requested_rows_are_formatted_and_stale_ranges_are_rejected() {
        let mut messages: Vec<_> = (0..5000)
            .map(|i| text(&i.to_string(), false, 100 + i, "hello"))
            .collect();
        let calls = std::cell::Cell::new(0);
        let name = |id: &str, _: Option<&str>| {
            calls.set(calls.get() + 1);
            id.to_owned()
        };
        let ctx = context(&name, Some(("2499", 42)));
        let slots = index(&messages, ctx.locale, Some("2499")).unwrap();
        let (first, last, _) = window(&slots, None, Look::default());
        let tail = &slots[first..last];
        let rows = materialize(tail, &messages, &ctx).unwrap();
        assert_eq!(calls.get(), WINDOW);
        assert_eq!(rows.len(), WINDOW);
        assert_eq!(rows[0].id, "4700");
        assert!(size_of::<Slot>() <= 24);
        let look = Look {
            target: Some(key_of("2499")),
            ..Look::default()
        };
        let (first, last, _) = window(&slots, None, look);
        let middle = materialize(&slots[first..last], &messages, &ctx).unwrap();
        assert_eq!(middle[WINDOW / 2 - 1].kind, Kind::Divider);
        assert_eq!(middle[WINDOW / 2].id, "2499");
        messages.swap(0, 4999);
        assert!(materialize(tail, &messages, &ctx).is_none());
        messages[0].content = Content::text("https://example.org");
        assert_eq!(
            index(&messages, ctx.locale, None).is_some(),
            cfg!(feature = "swift")
        );
        messages[0].forwarded = true;
        assert_eq!(
            index(&messages, ctx.locale, None).is_some(),
            cfg!(feature = "swift")
        );
        messages[0].content = Content::Unsupported {
            what: "fixture".into(),
        };
        assert_eq!(
            index(&messages, ctx.locale, None).is_some(),
            cfg!(feature = "swift")
        );
    }

    #[test]
    fn inserting_or_reordering_messages_keeps_the_window_bounded() {
        let rows = numbered(2000);
        let mut held = Held {
            first: rows[20].key,
            last: rows[1500].key,
            tail: false,
        };
        let look = Look {
            top: Some(rows[520].key),
            ..Look::default()
        };
        let (first, last, _) = window(&rows, Some(held), look);
        assert_eq!(last - first, WINDOW);
        assert!((first..last).contains(&520));
        std::mem::swap(&mut held.first, &mut held.last);
        let (first, last, _) = window(&rows, Some(held), Look::default());
        assert_eq!((first, last), (rows.len() - WINDOW, rows.len()));
    }

    #[test]
    fn a_new_window_holds_the_newest_rows_and_a_short_chat_all_of_them() {
        let rows = numbered(1000);
        let (first, last, held) = window(&rows, None, Look::default());
        assert_eq!((first, last), (1000 - WINDOW, 1000));
        assert!(held.tail);
        let few = numbered(5);
        assert_eq!(window(&few, None, Look::default()).0, 0);
    }

    #[test]
    fn the_window_stays_while_the_reader_is_inside_it_and_follows_new_rows() {
        let rows = numbered(1000);
        let (first, last, held) = window(&rows, None, Look::default());
        let more = numbered(1003);
        let (first2, last2, _) = window(&more, Some(held), Look::default());
        assert_eq!(first2, first, "the start does not move");
        assert_eq!(last2, 1003, "the tail grows");
        assert_eq!(last, 1000);
    }

    #[test]
    fn reaching_an_edge_recentres_on_the_reader_and_a_jump_goes_to_its_row() {
        let rows = numbered(1000);
        let (_, _, held) = window(&rows, None, Look::default());
        let look = Look {
            top: Some(rows[720].key),
            edge_up: true,
            ..Look::default()
        };
        let (first, last, moved) = window(&rows, Some(held), look);
        assert_eq!(first, 720 - WINDOW / 2);
        assert_eq!(last, first + WINDOW);
        assert!(!moved.tail);
        let jump = Look {
            target: Some(rows[10].key),
            ..Look::default()
        };
        let (first, last, _) = window(&rows, Some(moved), jump);
        assert!(first == 0 && last == WINDOW, "{first} {last}");
        let end = Look {
            want_tail: true,
            ..Look::default()
        };
        assert_eq!(window(&rows, Some(moved), end).1, 1000);
    }

    #[test]
    fn a_tail_window_that_grew_too_long_is_cut_back_and_a_lost_window_restarts() {
        let rows = numbered(2000);
        let held = Held {
            first: rows[100].key,
            last: rows[1999].key,
            tail: true,
        };
        let (first, last, _) = window(&rows, Some(held), Look::default());
        assert_eq!((first, last), (2000 - WINDOW, 2000));
        let lost = Held {
            first: 1,
            last: 2,
            tail: false,
        };
        assert_eq!(window(&rows, Some(lost), Look::default()).1, 2000);
    }
}
