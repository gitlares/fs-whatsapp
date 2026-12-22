//! Native editing, keyboard routing and logical geometry of the input capsule.
use super::*;
use crate::model::ComposerFormat;
use composer::Key;

pub(super) fn native_edit(app: &mut App) -> Option<(bool, EditKeys, usize)> {
    let (gained, lost) = composer::take_focus();
    if lost {
        focus(false);
    }
    if gained {
        focus(true);
        app.messages_focused = false;
    }
    let (edit, (from, to)) = crate::macos::composer::take_edit(app)?;
    let mut keys = EditKeys::default();
    if edit.changed {
        let typed = crate::macos::composer::inserted(&app.composer, &edit.text);
        keys = EditKeys {
            typed_colon: typed == ":",
            typed_at: typed == "@",
            face_key: typed.ends_with(['D', ')', '(', 'P', 'O', '*', ' ']),
        };
        app.composer = edit.text;
    }
    // The caret is the end the selection grew toward, which a caret is.
    select(from, to);
    Some((edit.changed, keys, to))
}

fn suggestions(app: &mut App, chat: &Chat, caret: usize) -> Vec<(String, Action)> {
    if let Some(start) = app.emoji_start
        && let Some((end, query)) = active_emoji(&app.composer, Some(start), caret)
    {
        return emoji_candidates(app, query)
            .into_iter()
            .map(|candidate| {
                (
                    format!(
                        "{}    {}    {}",
                        candidate.emoji, candidate.shortcode, candidate.name
                    ),
                    Action::InsertEmojiCompletion {
                        emoji: candidate.emoji.to_owned(),
                        start,
                        end,
                    },
                )
            })
            .collect();
    }
    if let Some(start) = app.mention_start
        && let Some((end, query)) = active_mention(&app.composer, Some(start), caret)
    {
        return app
            .mention_candidates(chat, query)
            .into_iter()
            .map(|(id, name)| {
                let detail = if id == crate::mentions::ALL_ID {
                    crate::mentions::everyone_alias(app.locale)
                } else {
                    crate::model::phone_of(&id)
                        .map(crate::util::phone)
                        .unwrap_or_default()
                };
                (
                    format!("{name}    {detail}"),
                    Action::InsertMention {
                        id,
                        name,
                        start,
                        end,
                    },
                )
            })
            .collect();
    }
    Vec::new()
}

fn keyboard(app: &mut App, chat: &Chat, bars: &mut Accessories) -> bool {
    if let Some((changed, keys, caret)) = native_edit(app) {
        after_edit(app, chat, changed, caret, keys);
    }
    if app.focus_composer
        && app.image_preview.is_none()
        && app.sticker_view.is_none()
        && app.dialog.is_none()
    {
        app.focus_composer = false;
        focus(true);
        app.messages_focused = false;
    }
    for kind in composer::take_formats() {
        let format = [
            ComposerFormat::Bold,
            ComposerFormat::Italic,
            ComposerFormat::Strikethrough,
            ComposerFormat::Monospace,
        ][usize::from(kind.min(3))];
        if let Some((start, end)) = selection()
            && start != end
        {
            app.actions
                .push(Action::FormatComposer { format, start, end });
        }
    }
    let caret = cursor().unwrap_or_else(|| app.composer.chars().count());
    let choices = suggestions(app, chat, caret);
    let count = choices.len();
    let mut selected = if app.emoji_start.is_some() {
        app.emoji_selected
    } else {
        app.mention_selected
    }
    .min(count.saturating_sub(1));
    let (keys, paste) = composer::take_input().unwrap_or_default();
    if paste {
        app.actions.push(Action::PasteComposer);
    }
    let mut send = false;
    for key in keys {
        let plain = !key.shift && !key.alt && !key.ctrl && !key.command;
        if count > 0 && plain {
            match key.key {
                Key::ArrowDown => selected = (selected + 1) % count,
                Key::ArrowUp => selected = (selected + count - 1) % count,
                Key::Tab | Key::Enter => {
                    app.actions.push(choices[selected].1.clone());
                    return false;
                }
                Key::Escape => {
                    app.emoji_start = None;
                    app.mention_start = None;
                    return false;
                }
            }
            continue;
        }
        match key.key {
            Key::Enter
                if !key.shift
                    && !key.alt
                    && if app.settings.enter_sends {
                        plain
                    } else {
                        key.command
                    } =>
            {
                send = true
            }
            Key::ArrowUp
                if plain
                    && app.composer.is_empty()
                    && app.pending.is_empty()
                    && app.editing.is_none()
                    && app.picker.is_none()
                    && app.reaction_target.is_none()
                    && app.dialog.is_none()
                    && !app.composer_tools_open =>
            {
                if let Some(id) = app.previous_own_editable() {
                    app.actions.push(Action::Edit(id));
                }
            }
            Key::Escape => crate::ui::keys::escape(app, true, false),
            _ => {}
        }
    }
    if count > 0 {
        composer::suggest();
        if app.emoji_start.is_some() {
            app.emoji_selected = selected;
        } else {
            app.mention_selected = selected;
        }
        bars.suggestions(choices, selected, app);
    }
    send
}

