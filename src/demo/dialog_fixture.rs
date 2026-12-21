//! Headless-only geometry and keyboard probes for the offline tour.
//! AppKit windows never call this. In particular, never decode a second
//! preview or maintain a second cropper for native sticker sheets here.
use super::dialogs::{contact_choices, forward_matches, forwardable};
use egui::{Align, CornerRadius, Frame, Layout, Margin, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::model::{Action, Dialog};
use crate::theme::{self, Icon};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let Some(dialog) = app.dialog.clone() else {
        return;
    };
    if dialog == Dialog::Labels {
        return;
    }
    let palette = app.palette;
    let frame = Frame::new()
        .fill(palette.overlay)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS + 4))
        .inner_margin(Margin::same(if matches!(dialog, Dialog::Forward { .. }) {
            12
        } else {
            22
        }))
        .shadow(palette.modal_shadow());
    let response = egui::Modal::new(egui::Id::unique("dialog"))
        .frame(frame)
        .backdrop_color(palette.shadow)
        .show(ctx, |ui| {
            let width = ui.ctx().content_rect().width();
            ui.set_width(match dialog {
                Dialog::Shortcuts => shortcuts_width(width),
                Dialog::NewChat | Dialog::AddGroupMembers(_) if app.new_group.is_some() => {
                    420.0_f32.min((width - 48.0).max(1.0))
                }
                Dialog::NewChat | Dialog::CreatePoll(_) | Dialog::SendLocation(_) => 420.0,
                Dialog::ExportChat { .. } => 380.0_f32.min((width - 48.0).max(180.0)),
                Dialog::BlockedContacts => 420.0_f32.min((width - 48.0).max(180.0)),
                Dialog::Forward { .. } => (width * 0.6)
                    .clamp(420.0, 760.0)
                    .min((width - 48.0).max(1.0)),
                Dialog::PollResults { .. }
                | Dialog::InteractiveList { .. }
                | Dialog::MessageInfo { .. } => 420.0_f32.min((width - 64.0).max(180.0)),
                _ => 380.0,
            });
            ui.spacing_mut().item_spacing.y = 8.0;
            match dialog {
                Dialog::Shortcuts => shortcuts(app, ui),
                Dialog::NewChat | Dialog::AddGroupMembers(_) if app.new_group.is_some() => {
                    #[cfg(test)]
                    super::new_group::show(app, ui);
                    #[cfg(not(test))]
                    sheet_fixture(app, ui, &dialog);
                }
                Dialog::NewChat => new_chat(app, ui),
                Dialog::Forward { messages, .. } => forward(app, ui, &messages),
                _ => sheet_fixture(app, ui, &dialog),
            }
        });
    if matches!(app.dialog, Some(Dialog::Forward { .. })) {
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("forward-layout", "modal")),
                response.response.rect,
            )
        });
    }
    if response.should_close() {
        app.actions.push(Action::CloseDialog);
    }
}

/// Headless fixtures cannot present an NSAlert. Exercise the same spec, validation
/// and answers as the AppKit sheet, including when driving the offline tour.
fn sheet_fixture(app: &mut App, ui: &mut egui::Ui, dialog: &Dialog) {
    use crate::macos::sheet::{Event, Role};
    let Some(spec) = super::native_dialogs::sheet_spec(app) else {
        return;
    };
    let palette = app.palette;
    if matches!(dialog, Dialog::About) {
        let (logo, _) = ui.allocate_exact_size(egui::Vec2::splat(44.0), Sense::hover());
        theme::mark(ui, logo.center(), 44.0);
    }
    theme::text(ui, &spec.title, theme::semibold(18.0), palette.text);
    let mut event = Event::default();
    for text in spec.paragraphs {
        ui.label(text);
    }
    let mut submit = false;
    for field in spec.fields {
        let id = match (dialog, field.id.as_str()) {
            (Dialog::PairWithPhone, "phone") => egui::Id::unique("pair-phone"),
            (Dialog::NewContact, "1phone") => egui::Id::unique("new-contact-phone"),
            (Dialog::NewContact, "2first") => egui::Id::unique("new-contact-first"),
            (Dialog::NewContact, "3last") => egui::Id::unique("new-contact-last"),
            _ => ui.make_persistent_id(&field.id),
        };
        if !field.disabled
            && ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Enter))
        {
            submit = true;
        }
        // Secure editors keep their value in AppKit. The sheet spec must never
        // contain the typed code, so the headless editor reads the mirrored draft.
        let mut value = match (dialog, field.id.as_str()) {
            (Dialog::UnlockLockedChats, "code") => app.chat_lock_entry.clone(),
            (Dialog::UnlockLockedChats, "confirm") => app.chat_lock_confirm.clone(),
            _ => field.initial,
        };
        ui.add_enabled_ui(!field.disabled, |ui| {
            ui.horizontal(|ui| {
                if let Some(title) = field.remove
                    && ui.button("−").on_hover_text(title).clicked()
                {
                    event.kind = "remove".into();
                    event.row = field.id.clone();
                }
                let response = ui.add(
                    egui::TextEdit::singleline(&mut value)
                        .id(id)
                        .hint_text(field.placeholder)
                        .password(field.secure)
                        .char_limit(2048)
                        .desired_width(f32::INFINITY),
                );
                if matches!(dialog, Dialog::UnlockLockedChats)
                    && field.id == "code"
                    && ui.memory(|memory| memory.focused().is_none())
                {
                    response.request_focus();
                }
                if response.changed() {
                    event.kind = "change".into();
                }
            })
        });
        event.fields.insert(field.id, value);
    }
    for check in spec.checks {
        let mut checked = check.value;
        if ui
            .add_enabled(
                check.enabled,
                egui::Checkbox::new(&mut checked, check.title),
            )
            .changed()
        {
            event.kind = "change".into();
        }
        event.checks.insert(check.id, checked);
    }
    for text in [spec.busy, spec.error, spec.note].into_iter().flatten() {
        theme::paragraph(ui, text, theme::regular(13.0), palette.secondary);
    }
    if let Some(picker) = spec.picker {
        if picker.rows.is_empty() && !picker.empty.is_empty() {
            theme::paragraph(ui, picker.empty, theme::regular(13.0), palette.secondary);
        }
        let height = super::widgets::dialog_scroll_height(ui);
        let area = egui::ScrollArea::vertical()
            .id_salt(&spec.key)
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (index, row) in picker.rows.into_iter().enumerate() {
                    if let Dialog::InteractiveList {
                        chat,
                        message,
                        button,
                    } = dialog
                    {
                        let id = super::conversation::bubble_id(chat, message).with((
                            "interactive-option",
                            *button,
                            index,
                        ));
                        let frame = ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(&row.title);
                            if !row.subtitle.is_empty() {
                                ui.label(&row.subtitle);
                            }
                        });
                        let rect = frame.response.rect;
                        ui.data_mut(|data| data.insert_temp(id, rect));
                        if row.enabled && ui.interact(rect, id, Sense::click()).clicked() {
                            event.kind = "toggle".into();
                            event.row = row.id;
                        }
                        continue;
                    }
                    let frame = ui.horizontal(|ui| {
                        if !picker.action.is_empty()
                            && ui
                                .add_enabled_ui(row.enabled, |ui| {
                                    theme::pill_button(ui, &palette, &picker.action, false)
                                })
                                .inner
                                .clicked()
                        {
                            event.kind = "toggle".into();
                            event.row = row.id.clone();
                        }
                        ui.vertical(|ui| {
                            theme::text(ui, row.title, theme::medium(14.0), palette.text);
                            if !row.subtitle.is_empty() {
                                theme::text(
                                    ui,
                                    row.subtitle,
                                    theme::regular(12.0),
                                    palette.secondary,
                                );
                            }
                        });
                    });
                    if let Dialog::PollResults { chat, message } = dialog
                        && let Ok(index) = row.id.parse::<usize>()
                    {
                        let id = super::conversation::bubble_id(chat, message)
                            .with(("poll-result-option", index));
                        ui.data_mut(|data| data.insert_temp(id, frame.response.rect));
                    }
                }
            });
        if let Dialog::PollResults { chat, message } = dialog {
            let id = super::conversation::bubble_id(chat, message).with("poll-results-viewport");
            ui.data_mut(|data| data.insert_temp(id, area.inner_rect));
        }
        if let Dialog::MessageInfo { chat, message } = dialog {
            let bubble = super::conversation::bubble_id(chat, message);
            ui.ctx().data_mut(|data| {
                data.insert_temp(bubble.with("message-info-viewport"), area.inner_rect);
                data.insert_temp(bubble.with("message-info-content"), area.content_size);
            });
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (index, button) in spec.buttons.iter().enumerate() {
            if ui
                .add_enabled_ui(button.enabled, |ui| {
                    theme::pill_button(ui, &palette, &button.title, button.role == Role::Primary)
                })
                .inner
                .clicked()
                || (submit && button.enabled && button.role == Role::Primary)
            {
                event.kind = "button".into();
                event.index = index;
            }
        }
    });
    if !event.kind.is_empty() {
        super::native_dialogs::answer(app, dialog, &event);
    }
}