fn button(
    action: u8,
    rect: [f32; 4],
    icon: Icon,
    ink: Color32,
    fill: Option<Color32>,
    tip: String,
) {
    composer::describe_button(composer::ButtonSpec {
        rect,
        action,
        icon: icon.bytes(),
        ink: ink.to_srgba_unmultiplied(),
        fill: fill.map(|c| c.to_srgba_unmultiplied()).unwrap_or_default(),
        circle: fill.is_some(),
        ring: false,
        size: match action {
            1 | 2 => 22.,
            3 => 24.,
            _ => 18.,
        },
        tooltip: tip,
    });
}

pub(super) fn compose(
    app: &mut App,
    chat: &Chat,
    bars: &mut Accessories,
    [x, top, w, height]: [f32; 4],
    review: Option<bool>,
) -> f32 {
    let mut bottom = top + height;
    let locale = app.locale;
    let p = app.palette;
    let label = |s| gettext(locale, s).into_owned();
    let blocked = app.blocklist.contains(&chat.id);
    let recording = app.recording.is_some();
    let mut field = None;
    if let Some((id, selected)) = &app.selection
        && *id == chat.id
    {
        bars.selection(app, chat, selected);
    } else if blocked || !chat.can_send() {
        bars.read_only(app, chat, blocked);
        if recording {
            bars.recording(app);
        }
    } else {
        let unsent_voice = app
            .unsent_voice
            .as_ref()
            .filter(|(owner, _)| owner == &chat.id)
            .map(|(_, samples)| samples.len());
        if recording {
            bars.recording(app);
        } else {
            let clicks = composer::take_clicks(app.composer_owner_key());
            let send_key = keyboard(app, chat, bars);
            let send_click = review.unwrap_or(false) || clicks.contains(&4);
            let edit = app.editing.is_some();
            let ready = !app.composer.trim().is_empty()
                || !app.pending.is_empty()
                || (!edit && unsent_voice.is_some());
            let once = !edit && (app.pending_supports_view_once() || app.pending_view_once);
            let enter_sends = app.settings.enter_sends;
            if app.settings.show_shortcut_hints && review.is_none() {
                let hint_text = if enter_sends {
                    crate::i18n::gettext(
                        app.locale,
                        "Enter sends · Shift+Enter for a new line · *bold* _italic_ ~strike~ · Ctrl+V pastes a picture",
                    )
                } else {
                    crate::i18n::gettext(
                        app.locale,
                        "Ctrl+Enter sends · *bold* _italic_ ~strike~ · Ctrl+V pastes a picture",
                    )
                };
                let hint = crate::ui::keys::label(hint_text.as_ref());
                bottom -= 28.;
                history::hint(history::Hint {
                    row: [x, bottom, w, 28.],
                    close: [x, bottom, 24., 24.],
                    keys: [x + w - 24., bottom, 24., 24.],
                    text: hint,
                    color: p.secondary.to_srgba_unmultiplied(),
                });
            }
            // TextKit reports window points. Return to logical layout units
            // before the host applies the zoom to all controls together.
            let zoom = app.settings.zoom.max(0.1);
            let (used, line) = composer::metrics()
                .map(|(used, line)| (used / zoom, line / zoom))
                .unwrap_or((18., 18.));
            let band = (line + 14.).round().max(36.);
            let inset = ((band - line) / 2.).round().max(0.);
            let h = (used.clamp(line, line * 6.) + 2. * inset).max(band);
            let pill = [x, bottom - h - 6., w, h + 6.];
            CAPSULE.set(Some(pill));
            let center = bottom - 3. - band / 2.;
            let mut left = x + 11.;
            let mut right = x + w - 3.;
            if !edit {
                let plus = [x + 4., center - 17., 34., 34.];
                let smile = [x + 34., center - 17., 34., 34.];
                let tint = |active| if active { p.accent } else { p.secondary };
                button(
                    1,
                    plus,
                    Icon::Plus,
                    tint(app.composer_tools_open),
                    None,
                    label("Attach"),
                );
                button(
                    2,
                    smile,
                    Icon::Smile,
                    tint(app.picker.is_some()),
                    None,
                    label("Emoji, GIFs, and stickers"),
                );
                app.picker_anchor = Some(smile);
                left = smile[0] + smile[2] + COMPOSER_TEXT_GAP;
                if clicks.contains(&1) || app.composer_tools_open {
                    if app.picker.is_some() {
                        app.actions.push(Action::ClosePicker);
                    }
                    if app.composer_tools_open {
                        app.actions.push(Action::SetComposerTools(false));
                    }
                    bars.tools(app, chat, plus);
                }
                if clicks.contains(&2) {
                    app.actions.push(Action::TogglePicker(PickerTab::Emoji));
                }
            }
            if review.is_none() {
                let record = !ready && !edit;
                let (id, icon, tip) = if record {
                    (5, Icon::Mic, "Record a voice message")
                } else {
                    (4, if edit { Icon::Check } else { Icon::Send }, "Send")
                };
                right -= band;
                button(
                    id,
                    [right, center - band / 2., band, band],
                    icon,
                    if ready { p.on_accent } else { p.secondary },
                    Some(if ready { p.accent } else { p.surface }),
                    label(tip),
                );
                if record && clicks.contains(&5) {
                    app.actions.push(Action::StartRecording);
                }
            }
            if once {
                right -= 40.;
                button(
                    3,
                    [right, center - 18., 36., 36.],
                    Icon::ViewOnce,
                    if app.pending_view_once {
                        p.on_accent
                    } else {
                        p.secondary
                    },
                    app.pending_view_once.then_some(p.accent),
                    label("The recipient can open this photo only once, on their phone."),
                );
                if clicks.contains(&3) {
                    app.actions
                        .push(Action::SetPendingViewOnce(!app.pending_view_once));
                }
            }
            let text = [left, pill[1] + 3., (right - left - 8.).max(1.), h];
            composer::place(composer::Placement {
                pill,
                text,
                inset,
                radius: 24.,
                font: COMPOSER_SIZE,
                hint: label(if app.pending.is_empty() {
                    "Type a message"
                } else {
                    "Add a caption"
                }),
                label: label("Message"),
                menu: ["Bold", "Italic", "Strikethrough", "Monospace"].map(label),
                ink: p.text.to_srgba_unmultiplied(),
                dim: p.dim.to_srgba_unmultiplied(),
                accent: p.accent.to_srgba_unmultiplied(),
                enter_sends,
                generation: app.composer_owner_key(),
                ring_width: theme::FOCUS_STROKE_WIDTH,
            });
            field = Some(pill[1]);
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
            if send_key || send_click {
                select(0, 0);
            }
        }
        bars.draft(app, chat, unsent_voice);
    }
    bars.uploads(app, &chat.id);
    bars.layout(x, top, w, field.unwrap_or(bottom))
}