fn new_chat(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    title(ui, app, &crate::i18n::gettext(app.locale, "New chat"));
    let width = ui.available_width();
    let search_hint = crate::i18n::gettext(app.locale, "Search contacts");
    let field = egui::Id::unique("new-chat-search");
    // Enter opens the first match the list highlights. It is taken before
    // the field reads the key, so the field does not lose focus first. The
    // matches are worked out after the field, so they include this frame's
    // typing.
    let open_first = !app.new_chat_search.trim().is_empty()
        && ui.memory(|memory| memory.has_focus(field))
        && ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Enter));
    let search = super::widgets::search_field(
        ui,
        app.locale,
        &palette,
        field,
        &mut app.new_chat_search,
        &search_hint,
        width,
    );
    if ui.memory(|memory| memory.focused().is_none()) {
        search.request_focus();
    }
    let needle = crate::util::search_key(app.new_chat_search.trim());
    let contacts = contact_choices(app, &needle);
    let offer_self = app.offers_self(&needle);
    if let Some(contact) = contacts
        .first()
        .filter(|_| open_first && !needle.is_empty())
    {
        let name = app.display_name(&contact.id);
        app.actions.push(Action::StartChat {
            id: contact.id.clone(),
            name,
            dismiss_dialog: true,
        });
    }
    // The list is as tall as its rows, up to the space the dialog has, so a
    // search with few matches gives a short list and many give a full one.
    // Its height comes from this frame's rows, not last frame's size.
    let listed = if contacts.is_empty() && !offer_self {
        1
    } else {
        contacts.len() + usize::from(offer_self)
    };
    let rows = 2 + listed;
    let spacing = ui.spacing().item_spacing.y;
    let content_height = rows as f32 * theme::ROW_HEIGHT + (rows - 1) as f32 * spacing;
    let room = (ui.ctx().content_rect().height() - 280.0).clamp(100.0, 420.0);
    let list_height = content_height.min(room);
    egui::ScrollArea::vertical()
        .id_salt("new-chat-contacts")
        .max_height(list_height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            // New group and Add contact head the list, then "Message
            // yourself", as on the phone.
            let new_group = crate::i18n::gettext(app.locale, "New group");
            if super::chats::action_row(app, ui, Icon::Users, &new_group).clicked() {
                app.actions.push(Action::StartNewGroup);
            }
            let add_contact = crate::i18n::gettext(app.locale, "Add contact");
            if super::chats::action_row(app, ui, Icon::Plus, &add_contact).clicked() {
                app.actions.push(Action::ShowDialog(Dialog::NewContact));
            }
            if offer_self {
                super::chats::self_row(app, ui);
            }
            if contacts.is_empty() && !offer_self {
                // No row is drawn to forget the one scrolled into view last.
                ui.ctx()
                    .data_mut(|data| data.remove::<String>(super::chats::revealed_row_id()));
                theme::text(
                    ui,
                    crate::i18n::gettext(app.locale, "No matching contacts"),
                    theme::regular(13.0),
                    palette.secondary,
                );
            }
            for (index, contact) in contacts.into_iter().enumerate() {
                let selected = index == 0 && !needle.is_empty();
                ui.push_id(&contact.id, |ui| {
                    super::chats::contact_row(app, ui, &contact, selected)
                });
            }
        });
}

/// Draws recipient selection or, for two or more recipients, their
/// confirmation. A single recipient is forwarded to without one.
fn forward(app: &mut App, ui: &mut egui::Ui, messages: &[String]) {
    let palette = app.palette;
    ui.spacing_mut().item_spacing.y = 4.0;
    let height = ui.ctx().content_rect().height();
    ui.set_height(
        (height * 0.8)
            .clamp(300.0, 800.0)
            .min((height - 48.0).max(1.0)),
    );
    let heading = if messages.len() == 1 {
        crate::i18n::gettext(app.locale, "Forward message").into_owned()
    } else {
        crate::i18n::ngettext(
            app.locale,
            "Forward {count} message",
            "Forward {count} messages",
            messages.len() as u32,
        )
        .replace("{count}", &messages.len().to_string())
    };
    title(ui, app, &heading);
    // Lay out the real footer first, upwards from the bottom. Wrapped notes
    // and translated buttons then leave exactly their measured room for the
    // list, rather than relying on a guessed header/footer height.
    let mut footer = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("forward-footer")
            .max_rect(ui.available_rect_before_wrap())
            .layout(Layout::bottom_up(Align::Min)),
    );
    forward_footer(app, &mut footer);
    let footer_rect = footer.min_rect();
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::unique(("forward-layout", "footer")), footer_rect)
    });
    if app.forward_reviewing {
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "Forward to these chats?"),
            theme::medium(14.5),
            palette.text,
        );
        ui.add_space(8.0);
        let list = egui::ScrollArea::vertical()
            .id_salt("forward-review")
            .max_height((footer_rect.top() - ui.cursor().top() - 8.0).max(1.0))
            .min_scrolled_height(0.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for id in &app.forward_recipients {
                    if let Some(chat) = app.chat(id) {
                        theme::text(ui, app.chat_title(chat), theme::regular(14.0), palette.text);
                    }
                }
            });
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("forward-layout", "list")),
                list.inner_rect,
            )
        });
        #[cfg(not(any(test, feature = "demo")))]
        let _ = list;
        return;
    }
    let width = ui.available_width();
    let search = super::widgets::search_field(
        ui,
        app.locale,
        &palette,
        egui::Id::unique("forward-search"),
        &mut app.forward_search,
        crate::i18n::gettext(app.locale, "Search chats").as_ref(),
        width,
    );
    if ui.memory(|memory| memory.focused().is_none()) {
        search.request_focus();
    }
    ui.add_space(4.0);

    let needle = crate::util::search_key(app.forward_search.trim());
    let mut chats: Vec<_> = app
        .chats
        .iter()
        .filter(|chat| forwardable(chat) && !app.blocklist.contains(&chat.id))
        .filter(|chat| forward_matches(&app.chat_title(chat), chat.phone(), &needle))
        .cloned()
        .collect();
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.last_activity));

    let row_height = 52.0;
    let max_height = (footer_rect.top() - ui.cursor().top() - 8.0).max(1.0);
    // With room for one recipient a click swaps it; otherwise a full list
    // takes no more.
    let full = app.forward_limit > 1 && app.forward_recipients.len() >= app.forward_limit;

    let list = egui::ScrollArea::vertical()
        .id_salt("forward-chats")
        .max_height(max_height)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show_rows(ui, row_height, chats.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for chat in &chats[range] {
                let title = app.chat_title(chat);
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
                theme::reveal_focus(&response);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::Button,
                        ui.is_enabled(),
                        app.forward_recipients.contains(&chat.id),
                        &title,
                    )
                });
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique(("forward-recipient", &chat.id)), rect)
                });
                let selected = app.forward_recipients.contains(&chat.id);
                let blocked = full && !selected;
                if ui.is_rect_visible(rect) {
                    if (response.hovered() && !blocked) || selected {
                        super::widgets::dialog_row_highlight(ui, rect, palette.surface_hover);
                    }
                    let check = egui::Rect::from_center_size(
                        pos2(rect.right() - 18.0, rect.center().y),
                        egui::Vec2::splat(20.0),
                    );
                    if super::widgets::round_check(
                        ui, &palette, check, &chat.id, selected, !blocked, &title,
                    ) {
                        app.actions
                            .push(Action::ToggleForwardRecipient(chat.id.clone()));
                    }
                    let avatar = egui::Rect::from_center_size(
                        pos2(rect.left() + 23.0, rect.center().y),
                        egui::Vec2::splat(38.0),
                    );
                    let picture = app.avatar(&chat.id);
                    super::widgets::paint_avatar(
                        ui,
                        &palette,
                        avatar,
                        &title,
                        &chat.id,
                        picture.as_deref(),
                    );
                    let line = super::widgets::line(
                        ui,
                        &title,
                        theme::medium(14.5),
                        palette.text,
                        rect.width() - 90.0,
                        1,
                    );
                    let colour = if blocked {
                        palette.secondary
                    } else {
                        palette.text
                    };
                    line.paint(
                        ui,
                        pos2(rect.left() + 50.0, rect.center().y - line.size().y / 2.0),
                        colour,
                    );
                }
                let response = if blocked {
                    response
                } else {
                    response.on_hover_cursor(egui::CursorIcon::PointingHand)
                };
                if response.clicked() && !blocked {
                    app.actions
                        .push(Action::ToggleForwardRecipient(chat.id.clone()));
                }
            }
            if chats.is_empty() {
                theme::text(
                    ui,
                    crate::i18n::gettext(app.locale, "No writable chats found"),
                    theme::regular(13.5),
                    palette.secondary,
                );
            }
        });
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(("forward-layout", "list")),
            list.inner_rect,
        )
    });
    #[cfg(not(any(test, feature = "demo")))]
    let _ = list;
}

fn forward_footer(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    if app.forward_reviewing {
        ui.horizontal(|ui| {
            if theme::pill_button(
                ui,
                &palette,
                &crate::i18n::gettext(app.locale, "Back"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::BackToForwardSelection);
            }
            if theme::pill_button(
                ui,
                &palette,
                &crate::i18n::gettext(app.locale, "Forward"),
                true,
            )
            .clicked()
            {
                app.actions.push(Action::ConfirmForward);
            }
        });
        return;
    }
    let count = app.forward_recipients.len();
    // Keep the action visible even when the translated count needs truncation.
    let (label, action) = if count > 1 {
        (
            crate::i18n::gettext(app.locale, "Review recipients"),
            Action::ReviewForward,
        )
    } else {
        (
            crate::i18n::gettext(app.locale, "Forward"),
            Action::ConfirmForward,
        )
    };
    ui.horizontal(|ui| {
        let button_width = ui
            .painter()
            .layout_no_wrap(label.to_string(), theme::semibold(13.0), palette.on_accent)
            .size()
            .x
            + 36.0;
        let count_width =
            (ui.available_width() - button_width - ui.spacing().item_spacing.x).max(1.0);
        ui.allocate_ui(vec2(count_width, 20.0), |ui| {
            theme::text(
                ui,
                crate::i18n::ngettext(
                    app.locale,
                    "{count} recipient selected",
                    "{count} recipients selected",
                    count as u32,
                )
                .replace("{count}", &count.to_string()),
                theme::regular(13.5),
                palette.secondary,
            );
        });
        let button = ui
            .add_enabled_ui(count > 0, |ui| {
                theme::pill_button(ui, &palette, &label, true)
            })
            .inner;
        if button.clicked() {
            app.actions.push(action);
        }
    });
    // This UI lays out bottom-up: the note sits above the action row.
    let full = app.forward_limit > 1 && app.forward_recipients.len() >= app.forward_limit;
    let limit = if app.forward_limit == 1 {
        Some(
            crate::i18n::gettext(
                app.locale,
                "Messages forwarded many times can be sent to one chat at a time",
            )
            .into_owned(),
        )
    } else if full {
        Some(
            crate::i18n::ngettext(
                app.locale,
                "You can forward to up to {count} chat",
                "You can forward to up to {count} chats",
                app.forward_limit as u32,
            )
            .replace("{count}", &app.forward_limit.to_string()),
        )
    } else {
        None
    };
    if let Some(limit) = limit {
        ui.add(
            egui::Label::new(
                egui::RichText::new(limit)
                    .font(theme::regular(13.0))
                    .color(palette.secondary),
            )
            .wrap(),
        );
    }
}

fn title(ui: &mut egui::Ui, app: &mut App, label: &str) {
    let palette = app.palette;
    ui.horizontal(|ui| {
        theme::text(ui, label, theme::bold(18.0), palette.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = theme::icon_button(
                ui,
                Icon::X,
                16.0,
                palette.secondary,
                palette.text,
                &crate::i18n::gettext(app.locale, "Close"),
            );
            if matches!(app.dialog, Some(Dialog::Forward { .. })) {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::unique(("forward-layout", "close")), close.rect)
                });
            }
            if close.clicked() {
                app.actions.push(Action::CloseDialog);
            }
        });
    });
    ui.add_space(4.0);
}

/// The shortcuts dialog's width with its two columns, and with one.
const SHORTCUTS_WIDE: f32 = 920.0;
const SHORTCUTS_NARROW: f32 = 540.0;
/// The space between the two columns.
const SHORTCUTS_GUTTER: f32 = 32.0;

/// How wide the shortcuts dialog is in a window `window` wide: two columns
/// where they fit, one otherwise, and never wider than the window.
fn shortcuts_width(window: f32) -> f32 {
    let room = window - 64.0;
    if room >= SHORTCUTS_WIDE {
        SHORTCUTS_WIDE
    } else {
        SHORTCUTS_NARROW.min(room).max(180.0)
    }
}

/// One shortcut: its keys in a column `keys_width` wide, then what it does,
/// wrapped in the room that is left.
fn shortcut_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    keys_width: f32,
    keys: &str,
    what: &str,
) {
    ui.horizontal_top(|ui| {
        let rest = (ui.available_width() - keys_width - ui.spacing().item_spacing.x).max(60.0);
        ui.allocate_ui_with_layout(vec2(keys_width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(keys_width);
            theme::text(
                ui,
                super::keys::label(keys),
                theme::semibold(13.0),
                palette.text,
            );
        });
        ui.allocate_ui_with_layout(vec2(rest, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(rest);
            theme::paragraph(ui, what, theme::regular(13.0), palette.secondary);
        });
    });
}

fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    title(
        ui,
        app,
        &crate::i18n::gettext(app.locale, "Keyboard shortcuts"),
    );
    // Reserve enough width for the longest shortcut before laying out the rows.
    let keys_width = super::keys::SHORTCUTS
        .iter()
        .map(|(keys, _)| {
            ui.painter()
                .layout_no_wrap(
                    super::keys::label(keys),
                    theme::semibold(13.0),
                    egui::Color32::WHITE,
                )
                .size()
                .x
        })
        .fold(0.0, f32::max)
        .ceil();
    // Two columns in a window wide enough for them; whatever the window
    // still cannot show scrolls, so the title and the close button stay.
    let width = ui.available_width();
    let columns = if width >= SHORTCUTS_WIDE { 2 } else { 1 };
    let column = (width - SHORTCUTS_GUTTER * (columns - 1) as f32) / columns as f32;
    let per_column = super::keys::SHORTCUTS.len().div_ceil(columns);
    let height = (ui.ctx().content_rect().height() - 190.0).max(120.0);
    egui::ScrollArea::vertical()
        .id_salt("shortcuts")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = SHORTCUTS_GUTTER;
                for rows in super::keys::SHORTCUTS.chunks(per_column) {
                    ui.allocate_ui_with_layout(
                        vec2(column, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(column);
                            ui.spacing_mut().item_spacing = vec2(18.0, 8.0);
                            for (keys, what) in rows {
                                shortcut_row(
                                    ui,
                                    &palette,
                                    keys_width,
                                    keys,
                                    &super::keys::does(locale, what),
                                );
                            }
                        },
                    );
                }
            });
        });
    ui.add_space(12.0);
    // The hint bar's × hides it; this brings it back.
    let mut hints = app.settings.show_shortcut_hints;
    if ui
        .checkbox(
            &mut hints,
            crate::i18n::gettext(app.locale, "Show shortcut hints under the message box"),
        )
        .changed()
    {
        app.actions.push(Action::SetShortcutHints(hints));
    }
}
