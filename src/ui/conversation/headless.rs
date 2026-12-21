//! Geometry fixture for egui's windowless interaction tests.
//! The app and the interactive demo always present rows through AppKit.
use super::*;

/// The headless shape assertions need a texture for the displayed frame only.
pub(crate) enum FixtureFrame {
    Ready(egui::TextureHandle),
    Pending,
    Unavailable,
}

pub(crate) fn fixture_playback(ctx: &egui::Context) -> std::sync::Arc<animation::Playback> {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<std::sync::Arc<animation::Playback>>(egui::Id::unique(
            "headless-playback",
        ))
        .clone()
    })
}

pub(crate) fn fixture_animation(
    ui: &egui::Ui,
    path: &std::path::Path,
    rect: egui::Rect,
    animate: bool,
) -> FixtureFrame {
    let ctx = ui.ctx();
    let playback = fixture_playback(ctx);
    match playback.frame(
        path,
        ui.is_rect_visible(rect),
        animate,
        ctx.cumulative_frame_nr(),
        |delay| ctx.request_repaint_after(delay),
    ) {
        animation::Frame::Ready(image) => FixtureFrame::Ready(ctx.load_texture(
            "headless-frame",
            crate::bounded_image::texture_image((*image).clone()),
            egui::TextureOptions::LINEAR,
        )),
        animation::Frame::Pending => FixtureFrame::Pending,
        animation::Frame::Unavailable => FixtureFrame::Unavailable,
    }
}

pub(super) struct View<'a> {
    pub(super) menu: MenuView<'a>,
    pub(super) loaded: &'a [Message],
    pub(super) me: Option<&'a str>,
    pub(super) auto_download: bool,
    pub(super) account_receipts_off: bool,
    pub(super) poll_voting: &'a HashSet<(ChatId, String)>,
    /// Whether this chat is selecting whole messages.
    pub(super) selecting: bool,
    pub(super) anchor: Option<&'a str>,
    /// Open this message's context menu (`App::open_message_menu`).
    pub(super) open_menu: Option<&'a str>,
    /// Active pins of this chat, for the notices in the transcript.
    pub(super) pin_notices: &'a [crate::archive::Pinned],
    pub(super) reaction: Option<&'a str>,
    /// The reaction picker was opened from the message's context menu.
    pub(super) reaction_menu: bool,
    pub(super) keyboard_navigation: &'a std::cell::Cell<bool>,
    pub(super) avatars: &'a HashMap<String, Option<PathBuf>>,
    pub(super) contacts: &'a HashMap<String, crate::model::Contact>,
    /// Animate media only while this window is active.
    pub(super) animate: bool,
    /// The motion photo of this chat whose clip plays.
    pub(super) motion_playing: Option<&'a str>,
    pub(super) video: &'a crate::video::Player,
    pub(super) copy_rows: Option<&'a std::sync::Mutex<Vec<crate::transcript::Row>>>,
    /// How far this chat's downloading attachments have got, by message.
    pub(super) download_progress: Option<&'a HashMap<String, u8>>,
}

impl<'a> std::ops::Deref for View<'a> {
    type Target = MenuView<'a>;

    fn deref(&self) -> &Self::Target {
        &self.menu
    }
}

pub(super) fn draw(
    app: &mut App,
    ui: &mut egui::Ui,
    chat: &Chat,
    under: f32,
    field_bottom: Option<f32>,
    (keyboard, focus_list, mut reveal): (bool, bool, bool),
) {
    let list_id = messages_list_id(&chat.id);
    let palette = app.palette;
    // Taken up front: `names_or` below borrows the rest of `app` for the
    // whole function, so a pending scroll must come out before that.
    let pending_scroll = app.scroll_page.take();
    // A scroll gesture that began over the messages stays with them when
    // the pointer drifts off (#274), taken here for the same reason.
    let carried = app.scroll_route.take(crate::app::ScrollPane::Messages);
    // An explicit jump (Ctrl+End, or the return-to-bottom button) must reach
    // the bottom even while a message bubble retains keyboard focus.
    let scroll_forced = std::mem::take(&mut app.scroll_to_bottom_forced);
    // Check out the conversation while drawing rows and collecting actions.
    let mut conversation = app.conversations.remove(&chat.id).unwrap_or_default();
    // The row the reader was looking at when older history was asked for, and
    // whether that page is still on its way.
    let keep_place = conversation.keep_place.clone();
    let awaiting_older = conversation.loading_older || conversation.fetching_phone;
    // The list's items are its rows: an album is one.
    let starts = row_starts(&conversation.messages, app.selecting_in(&chat.id));
    let total = starts.len();
    // The current message: the one the cursor names, or the newest when it
    // names none, or a message that is gone. An album's item stands for its
    // row, which its first item draws.
    let cursor = app
        .message_cursor
        .get(&chat.id)
        .and_then(|id| {
            conversation
                .messages
                .iter()
                .position(|message| &message.id == id)
        })
        .map(|index| starts[row_of(&starts, index)])
        .or(starts.last().copied());
    let cursor_id = cursor.map(|index| conversation.messages[index].id.clone());
    let typing = app.typing_in(&chat.id);
    let mut avatars = HashMap::new();
    let mut senders = HashSet::new();
    if shows_sender_pictures(chat) {
        senders.extend(
            conversation
                .messages
                .iter()
                .filter(|message| !message.from_me)
                .map(|message| message.sender.clone()),
        );
        // A typing participant may not have a visible message.
        senders.extend(typing.iter().map(|(id, _, _)| id.clone()));
    }
    // Reaction-only participants and our own picture appear in the popup in
    // direct chats too, where message-sender avatars are not drawn.
    senders.extend(
        conversation
            .messages
            .iter()
            .flat_map(|message| &message.reactions)
            .map(|reaction| {
                if reaction.from_me {
                    app.me.clone().unwrap_or_else(|| reaction.sender.clone())
                } else {
                    reaction.sender.clone()
                }
            }),
    );
    for sender in senders {
        let picture = app.avatar(&sender);
        avatars.insert(sender, picture);
    }
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let keyboard_navigation = std::cell::Cell::new(false);
    // The list's name says whose messages it holds. Built only while a screen
    // reader is attached, like the rows' labels, once the list's node exists.
    let list_label =
        || crate::a11y::messages_list_label(app.locale, &app.chat_title(chat), chat.is_group());
    let view = View {
        menu: MenuView {
            palette,
            locale: app.locale,
            chat,
            connected: app.link.is_connected(),
            interactive_pending: &app.interactive_sending,
            starred: app.stars.get(&chat.id),
            pins: app.pins.get(&chat.id),
            reaction_emoji: &app.settings.reaction_emoji,
            names_or: &names_or,
            mention_names: &mention_names,
            now: crate::util::now(),
            player: &app.player,
            voice_speed: app.voice_speed_in(Some(&chat.id)),
        },
        loaded: &conversation.messages,
        me: app.me.as_deref(),
        auto_download: app.account().settings.auto_download,
        account_receipts_off: app.account_receipts_off,
        poll_voting: &app.poll_voting,
        selecting: app
            .selection
            .as_ref()
            .is_some_and(|(selected_chat, _)| *selected_chat == chat.id),
        anchor: if conversation.loading_older || conversation.fetching_phone {
            None
        } else {
            app.scroll_anchor.as_deref()
        },
        open_menu: app
            .open_message_menu
            .as_ref()
            .filter(|(menu_chat, _)| *menu_chat == chat.id)
            .map(|(_, message)| message.as_str()),
        pin_notices: app
            .chat_pins
            .get(&chat.id)
            .map_or(&[][..], |rows| rows.as_slice()),
        reaction: app
            .reaction_target
            .as_ref()
            .filter(|(id, _)| id == &chat.id)
            .map(|(_, message)| message.as_str()),
        reaction_menu: app.reaction_beside_menu,
        keyboard_navigation: &keyboard_navigation,
        avatars: &avatars,
        contacts: &app.contacts,
        animate: app.window_focused,
        motion_playing: app
            .motion_playing
            .as_ref()
            .filter(|(playing, _)| *playing == chat.id)
            .map(|(_, message)| message.as_str()),
        video: &app.video,
        // Whole-message exports are already formatted. Do not let the
        // text-selection annotator reinterpret them as drawn body text.
        copy_rows: (!app.selection.as_ref().is_some_and(|(id, _)| *id == chat.id))
            .then_some(app.copy_rows.as_ref()),
        download_progress: app.download_progress.get(&chat.id),
    };
    let mut actions = Vec::new();
    let mut anchored = false;
    // The first unread message is the count-th incoming one from the end.
    let divider = app
        .unread_divider
        .as_ref()
        .filter(|divider| divider.chat == chat.id)
        .and_then(|divider| {
            unread_divider_message(&conversation.messages, divider.count)
                .map(|message| (message.id.clone(), divider.count, divider.placed))
        });
    let mut divider_placed = false;
    let selection: Option<Vec<String>> = app
        .selection
        .as_ref()
        .filter(|(selected_chat, _)| *selected_chat == chat.id)
        .map(|(_, ids)| ids.clone());
    // A sweep over messages (#246) follows the pointer while the button is
    // held, whichever row took the press, and ends on release.
    let sweep = app
        .sweep
        .as_ref()
        .filter(|sweep| sweep.chat == chat.id)
        .map(|sweep| (sweep.anchor.clone(), sweep.to.clone()));
    if app.sweep.is_some() && (sweep.is_none() || !ui.input(|input| input.pointer.primary_down())) {
        actions.push(Action::EndSweep);
    }
    let sweep = sweep.filter(|_| ui.input(|input| input.pointer.primary_down()));
    let sweep_pointer = ui.input(|input| input.pointer.latest_pos());
    // The row under the pointer: the last laid-out row whose top it is
    // below, or the first one when it is above them all.
    let mut swept_to: Option<&str> = None;
    let mut first_row: Option<&str> = None;
    let scroll_to_bottom =
        app.scroll_to_bottom && divider.as_ref().is_none_or(|(.., placed)| *placed);
    // Stuck to the end as the frame starts: whatever the reader did before is
    // behind them, so reaching the top again takes a move of their own.
    let stuck_to_end = app.scroll_to_bottom;
    // The message a quote or search result jumped to flashes once in view.
    let jump = app
        .jump_highlight
        .clone()
        .filter(|jump| jump.chat == chat.id);
    let jump_since = std::cell::Cell::new(jump.as_ref().and_then(|jump| jump.since));
    let time = ui.input(|input| input.time);
    // Do not animate programmatic scrolling. Pending animations can delay a
    // later request to reach the end. Keyboard page, Home, and End scrolls
    // ease by applying small instant steps each frame instead (`KeyScroll`).
    let mut edge_scrolled_up = false;
    // egui must see both selection endpoints and the text between them, not
    // the entire history. Keep that span plus nearby rows laid out, so a
    // selection does not remeasure distant rows and move the view.
    let text_selection_id =
        ui.make_persistent_id(("message-text-selection", &app.account().id, &chat.id));
    let has_text_selection = ui
        .ctx()
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .is_some_and(|plugin| plugin.lock().has_selection());
    // Only paint behind the glass. A press there belongs to the window or
    // header controls, even if the pointer later crosses into the messages.
    let list = ui.available_rect_before_wrap();
    let message_area = list.with_min_y(list.top() + under);
    let (pressed, extending, drag_frame, origin) = ui.input(|input| {
        (
            input.pointer.primary_pressed(),
            input.modifiers.shift,
            (input.pointer.primary_down() || input.pointer.primary_released()),
            input.pointer.press_origin(),
        )
    });
    let mut text_selection = ui
        .ctx()
        .data(|data| data.get_temp::<TextSelectionRows>(text_selection_id));
    if !has_text_selection || (pressed && !extending) {
        text_selection = None;
    }
    if pressed
        && let Some(origin) = origin.filter(|origin| message_area.contains(*origin))
        && let Some(row) = conversation.messages.iter().find(|row| {
            ui.ctx().data(|data| {
                data.get_temp::<Rect>(text_selection_id.with(&row.id))
                    .is_some_and(|rect| rect.contains(origin))
            })
        })
    {
        match &mut text_selection {
            Some(span) if extending => span.extent.clone_from(&row.id),
            _ => {
                text_selection = Some(TextSelectionRows {
                    anchor: row.id.clone(),
                    extent: row.id.clone(),
                })
            }
        }
    }
    let selected_rows = text_selection.as_ref().and_then(|span| {
        let anchor = conversation
            .messages
            .iter()
            .position(|row| row.id == span.anchor)?;
        let extent = conversation
            .messages
            .iter()
            .position(|row| row.id == span.extent)?;
        Some((anchor, anchor.min(extent)..=anchor.max(extent)))
    });
    if selected_rows.is_none() {
        text_selection = None;
    }
    // Jumps and first unread-divider placement need exact absolute positions.
    // Normal reading and text selection retain virtualization.
    let layout_width = ui.available_width();
    let lay_out_all = view.anchor.is_some() || divider.as_ref().is_some_and(|(.., placed)| !placed);
    let pass = ui.ctx().cumulative_pass_nr();
    let redo = ui.ctx().current_pass_index() > 0;
    let mut rows = std::mem::take(&mut conversation.rows);
    // Forget rows that left the conversation, such as deleted messages.
    if rows.len() > conversation.messages.len() * 2 + 64 {
        let ids: HashSet<&str> = conversation
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        rows.retain(|id, _| ids.contains(id.as_str()));
    }
    // How far rows entirely above the viewport grew this frame. The offset
    // follows, so what the reader looks at stays put while rows scrolled past
    // are measured for the first time.
    let mut grew_above = 0.0;
    // The first row's top this frame, and the row named by `keep_place`, kept
    // so older history inserted above the reader can be compensated exactly.
    let mut first_row_top: Option<(String, f32)> = None;
    let mut keep_top = None;
    let mut keep_drawn_top = None;
    // Whether this pass put the reader back on the row older history pushed
    // down, so the stale offset below must not ask for the next page again.
    let mut held_place = false;
    // The offset the message list is about to load, the distance a Home
    // scroll still has to cover: the same id the `ScrollArea` below loads.
    // `.id_salt()` hashes its salt into an `IdSalt` before combining it with
    // the `Ui`'s id, so the salt must go through the same `IdSalt::new` here
    // to land on the same id.
    let scroll_id = ui.make_persistent_id(egui::IdSalt::new(("messages", &chat.id)));
    let scroll_state = egui::scroll_area::State::load(ui.ctx(), scroll_id);
    // Where the list's first row was drawn last frame, before any older page
    // this frame put new rows above it.
    let first_top_id = scroll_id.with("first-row-top");
    let first_top = ui
        .ctx()
        .data(|data| data.get_temp::<(String, f32)>(first_top_id));
    // Where the row the reader is looking at was drawn last frame. A bubble
    // is the steadier reference: a day chip above it may come or go with the
    // page.
    let keep_before = keep_place.as_ref().and_then(|id| {
        ui.ctx()
            .data(|data| data.get_temp::<egui::Rect>(bubble_id(&chat.id, id).with("rect")))
    });
    // The list has not been shown before: it starts at the top.
    let first_show = scroll_state.is_none();
    let offset = scroll_state.map_or(0.0, |state| state.clamped_offset().y);
    // A keyboard scroll under way stops for a jump to a message, for the
    // reaction bar, which holds the view still, and for a wheel or trackpad
    // turn over the message list, before it takes another step.
    let mut key_scroll = conversation.key_scroll.take();
    let list = ui.available_rect_before_wrap();
    // The list itself: one Tab stop over the whole message view, created
    // before the rows so their nodes can hang from its node. It senses no
    // pointer input. Asked for by a shortcut, it takes focus here, while it
    // is drawn, so focus never names a node missing from this frame's tree.
    if focus_list {
        ui.memory_mut(|memory| memory.request_focus(list_id));
    }
    let list_response = accessibility::container(ui, list_id, list, list_label, total);
    let list_focused = list_response.has_focus();
    // Both below only after keyboard navigation, as for a focused bubble.
    // Arriving in the list shows where its current message is.
    if list_response.gained_focus() && keyboard {
        reveal = true;
    }
    // A reader moving through the list keeps the view where they are: an
    // automatic pin to the newest message must not pull it away.
    if list_focused && keyboard {
        keyboard_navigation.set(true);
    }
    // Except on the newest message the keys took the view to the true
    // bottom (`App::cursor_followed`), or in a list with no cursor of its
    // own, which stands on the newest: there the pin holds as it does after
    // the return-to-bottom button, so new messages are followed.
    let hold_bottom = list_focused
        && keyboard
        && app.message_cursor.get(&chat.id).is_none_or(|id| {
            app.cursor_followed
                .as_ref()
                .is_some_and(|(followed_chat, followed)| {
                    *followed_chat == chat.id && followed == id
                })
        });
    let mut active_row = None;
    let mut cursor_drawn = false;
    let wheel_over_list = ui.input(|input| {
        (input.smooth_scroll_delta.y != 0.0
            || input
                .raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. })))
            && input
                .pointer
                .hover_pos()
                .is_some_and(|pos| list.contains(pos))
    });
    // The reaction bar holds the view still.
    let carried = if view.reaction.is_some() {
        0.0
    } else {
        carried
    };
    if view.anchor.is_some() || view.reaction.is_some() || wheel_over_list || carried != 0.0 {
        key_scroll = None;
    }
    let key_duration = ui.style().scroll_animation.duration.max;
    // A key scroll starts one frame back, so it moves on its first frame and
    // a held key's repeats, which restart it, never stall it.
    let key_start = time - f64::from(ui.input(|input| input.stable_dt.min(0.1)));
    let mut pinned = false;
    let mut visible_day = None;
    // A pending stick-to-bottom adjustment may already have changed the stored
    // offset since the last paint. Start a text drag at the offset the user saw,
    // and let edge scrolling move it instead of snapping away from the pointer.
    let selection_offset = (pressed && text_selection.is_some())
        .then(|| {
            ui.ctx()
                .data(|data| data.get_temp::<f32>(text_selection_id.with("painted-offset")))
        })
        .flatten();
    let scroll = egui::ScrollArea::vertical();
    // Rows above the view that changed height last pass moved it here.
    let scroll = match super::super::widgets::take_scroll_offset(ui.ctx(), scroll_id) {
        Some(kept) => scroll.vertical_scroll_offset(kept.y),
        None => scroll,
    };
    let scroll = if let Some(offset) = selection_offset {
        scroll.vertical_scroll_offset(offset)
    } else {
        scroll
    };
    let output = scroll
        .id_salt(("messages", &chat.id))
        .auto_shrink([false, false])
        .stick_to_bottom(view.reaction.is_none() && !(text_selection.is_some() && drag_frame))
        .scroll_source(if view.reaction.is_some() {
            egui::scroll_area::ScrollSource::NONE
        } else {
            Default::default()
        })
        .animated(false)
        .show(ui, |ui| {
            // Scroll while selecting near an edge. `scroll_with_delta` also
            // releases stick-to-bottom; setting the offset directly does not.
            let viewport = ui.clip_rect();
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    text_selection_id.with("painted-offset"),
                    (viewport.top() - ui.max_rect().top()).max(0.0),
                );
            });
            let visible = viewport.intersect(message_area);
            *app.selection_view.lock().unwrap_or_else(|p| p.into_inner()) = Some(visible);
            if carried != 0.0 {
                ui.scroll_with_delta_animation(
                    vec2(0.0, carried),
                    egui::style::ScrollAnimation::none(),
                );
            }
            // Keep ordinary conversation-space clicks useful: after reading,
            // the next keystroke should go straight to the composer. Register
            // this before the message controls so text, links, media, and
            // selection interactions remain in front of the background.
            let background = ui.interact(
                viewport,
                ui.scope_id().with(("message-background", &chat.id)),
                Sense::click(),
            );
            // Only a drag that has moved past a click, such as selecting
            // text, scrolls; a click near an edge does not.
            let held_inside = ui.input(|input| {
                input.pointer.primary_down()
                    && input.pointer.is_decidedly_dragging()
                    && input.pointer.press_origin().is_some_and(|origin| {
                        visible.contains(origin) && origin.x < visible.right() - 16.0
                    })
            });
            if view.reaction.is_none()
                && held_inside
                && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
            {
                let delta = edge_scroll(pointer.y, visible.top(), visible.bottom());
                if delta != 0.0 {
                    if delta < 0.0 {
                        edge_scrolled_up = true;
                    }
                    key_scroll = None;
                    ui.scroll_with_delta_animation(
                        vec2(0.0, -delta),
                        egui::style::ScrollAnimation::none(),
                    );
                    ui.ctx().request_repaint();
                }
            }
            // A chat shorter than the view sits at its bottom, next to the
            // composer, as on WhatsApp: the space above it is what the
            // messages left free last frame.
            let natural_id = scroll_id.with("natural-height");
            let natural = ui.ctx().data(|data| data.get_temp::<f32>(natural_id));
            // The spacing after the filler is part of the space it takes.
            let filler = bottom_filler(viewport.height(), natural, ui.spacing().item_spacing.y);
            // While a button is held (a sweep, a text selection, a click),
            // the rows stay where the pointer found them: a sweep turns the
            // composer into the selection bar, and the view's new height
            // would otherwise move every row under the pointer.
            let filler_id = scroll_id.with("filler");
            let held = ui.input(|input| input.pointer.any_down());
            let filler = match ui.ctx().data(|data| data.get_temp::<f32>(filler_id)) {
                Some(kept) if held => kept,
                _ => filler,
            };
            ui.ctx()
                .data_mut(|data| data.insert_temp(filler_id, filler));
            if filler > 0.0 {
                ui.add_space(filler);
            }
            let side = if palette.bubbles == theme::BubbleStyle::Messages {
                MESSAGES_SIDE_MARGIN
            } else {
                WHATSAPP_SIDE_MARGIN
            };
            let measured = Frame::new()
                .inner_margin(Margin::symmetric(side, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Keep scroll metrics, keyboard navigation and the last row
                    // above the editor. Only paint farther while scrolling.
                    if let Some(bottom) = field_bottom {
                        ui.set_clip_rect(viewport.with_max_y(bottom.max(viewport.bottom())));
                    }
                    // Every row lays out in the view's width, never in the
                    // width a row before it grew the list to: a row wider than
                    // the view would otherwise carry every row after it to its
                    // right edge, own messages and voice notes off screen
                    // (#1368). Both edges come from here, since a wide own
                    // row moves the left one out too.
                    let row_width = ui.available_width();
                    let row_left = ui.max_rect().left();
                    let view_rect = |ui: &egui::Ui| {
                        ui.available_rect_before_wrap()
                            .with_min_x(row_left)
                            .with_max_x(row_left + row_width)
                    };
                    ui.spacing_mut().item_spacing.y = 3.0;
                    if under > 0.0 {
                        ui.add_space(under);
                    }
                    top_of_history(ui, view.locale, &palette, &conversation);
                    let mut previous: Option<&Message> = None;
                    let mut day_separator_top = f32::NEG_INFINITY;
                    // The pin notices still to place, in time order. Each one
                    // sits above the first message that came after it, so the
                    // row it belongs to carries its height.
                    let notices = pin_notices_in_time_order(view.pin_notices);
                    let mut placed = 0;
                    // Rows within a few viewports of the screen are laid out
                    // and their height remembered, so scrolling finds them
                    // measured before they show.
                    let margin = (viewport.height() * 3.0).max(600.0);
                    for (message_index, message) in conversation.messages.iter().enumerate() {
                        let index = message_index;
                        // WhatsApp marks every item in a media album with the
                        // same parent id. Only its first item owns a row; the
                        // remaining consecutive items are painted in that row.
                        if selection.is_none()
                            && album_continues(&conversation.messages, message_index)
                        {
                            rows.insert(
                                message.id.clone(),
                                RowHeight {
                                    height: 0.0,
                                    pass: Some(pass),
                                },
                            );
                            previous = Some(message);
                            continue;
                        }
                        let album = selection
                            .is_none()
                            .then(|| album_run(&conversation.messages, message_index))
                            .flatten();
                        let row_contains = |id: &str| {
                            message.id == id
                                || album.is_some_and(|items| items.iter().any(|item| item.id == id))
                        };
                        let row_is_anchor = view.anchor.is_some_and(row_contains);
                        let before = ui.cursor().top();
                        if previous.is_none() {
                            first_row_top = Some((message.id.clone(), before));
                        }
                        if keep_place.as_deref() == Some(message.id.as_str()) {
                            keep_top = Some(before);
                        }
                        let new_day = previous.is_none_or(|previous| {
                            crate::util::day_key(previous.timestamp)
                                != crate::util::day_key(message.timestamp)
                        });
                        if new_day {
                            day_separator_top = before + 8.0;
                        }
                        let here = notices_above(&notices[placed..], message.timestamp);
                        let known = rows.get(&message.id).copied();
                        let height = known.map_or_else(
                            || estimated_height(message, layout_width, new_day, here),
                            |row| row.height,
                        );
                        // A pass redone after the offset followed rows that
                        // grew keeps to the rows it laid out before (and any
                        // now on screen): measuring rows the shift brought
                        // into range would move the view once more.
                        let reach = if redo
                            && known
                                .and_then(|row| row.pass)
                                .is_none_or(|last| last + 1 != pass)
                        {
                            0.0
                        } else {
                            margin
                        };
                        let near = before + height >= viewport.top() - reach
                            && before <= viewport.bottom() + reach;
                        let selected = selected_rows.as_ref().is_some_and(|(anchor, span)| {
                            span.contains(&index)
                                || (drag_frame
                                    && if index < *anchor {
                                        before + height >= viewport.top() - margin
                                    } else {
                                        before <= viewport.bottom() + margin
                                    })
                        });
                        if !lay_out_all && !near && !selected {
                            // The body rect of a row that just left the
                            // layout marks where it last was, not where it is.
                            if known
                                .is_some_and(|row| row.pass.is_some_and(|last| last + 1 == pass))
                            {
                                let id = bubble_id(&chat.id, &message.id).with("body");
                                ui.ctx().data_mut(|data| {
                                    data.remove::<Rect>(id);
                                    data.remove::<Rect>(text_selection_id.with(&message.id));
                                });
                            }
                            ui.add_space(height);
                            if known.is_none() {
                                rows.insert(message.id.clone(), RowHeight { height, pass: None });
                            }
                            previous = Some(message);
                            continue;
                        }
                        // A row laid out again after a skip still has the
                        // rect it last had on screen, where other rows are
                        // now. The bubble registers its click targets from
                        // it, so drop it rather than let it take their clicks.
                        if known.is_none_or(|row| row.pass.is_none_or(|last| last + 1 < pass)) {
                            let id = bubble_id(&chat.id, &message.id).with("rect");
                            ui.ctx().data_mut(|data| data.remove::<Rect>(id));
                        }
                        if sweep.is_some() || (text_selection.is_some() && drag_frame) {
                            first_row.get_or_insert(message.id.as_str());
                            if sweep_pointer.is_some_and(|pointer| pointer.y >= before) {
                                swept_to = Some(message.id.as_str());
                            }
                        }
                        // One scope per row so its Ui id can carry the row's
                        // accessible node. A scope adds no spacing of its own:
                        // the row's items keep the spacing they had in the
                        // parent, and the parent adds the usual gap after it.
                        let notices_before = placed;
                        // Its node is an item of the list's node, not of the
                        // scroll area's containers in between, and keeps its
                        // id while rows above it come and go from the layout.
                        let current = cursor == Some(index);
                        // A row laid out only because a jump or the divider
                        // lays out every row, far from the view, is laid out
                        // hidden: it is off screen whatever this frame
                        // scrolls to, and its widgets' accessible nodes,
                        // thousands in a long chat, would only slow this
                        // frame and the screen reader taking it in. The row
                        // jumped to, the divider's and the current one stay
                        // shown, so the list can name the current one. Selected
                        // rows stay visible to egui so it retains off-screen
                        // endpoints and the text between them.
                        let hidden = !near
                            && !selected
                            && !current
                            && !row_is_anchor
                            && divider.as_ref().is_none_or(|(id, ..)| !row_contains(id));
                        let builder = accessibility::row_builder(
                            ui,
                            message_row_id(&chat.id, &message.id),
                            list_id,
                        )
                        .max_rect(view_rect(ui));
                        let row = ui.scope_builder(
                            if hidden { builder.invisible() } else { builder },
                            |ui| {
                                if new_day {
                                    ui.add_space(8.0);
                                    ui.vertical_centered(|ui| {
                                        widgets::chip(
                                            ui,
                                            &palette,
                                            &crate::util::day_label(app.locale, message.timestamp),
                                        );
                                    });
                                    ui.add_space(4.0);
                                }
                                for _ in 0..here {
                                    let Some(notice) = notices.get(placed) else {
                                        break;
                                    };
                                    pin_notice(ui, &palette, view.locale, view.names_or, notice);
                                    placed += 1;
                                }
                                if let Some((id, count, placed)) = &divider
                                    && row_contains(id)
                                {
                                    ui.add_space(6.0);
                                    let label = crate::i18n::ngettext(
                                        app.locale,
                                        "{} unread message",
                                        "{} unread messages",
                                        *count,
                                    )
                                    .replace("{}", &count.to_string());
                                    let response = ui
                                        .vertical_centered(|ui| widgets::chip(ui, &palette, &label))
                                        .inner;
                                    if !placed && view.anchor.is_none() {
                                        // Clear of the header that may lie over the top.
                                        ui.scroll_to_rect(
                                            response.rect.with_min_y(response.rect.top() - under),
                                            Some(Align::Min),
                                        );
                                        divider_placed = true;
                                    }
                                    ui.add_space(4.0);
                                }
                                let show_sender = shows_sender_pictures(chat)
                                    && !message.from_me
                                    && (new_day
                                        || previous
                                            .is_none_or(|previous| !same_run(previous, message)));
                                // The first message of a run from one side, as the
                                // phone draws it: a little apart, with a tail.
                                let first_in_run = new_day
                                    || previous.is_none_or(|previous| !same_run(previous, message));
                                // Messages curls its tail under a run's last bubble.
                                // The sender's picture: beside the first message of a
                                // run in WhatsApp's style, beside the last in Messages.
                                let show_avatar = if palette.bubbles == theme::BubbleStyle::Messages
                                {
                                    shows_sender_pictures(chat)
                                        && !message.from_me
                                        && last_of_run(&conversation.messages, index)
                                } else {
                                    show_sender
                                };
                                let tailed = if palette.bubbles == theme::BubbleStyle::Messages {
                                    last_bubble_of_run(&palette, &conversation.messages, index)
                                } else {
                                    first_in_run
                                };
                                if first_in_run && !new_day && previous.is_some() {
                                    ui.add_space(RUN_GAP);
                                }
                                let flash = jump
                                    .as_ref()
                                    .filter(|jump| row_contains(&jump.message))
                                    .map(|_| {
                                        (ui.painter().add(egui::Shape::Noop), ui.cursor().top())
                                    });
                                // While selecting, every row gains a check box in a
                                // column on the left and a band behind it, as in
                                // WhatsApp Web, painted under the row once its height
                                // is known.
                                let band = selection.as_ref().map(|_| {
                                    (ui.painter().add(egui::Shape::Noop), ui.cursor().top())
                                });
                                let response = if selection.is_some() {
                                    ui.horizontal_top(|ui| {
                                        ui.add_space(SELECT_GUTTER);
                                        ui.vertical(|ui| {
                                            bubble(
                                                ui,
                                                &view,
                                                message,
                                                album,
                                                RunPlace {
                                                    show_sender,
                                                    show_avatar,
                                                    tailed,
                                                },
                                                &mut actions,
                                            )
                                        })
                                        .inner
                                    })
                                    .inner
                                } else {
                                    bubble(
                                        ui,
                                        &view,
                                        message,
                                        album,
                                        RunPlace {
                                            show_sender,
                                            show_avatar,
                                            tailed,
                                        },
                                        &mut actions,
                                    )
                                };
                                if keep_place.as_deref() == Some(message.id.as_str())
                                    && let Some(rect) = ui.ctx().data(|data| {
                                        data.get_temp::<egui::Rect>(
                                            bubble_id(&chat.id, &message.id).with("rect"),
                                        )
                                    })
                                {
                                    keep_drawn_top = Some(rect.top());
                                }
                                if let Some((slot, top)) = flash {
                                    if row_is_anchor && response.is_some() {
                                        jump_since.set(Some(time));
                                    }
                                    let strength = jump_since
                                        .get()
                                        .map_or(0.0, |since| JumpHighlight::strength(time - since));
                                    if strength > 0.0 {
                                        // Behind the row, across the whole message
                                        // view, like WhatsApp's.
                                        let band = Rect::from_x_y_ranges(
                                            viewport.x_range(),
                                            top - 3.0..=ui.min_rect().bottom() + 3.0,
                                        );
                                        ui.painter().set(
                                            slot,
                                            egui::Shape::rect_filled(
                                                band,
                                                0.0,
                                                palette.accent.gamma_multiply(0.22 * strength),
                                            ),
                                        );
                                    }
                                    if jump_since.get().is_some() {
                                        crate::motion::request_frame(ui.ctx());
                                    }
                                }
                                if let (Some(selected), Some(response), Some((slot, top))) =
                                    (&selection, &response, band)
                                {
                                    let checked = selected.contains(&message.id);
                                    let selectable = crate::app::can_select(&message.content);
                                    // While selecting, a click anywhere on the row picks
                                    // the message: its check box, text, links and media,
                                    // and the strip beside it, from one edge of the view
                                    // to the other (#241). Registered after the row, so
                                    // it takes those clicks, and drags, which sweep
                                    // messages rather than text (#246).
                                    // Half the gap to each neighbour, so the space
                                    // between rows picks one of them too.
                                    let row = Rect::from_x_y_ranges(
                                        viewport.x_range(),
                                        top..=ui.min_rect().bottom(),
                                    )
                                    .expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0));
                                    // A voice message's player keeps working, so
                                    // one can be heard without losing the
                                    // selection (#1054): the row picks around its
                                    // controls, never over them. The player drew
                                    // them earlier this frame and left their rect,
                                    // so where the pick reaches never depends on
                                    // where the pointer was a frame ago, and a
                                    // press arriving with the move onto the
                                    // controls still reaches them.
                                    let controls = ui
                                        .ctx()
                                        .data(|data| {
                                            data.get_temp::<Rect>(player_controls_id(
                                                &chat.id,
                                                &message.id,
                                            ))
                                        })
                                        .map(|controls| controls.intersect(row))
                                        .filter(|controls| selectable && controls.is_positive());
                                    let pick_id = bubble_id(&chat.id, &message.id).with("pick");
                                    let sense = if selectable {
                                        Sense::click_and_drag()
                                    } else {
                                        Sense::hover()
                                    };
                                    let pick = match controls {
                                        None => ui.interact(row, pick_id, sense),
                                        Some(controls) => {
                                            let (left, rest) =
                                                row.split_left_right_at_x(controls.left());
                                            let (middle, right) =
                                                rest.split_left_right_at_x(controls.right());
                                            let (above, rest) =
                                                middle.split_top_bottom_at_y(controls.top());
                                            let (_, below) =
                                                rest.split_top_bottom_at_y(controls.bottom());
                                            // The left piece keeps the row's id, so focus,
                                            // the keyboard and the menu stay on it.
                                            [right, above, below]
                                                .into_iter()
                                                .enumerate()
                                                .filter(|(_, piece)| piece.is_positive())
                                                .fold(
                                                    ui.interact(left, pick_id, sense),
                                                    |pick, (i, piece)| {
                                                        pick | ui.interact(
                                                            piece,
                                                            pick_id.with(i),
                                                            sense,
                                                        )
                                                    },
                                                )
                                        }
                                    };
                                    let fill = if checked {
                                        palette.accent.gamma_multiply(0.16)
                                    } else if pick.hovered() {
                                        palette.text.gamma_multiply(0.05)
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    ui.painter()
                                        .set(slot, egui::Shape::rect_filled(row, 0.0, fill));
                                    // Beside the bubble as drawn this frame: the
                                    // response carries the rect it had the frame before.
                                    let drawn = ui
                                        .ctx()
                                        .data(|data| {
                                            data.get_temp::<Rect>(
                                                bubble_id(&chat.id, &message.id).with("rect"),
                                            )
                                        })
                                        .unwrap_or(response.rect);
                                    let check = Rect::from_center_size(
                                        pos2(
                                            ui.max_rect().left() + SELECT_BOX / 2.0,
                                            drawn.center().y,
                                        ),
                                        Vec2::splat(SELECT_BOX),
                                    );
                                    // Only forwardable messages get a box.
                                    if selectable {
                                        select_box(ui, &palette, check, checked);
                                        if pick.has_focus()
                                            && ui.ctx().data(|data| {
                                                data.get_temp::<bool>(theme::keyboard_focus_id())
                                                    .unwrap_or(false)
                                            })
                                        {
                                            keyboard_navigation.set(true);
                                        }
                                        theme::reveal_focus(&pick);
                                        theme::focus_outline(ui, pick.id, check.expand(3.0), 4.0);
                                        pick.widget_info(|| {
                                            let sender = if message.from_me {
                                                crate::i18n::gettext(view.locale, "You")
                                                    .into_owned()
                                            } else {
                                                (view.names_or)(
                                                    &message.sender,
                                                    message.sender_name.as_deref(),
                                                )
                                            };
                                            let summary: String = message
                                                .content
                                                .summary_in(view.locale)
                                                .chars()
                                                .take(120)
                                                .collect();
                                            let label = crate::i18n::gettext(
                                                view.locale,
                                                "Select message from {sender}, {time}: {summary}",
                                            )
                                            .replace("{sender}", &sender)
                                            .replace(
                                                "{time}",
                                                &crate::util::moment_stamp(
                                                    view.locale,
                                                    message.timestamp,
                                                ),
                                            )
                                            .replace("{summary}", &summary);
                                            egui::WidgetInfo::selected(
                                                egui::Role::CheckBox,
                                                pick.enabled(),
                                                checked,
                                                label,
                                            )
                                        });
                                        #[cfg(any(test, feature = "demo"))]
                                        ui.ctx().data_mut(|data| {
                                            data.insert_temp(
                                                bubble_id(&chat.id, &message.id).with("check"),
                                                check,
                                            );
                                        });
                                    }
                                    if pick.drag_started() {
                                        actions.push(Action::SweepMessages {
                                            anchor: message.id.clone(),
                                            to: message.id.clone(),
                                        });
                                    }
                                    let keyboard_clicked = (pick.clicked() && pick.has_focus()
                                        || response.clicked() && response.has_focus())
                                        && ui.input(|input| {
                                            input.raw.events.iter().any(|event| {
                                                matches!(
                                                    event,
                                                    egui::Event::Key {
                                                        key: egui::Key::Enter,
                                                        pressed: true,
                                                        ..
                                                    }
                                                )
                                            })
                                        });
                                    theme::focus_outline(ui, response.id, check.expand(3.0), 4.0);
                                    let popup = egui::Popup::menu(&pick)
                                        .open_memory(
                                            if pick.secondary_clicked() || keyboard_clicked {
                                                Some(egui::SetOpenCommand::Bool(true))
                                            } else {
                                                None
                                            },
                                        )
                                        .frame(widgets::menu_frame(&palette));
                                    let popup = if keyboard_clicked {
                                        popup.at_position(row.left_top() + vec2(12.0, 8.0))
                                    } else {
                                        popup.at_pointer_fixed()
                                    };
                                    popup.show(|ui| {
                                        selection_menu(
                                            ui,
                                            &view,
                                            &conversation.messages,
                                            selected,
                                            &mut actions,
                                        );
                                    });
                                    if selectable
                                        && !keyboard_clicked
                                        && (response.clicked() || pick.clicked())
                                    {
                                        let shift = ui.input(|input| input.modifiers.shift);
                                        actions.push(if shift {
                                            Action::SelectRange(message.id.clone())
                                        } else {
                                            Action::ToggleSelected(message.id.clone())
                                        });
                                    }
                                } else if let Some(response) = &response
                                    && response.clicked()
                                    && ui.input(|input| input.modifiers.command)
                                    && crate::app::can_select(&message.content)
                                {
                                    // Ctrl-click (Command-click on macOS) starts a selection.
                                    actions.push(Action::SelectMessage(message.id.clone()));
                                }
                                if current && let Some(response) = &response {
                                    // The list's focus ring goes around its
                                    // current message, the bubble only, as a
                                    // focused bubble's own ring does.
                                    if list_focused {
                                        theme::focus_outline(ui, list_id, response.rect, 10.0);
                                    }
                                    if reveal {
                                        // As `theme::reveal_focus`: at once, with
                                        // room for the ring.
                                        let mut target = response.clone();
                                        target.rect = target.rect.expand(4.0);
                                        target.scroll_to_me_animation(
                                            None,
                                            egui::style::ScrollAnimation::none(),
                                        );
                                    }
                                }
                                if let Some(response) = response
                                    && row_is_anchor
                                {
                                    response.scroll_to_me(Some(Align::Center));
                                    anchored = true;
                                }
                                ui.unique_id()
                            },
                        );
                        // Built only while a screen reader is attached; the
                        // probe returns None when AccessKit is off, so idle
                        // frames pay nothing for the label.
                        if ui.ctx().accesskit_node_builder(row.inner, |_| ()).is_some() {
                            let sender = if message.from_me {
                                crate::i18n::gettext(view.locale, "You").into_owned()
                            } else {
                                (view.names_or)(&message.sender, message.sender_name.as_deref())
                            };
                            // The same text the bubble draws as its body or caption.
                            let text = match &message.content {
                                Content::Text { text, .. } | Content::Interactive { text, .. } => {
                                    Some(text)
                                }
                                Content::Image { caption, .. }
                                | Content::Video { caption, .. }
                                | Content::Document { caption, .. } => caption.as_ref(),
                                _ => None,
                            };
                            let text = text.map_or_else(String::new, |text| {
                                markup::plain(text, &mentions_of(&view, message))
                            });
                            // An album row reads as its bubble draws it: the
                            // items, every member's quote and reactions, and the
                            // footer of its last member.
                            let members = album.unwrap_or(std::slice::from_ref(message));
                            let last = members.last().unwrap_or(message);
                            // A call reads the title its bubble draws, which
                            // depends on who placed it.
                            let body = if let Some(members) = album {
                                album_label(&view, members)
                            } else {
                                match super::super::calls::Entry::of(message) {
                                    Some(entry) => {
                                        crate::a11y::call_description(view.locale, &entry)
                                    }
                                    None => crate::a11y::content_description(
                                        view.locale,
                                        &message.content,
                                        &text,
                                    ),
                                }
                            };
                            let day = new_day
                                .then(|| crate::util::day_label(view.locale, message.timestamp));
                            // The pin notices this row drew above the message.
                            let pin_notices: Vec<String> = notices[notices_before..placed]
                                .iter()
                                .map(|notice| {
                                    pin_notice_label(view.locale, notice, &|id, hint| {
                                        crate::a11y::without_push_marker(&(view.names_or)(id, hint))
                                            .to_owned()
                                    })
                                })
                                .collect();
                            let unread = divider.as_ref().is_some_and(|(id, ..)| row_contains(id));
                            let quoted = members.iter().find_map(|member| member.quoted.as_ref());
                            let reply = quoted.map(|quoted| {
                                (
                                    quoted_sender_name(
                                        &view,
                                        quoted,
                                        &crate::i18n::gettext(view.locale, "You"),
                                    ),
                                    markup::plain(
                                        &quote_preview(&view, quoted),
                                        &quote_mentions(&view, quoted),
                                    ),
                                )
                            });
                            let all_reactions: Vec<_> = members
                                .iter()
                                .flat_map(|member| member.reactions.iter().cloned())
                                .collect();
                            let reactions = crate::a11y::reaction_counts(&all_reactions);
                            // The ticks the bubble shows: a read receipt hidden
                            // while ours are off reads as delivered, as drawn.
                            let status = last
                                .from_me
                                .then(|| {
                                    crate::a11y::status_word(
                                        view.locale,
                                        shown_delivery(&view, last),
                                    )
                                })
                                .flatten();
                            let time = crate::util::clock(last.timestamp);
                            // Whether the file is there to open, still coming, or why not;
                            // in an album, the first item that is not there yet.
                            let attachment = members.iter().find_map(|member| {
                                crate::a11y::attachment_state(
                                    view.locale,
                                    &member.content,
                                    download_starts_by_itself(&member.content, view.auto_download),
                                )
                            });
                            let label = crate::a11y::message_label(
                                view.locale,
                                &crate::a11y::MessageLabel {
                                    day: day.as_deref(),
                                    notices: &pin_notices,
                                    unread,
                                    sender: &sender,
                                    body: &body,
                                    time: &time,
                                    status: status.as_deref(),
                                    reply_to: reply
                                        .as_ref()
                                        .map(|(name, text)| (name.as_str(), text.as_str())),
                                    forwarded: message.forwarded,
                                    edited: last.edited,
                                    starred: view.starred.is_some_and(|ids| ids.contains(&last.id)),
                                    pinned: view.pins.is_some_and(|ids| ids.contains(&last.id)),
                                    reactions: &reactions,
                                    attachment: attachment.as_deref(),
                                },
                            );
                            accessibility::mark_row(
                                ui.ctx(),
                                row.inner,
                                label,
                                row_of(&starts, index),
                                total,
                                row.response.rect,
                            );
                        }
                        // Laid out this pass, so its node is in this pass's
                        // tree and may be the list's active descendant.
                        if current {
                            active_row = Some(row.inner);
                            cursor_drawn = true;
                        }
                        let measured = ui.cursor().top() - before;
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                text_selection_id.with(&message.id),
                                Rect::from_min_max(
                                    pos2(viewport.left(), before),
                                    pos2(viewport.right(), before + measured),
                                ),
                            );
                        });
                        if visible_day.is_none()
                            && before + measured > viewport.top()
                            && before < viewport.bottom()
                        {
                            visible_day = Some((message.timestamp, day_separator_top));
                        }
                        if before + height <= viewport.top() {
                            grew_above += measured - height;
                        }
                        rows.insert(
                            message.id.clone(),
                            RowHeight {
                                height: measured,
                                pass: Some(pass),
                            },
                        );
                        previous = Some(message);
                    }
                    if let Some(row) = active_row {
                        ui.ctx().accesskit_node_builder(list_id, |node| {
                            node.set_active_descendant(row.accesskit_id());
                        });
                    }
                    if let Some((anchor, to)) = &sweep
                        && let Some(row) = swept_to.or(first_row)
                        && row != to
                    {
                        actions.push(Action::SweepMessages {
                            anchor: anchor.clone(),
                            to: row.to_owned(),
                        });
                    }
                    if drag_frame
                        && sweep_pointer.is_some()
                        && let Some(span) = &mut text_selection
                        && let Some(row) = swept_to.or(first_row)
                    {
                        span.extent = row.to_owned();
                    }
                    // A pin made after the newest message keeps its notice at
                    // the end of the transcript. Like the rows, these lay out
                    // in the view's width, not one a row before them grew.
                    for notice in &notices[placed..] {
                        let rect = view_rect(ui);
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            pin_notice(ui, &palette, view.locale, view.names_or, notice);
                        });
                    }
                    if !typing.is_empty() {
                        let rect = view_rect(ui);
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            typing_bubble(ui, &view, &typing);
                        });
                    }
                    ui.add_space(4.0);
                    // An explicit jump (Ctrl+End, or the return-to-bottom
                    // button) wins over a message bubble's retained keyboard
                    // focus; other triggers still defer to it, so an
                    // automatic pin does not pull the view away from what a
                    // keyboard-navigating reader is looking at.
                    if scroll_to_bottom
                        && (scroll_forced || hold_bottom || !keyboard_navigation.get())
                        && view.reaction.is_none()
                    {
                        ui.scroll_to_rect_animation(
                            Rect::from_min_size(ui.cursor().min, Vec2::ZERO),
                            None,
                            egui::style::ScrollAnimation::none(),
                        );
                        pinned = true;
                    }
                })
                .response
                .rect
                .height();
            if natural.is_none_or(|natural| (natural - measured).abs() > 0.5) {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(natural_id, measured));
                ui.ctx().request_repaint();
            }
            if background.clicked() {
                actions.push(Action::FocusComposer);
            }
            // A keyboard PgUp/PgDn/Home/End scroll moves by the next slice of
            // its eased distance each frame, as an instant scroll: relative
            // steps compose with the row-height compensation below, and
            // `scroll_with_delta` releases stick-to-bottom like edge-scroll
            // above. An instant jump to the end this frame wins over it.
            if pinned {
                key_scroll = None;
            } else if let Some(kind) = pending_scroll
                && view.reaction.is_none()
            {
                // A repeated page key adds a page to the distance left, so a
                // held key keeps moving; anything else starts over.
                let page = match kind {
                    Scroll::PageUp => viewport.height() * 0.9,
                    Scroll::PageDown => -(viewport.height() * 0.9),
                    Scroll::Top | Scroll::Bottom => 0.0,
                };
                let left = key_scroll
                    .filter(|scroll| scroll.kind == kind)
                    .map_or(0.0, |scroll| scroll.remaining);
                key_scroll = Some(KeyScroll::new(kind, left + page, key_start, key_duration));
            }
            if let Some(scroll) = &mut key_scroll {
                let fraction = scroll.advance(time);
                let step = match scroll.kind {
                    Scroll::PageUp | Scroll::PageDown => {
                        let step = scroll.remaining * fraction;
                        scroll.remaining -= step;
                        step
                    }
                    Scroll::Top => offset * fraction,
                    // Measured again every frame, so messages that arrive
                    // on the way are included.
                    Scroll::Bottom => {
                        -(ui.min_rect().bottom() - viewport.bottom()).max(0.0) * fraction
                    }
                };
                ui.scroll_with_delta_animation(
                    vec2(0.0, step),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
        });
    app.scroll_route
        .place(crate::app::ScrollPane::Messages, output.inner_rect);
    ui.ctx().data_mut(|data| match text_selection {
        Some(span) => {
            data.insert_temp(text_selection_id, span);
        }
        None => {
            data.remove::<TextSelectionRows>(text_selection_id);
        }
    });
    sticky_date(ui, &palette, app.locale, chat, &output, visible_day);
    let at_bottom = output.state.clamped_offset().y + output.inner_rect.height()
        >= output.content_size.y - 24.0;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            scroll_metrics_id(&chat.id),
            (output.state.clamped_offset().y, output.inner_rect.height()),
        );
        #[cfg(test)]
        data.insert_temp(
            scroll_metrics_id(&chat.id).with("bounds"),
            (
                output.id,
                (output.content_size.y - output.inner_rect.height()).max(0.0),
            ),
        );
    });
    // Keep the view at the end while initial content expands, until the user
    // scrolls with the wheel, trackpad, or scrollbar.
    let bar = Rect::from_min_max(
        pos2(output.inner_rect.right() - 16.0, output.inner_rect.top()),
        output.inner_rect.right_bottom(),
    );
    let reader_scrolled = ui.input(|input| {
        input.smooth_scroll_delta.y != 0.0
            || input
                .raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
            || (input.pointer.primary_down()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| bar.contains(pos)))
    });
    let complete = conversation.complete;
    let loading = conversation.loading_older;
    let fetching = conversation.fetching_phone;
    let fetching_explicit = conversation.phone_explicit;
    let exhausted = conversation.phone_exhausted;
    // Older history that landed above the transcript keeps the reader's
    // place: the page pushed the message they were reading down, so the
    // offset follows it by the same height. Its bubble is the reference, so
    // the day chip above it may come or go with the page without moving it;
    // a row skipped far from the view falls back to its row top, which its
    // space still places.
    if app.scroll_anchor.is_some() {
        // A jump of the reader's own wins over holding the previous place.
        conversation.keep_place = None;
    } else if let Some(id) = &keep_place {
        // The page landed once something came before the row that was first
        // last frame: a still-waiting request leaves it first.
        let landed = first_top
            .as_ref()
            .is_some_and(|(first_id, _)| first_id == id)
            && first_row_top
                .as_ref()
                .is_some_and(|(first_id, _)| first_id != id);
        if landed {
            if let (Some(before), Some(now)) = (keep_before, keep_drawn_top) {
                grew_above = now - before.top();
            } else if let (Some((_, was)), Some(now)) = (&first_top, keep_top) {
                grew_above = now - was;
            }
            held_place = grew_above.abs() >= 0.5;
            conversation.keep_place = None;
        } else if complete && !awaiting_older {
            // At the very start of the history there is nothing left to hold.
            conversation.keep_place = None;
        }
    }
    conversation.rows = rows;
    // Keep the rows on screen where they were when rows above them changed
    // height, unless this frame scrolled on purpose (to the end, a jump, or
    // the divider) or sticks to the end, where egui keeps the offset anyway.
    // Home targets an absolute offset (0), so it is skipped while Home
    // scrolls, rather than pushing the offset away from the top; PgUp/PgDn
    // steps are relative and still get it. The pass is redone at the new
    // offset, so the shift never shows.
    if grew_above.abs() >= 0.5
        && !lay_out_all
        && !scroll_to_bottom
        && !at_bottom
        && key_scroll.is_none_or(|scroll| scroll.kind != Scroll::Top)
    {
        let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
        let kept = output.state.clamped_offset();
        let moved = vec2(kept.x, (kept.y + grew_above).clamp(0.0, max_offset));
        super::super::widgets::scroll_offset_later(ui.ctx(), output.id, moved);
        ui.ctx()
            .request_discard("transcript rows above the viewport changed height");
    }
    // Where the first row drew this frame, for the frame older history lands
    // in: the row the reader was looking at is the one to hold in place.
    ui.ctx().data_mut(|data| match first_row_top {
        Some((id, top)) => {
            data.insert_temp(first_top_id, (id, top));
        }
        None => {
            data.remove::<(String, f32)>(first_top_id);
        }
    });
    // A jump to the end moves the offset only after the rows were painted at
    // the old one. On a chat's first showing that is the top of its first
    // page, which would flash for a frame before the end; redo the pass at
    // the end instead.
    if first_show && pinned && !redo && (output.state.clamped_offset().y - offset).abs() >= 0.5 {
        ui.ctx().request_discard("scrolled to the end");
    }
    // The reader moved the view this frame, as opposed to the program placing
    // it (the end, the unread divider, a jump, a page landing above).
    let moved_now = reader_scrolled
        || wheel_over_list
        || carried != 0.0
        || edge_scrolled_up
        || pending_scroll.is_some()
        || key_scroll.is_some();
    if moved_now {
        conversation.reader_moved = true;
    } else if stuck_to_end {
        conversation.reader_moved = false;
    }
    let reader_moved = conversation.reader_moved;
    if reader_scrolled {
        key_scroll = None;
    }
    if let Some(scroll) = key_scroll
        && scroll.done()
    {
        key_scroll = None;
        if scroll.kind == Scroll::Bottom {
            // Keep later messages pinned, as Ctrl+End already does.
            app.scroll_to_bottom = true;
        }
    }
    conversation.key_scroll = key_scroll;
    app.conversations
        .insert(chat.id.clone(), std::mem::take(&mut conversation));
    app.at_bottom = at_bottom;
    if app.scroll_to_bottom
        && (reader_scrolled || (keyboard_navigation.get() && !scroll_forced && !hold_bottom))
    {
        app.scroll_to_bottom = false;
    }
    if divider_placed {
        if let Some(divider) = app
            .unread_divider
            .as_mut()
            .filter(|divider| divider.chat == chat.id)
        {
            divider.placed = true;
        }
        app.scroll_to_bottom = false;
    }
    if let Some(jump) = &mut app.jump_highlight
        && jump.chat == chat.id
    {
        jump.since = jump_since.get();
        if jump
            .since
            .is_some_and(|since| time - since > JumpHighlight::DURATION)
        {
            app.jump_highlight = None;
        }
    }
    if anchored {
        app.scroll_anchor = None;
        // The message the reader jumped to wins over the unread divider,
        // which would otherwise scroll away from it on the next frame.
        if let Some(divider) = app
            .unread_divider
            .as_mut()
            .filter(|divider| divider.chat == chat.id)
        {
            divider.placed = true;
        }
    } else if let Some(anchor) = app.scroll_anchor.clone()
        && !loading
        && !fetching
        && !app
            .conversations
            .get(&chat.id)
            .is_some_and(|c| c.message(&anchor).is_some())
        && app
            .conversations
            .get(&chat.id)
            .is_none_or(|c| c.complete || !c.messages.is_empty())
    {
        // Keep the anchor when the first page is still loading. Event::Messages
        // will request it again.
        app.scroll_anchor = None;
    }
    // egui's focus, not the response's: that one also asks for the window's
    // focus, and the list keeps its place while the window is away.
    app.messages_focused = ui.memory(|memory| memory.has_focus(list_id));
    // A current message too far away to be laid out is reached as a jump is:
    // the anchor lays out every row and centres it. Its node exists only
    // from then on, so it becomes the active descendant then, not now. The
    // pass is redone at once for it: a frame whose focused list names no
    // active descendant has a screen reader announce the list itself, then
    // the message.
    if reveal
        && !cursor_drawn
        && app.scroll_anchor.is_none()
        && let Some(id) = cursor_id
    {
        app.scroll_anchor = Some(id);
        ui.ctx()
            .request_discard("lay out the current message far from the view");
    }
    // At the top, load more from the archive and then the phone. Short chats
    // request more immediately.
    let fits = output.content_size.y <= output.inner_rect.height() + 1.0;
    let near_top = output.state.clamped_offset().y < 80.0;
    // Only a transcript the reader scrolled up through is their ask; a short
    // chat, one still on its way to the end, or one the unread divider left
    // near its top (#1375) is not.
    let explicit = near_top && !fits && !scroll_to_bottom && reader_moved;
    // A reader reaching the top while an automatic request waits claims it.
    let claim = fetching && explicit && !fetching_explicit;
    if !held_place
        && (near_top || fits)
        && ((!complete && !loading) || (complete && (!fetching || claim) && !exhausted))
    {
        actions.push(Action::LoadOlder {
            chat: chat.id.clone(),
            explicit,
        });
    }
    app.actions.extend(actions);
    if edge_scrolled_up {
        // Scrolling up releases stick-to-bottom.
        app.scroll_to_bottom = false;
    }
    // Show a return-to-bottom button while reading older messages.
    if !at_bottom {
        let rect = output.inner_rect;
        let center = pos2(rect.right() - 34.0, rect.bottom() - 34.0);
        let button = Rect::from_center_size(center, Vec2::splat(40.0));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(button)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        let unread = app.chat(&chat.id).map_or(0, |chat| chat.unread);
        // It floats over the messages: a soft shadow lifts it off them.
        child.painter().add(
            egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: palette.lift_shadow(),
            }
            .as_shape(button, CornerRadius::same(20)),
        );
        if theme::circle_button(
            &mut child,
            Icon::ArrowDown,
            40.0,
            palette.overlay,
            palette.surface_hover,
            palette.text,
            crate::i18n::gettext(app.locale, "Newest message").as_ref(),
        )
        .clicked()
        {
            app.actions.push(Action::ScrollToBottom);
        }
        if unread > 0 {
            widgets::badge(
                ui,
                &palette,
                pos2(center.x + 14.0, center.y - 16.0),
                unread,
                false,
            );
        }
    }
}
/// Group-message avatar size.
const SENDER_AVATAR: f32 = 28.0;

pub(super) const BODY_SIZE: f32 = widgets::MESSAGE_TEXT_SIZE;

/// Extra space above the first message of a run from one side. With the
/// list's 3 points between rows, runs stand 8 points apart and a run's
/// bubbles 3, Messages' own spacing on the Mac
/// (`CKUIBehaviorMac.balloonNonContiguousSpace` and
/// `balloonContiguousSpace`).
const RUN_GAP: f32 = 5.0;

/// How much of the transcript's width a bubble may take in the Messages
/// style (`CKUIBehaviorMac.balloonMaxWidthPercent`), and in WhatsApp's.
const MESSAGES_WIDTH_SHARE: f32 = 0.65;

const WHATSAPP_WIDTH_SHARE: f32 = 0.72;

/// The transcript's side margin in the Messages style: Messages' 11 points
/// (`CKUIBehaviorMac.minTranscriptMarginInsets`) plus the 5 points beside
/// each balloon's body that its tail curls into, at FS Whats's text size.
const MESSAGES_SIDE_MARGIN: i8 = 17;

/// The transcript's side margin in WhatsApp's style.
const WHATSAPP_SIDE_MARGIN: i8 = 18;

/// Room around a Messages bubble's contents: Messages' 12 points beside its
/// text and 7 above and below (`CKUIBehaviorMac.textBalloonPillContentInsets`)
/// at FS Whats's text size, 13.4 and 7.8, rounded.
const MESSAGES_BUBBLE_MARGIN: Margin = Margin {
    left: 13,
    right: 13,
    top: 8,
    bottom: 8,
};

/// The side of a selecting row's check box, and the column that holds it.
const SELECT_BOX: f32 = 18.0;

const SELECT_GUTTER: f32 = SELECT_BOX + 14.0;

/// How far `message`'s attachment download has got, once the worker has said.
fn download_fraction(view: &View<'_>, message: &Message) -> Option<f32> {
    let percent = view.download_progress?.get(&message.id)?;
    Some(f32::from(*percent) / 100.0)
}

/// A row height to assume for a message that has not been laid out yet. Rows
/// near the viewport are always measured, and a change in the height of a row
/// above the viewport moves the scroll offset with it, so this only shapes the
/// scrollbar until the reader scrolls near the row.
pub(super) fn estimated_height(
    message: &Message,
    width: f32,
    new_day: bool,
    notices: usize,
) -> f32 {
    // Bubbles take at most 72% of the transcript, and 560 points.
    let bubble = ((width * 0.72).min(560.0) - 20.0).max(40.0);
    let text_rows = |text: &str| {
        let per_row = bubble / 7.5;
        (text.chars().count() as f32 / per_row).ceil().max(1.0)
    };
    let caption_rows = |caption: &Option<String>| {
        caption
            .as_deref()
            .map_or(0.0, |caption| text_rows(caption) * 19.0)
    };
    let body = match &message.content {
        Content::Text { text, preview } => {
            text_rows(text) * 19.0 + if preview.is_some() { 60.0 } else { 0.0 }
        }
        Content::Interactive { text, .. } => text_rows(text) * 19.0 + 60.0,
        Content::Image { caption, .. } | Content::Video { caption, .. } => {
            200.0 + caption_rows(caption)
        }
        Content::Document {
            file_name, caption, ..
        } => {
            // A long name takes a second line before it is cut.
            let per_row = (attachment_name_width(bubble) / 7.5).max(1.0);
            let name_rows = (file_name.chars().count() as f32 / per_row)
                .ceil()
                .clamp(1.0, ATTACHMENT_NAME_ROWS as f32);
            70.0 + (name_rows - 1.0) * 19.0 + caption_rows(caption)
        }
        Content::Sticker { .. } => 140.0,
        Content::Audio { .. } => 60.0,
        Content::DisappearingTimer { .. } => 0.0,
        _ => 40.0,
    };
    // Bubble padding, the sender line, and the row spacing, plus the date
    // chip above the first message of a day, and any pin notice this row
    // carries.
    40.0 + body + if new_day { 36.0 } else { 0.0 } + notices as f32 * PIN_NOTICE_HEIGHT
}

/// The pins the transcript places, oldest first. `chat_pins` hands them over
/// newest first, and a notice belongs above the first message that came after
/// its pin, so the list goes back into time order before it is placed.
pub(super) fn pin_notices_in_time_order(
    rows: &[crate::archive::Pinned],
) -> Vec<crate::archive::Pinned> {
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(|row| row.pinned_at);
    sorted
}

/// How many notices, from the front of the list, belong above a message that
/// arrived at `timestamp`.
pub(super) fn notices_above(notices: &[crate::archive::Pinned], timestamp: i64) -> usize {
    notices
        .iter()
        .take_while(|notice| notice.pinned_at <= timestamp)
        .count()
}

/// The notice a pin leaves in the transcript, where the pin happened, as the
/// phone shows it.
fn pin_notice(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    names: &dyn Fn(&str, Option<&str>) -> String,
    row: &crate::archive::Pinned,
) {
    let label = pin_notice_label(locale, row, names);
    ui.vertical_centered(|ui| {
        widgets::chip(ui, palette, &label);
    });
}

/// The words a pin notice shows: who pinned it, or a neutral line when the
/// archive does not say.
pub(super) fn pin_notice_label(
    locale: crate::i18n::Locale,
    row: &crate::archive::Pinned,
    names: &dyn Fn(&str, Option<&str>) -> String,
) -> String {
    if row.pinner.by_me {
        return crate::i18n::gettext(locale, "You pinned a message").to_string();
    }
    if row.pinner.sender.is_empty() {
        return crate::i18n::gettext(locale, "A message was pinned").to_string();
    }
    crate::i18n::gettext(locale, "{} pinned a message")
        .replace("{}", &names(&row.pinner.sender, None))
}

/// What one pin notice takes in the transcript: the chip and its spacing.
const PIN_NOTICE_HEIGHT: f32 = 32.0;

/// How long the sticky date stays after the transcript stops moving.
const STICKY_DATE_HOLD: f64 = 1.0;

/// How long the sticky date takes to fade out.
const STICKY_DATE_FADE: f32 = 0.25;

/// Keeps the first visible message's date at the top of the transcript once
/// its day separator has scrolled away, while the reader scrolls: it fades
/// out a moment after the transcript stops moving, as on the phone.
/// Following new messages at the bottom does not count as scrolling.
fn sticky_date<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    chat: &Chat,
    output: &egui::scroll_area::ScrollAreaOutput<R>,
    visible_day: Option<(i64, f32)>,
) {
    let id = egui::Id::unique(("visible-message-date", &chat.id));
    let ctx = ui.ctx().clone();
    let now = ui.input(|input| input.time);
    let offset = output.state.clamped_offset().y;
    let viewport = output.inner_rect;
    let at_bottom = offset + viewport.height() >= output.content_size.y - 24.0;
    let (last_offset, was_at_bottom, mut moved_at) = ctx
        .data(|data| data.get_temp::<(f32, bool, f64)>(id))
        .unwrap_or((offset, at_bottom, f64::NEG_INFINITY));
    if (offset - last_offset).abs() > 0.5 && !(at_bottom && was_at_bottom) {
        moved_at = now;
    }
    ctx.data_mut(|data| data.insert_temp(id, (offset, at_bottom, moved_at)));
    let since = now - moved_at;
    let scrolling = since < STICKY_DATE_HOLD;
    if scrolling {
        // One wake-up for the moment the fade begins; the fade itself
        // repaints through `animate_bool` and stops once it is done.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(STICKY_DATE_HOLD - since));
    }
    // It appears at once when scrolling starts and fades only on the way out.
    let fade = if scrolling { 0.0 } else { STICKY_DATE_FADE };
    let opacity = ctx.animate_bool_with_time(id, scrolling, fade);
    let Some((timestamp, separator_top)) = visible_day else {
        return;
    };
    if opacity <= 0.0 || separator_top >= viewport.top() {
        return;
    }
    // Paint after the scroll contents, inside their clip, without changing
    // their height or taking clicks away from the messages underneath.
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(viewport.shrink2(vec2(0.0, 8.0)))
            .layout(Layout::top_down(Align::Center)),
    );
    overlay.set_clip_rect(viewport);
    overlay.multiply_opacity(opacity);
    widgets::chip(
        &mut overlay,
        palette,
        &crate::util::day_label(locale, timestamp),
    );
}

/// Message endpoints whose text must remain registered while it is selected.
/// Stable message ids survive older-page insertion and row-height changes.
#[derive(Clone)]
struct TextSelectionRows {
    anchor: String,
    extent: String,
}

/// The disc behind a message's react or reply button: opaque, so the chat's
/// wallpaper does not show through, and lifted like a bubble.
fn floating_circle(ui: &egui::Ui, palette: &Palette, rect: Rect, hovered: bool) {
    let radius = CornerRadius::from(rect.width() / 2.0);
    ui.painter()
        .add(palette.bubble_shadow().as_shape(rect, radius));
    ui.painter().circle_filled(
        rect.center(),
        rect.width() / 2.0,
        if hovered {
            palette.surface_hover
        } else {
            palette.overlay
        },
    );
}

/// Live chat activity with stacked avatars, typing dots, and a recording icon.
fn typing_bubble(ui: &mut egui::Ui, view: &View<'_>, typers: &[(String, String, ChatActivity)]) {
    let palette = view.palette;
    ui.horizontal(|ui| {
        if shows_sender_pictures(view.chat) {
            let count = typers.len().min(3);
            let step = SENDER_AVATAR * 0.6;
            let width = SENDER_AVATAR + step * (count.saturating_sub(1)) as f32;
            let (rect, _) = ui.allocate_exact_size(vec2(width, SENDER_AVATAR), Sense::hover());
            if ui.is_rect_visible(rect) {
                for (index, (id, name, _)) in typers.iter().take(count).enumerate() {
                    let avatar = Rect::from_min_size(
                        rect.min + vec2(step * index as f32, 0.0),
                        Vec2::splat(SENDER_AVATAR),
                    );
                    if index > 0 {
                        // Outline overlapping avatars with the chat background.
                        ui.painter().circle_filled(
                            avatar.center(),
                            SENDER_AVATAR / 2.0 + 1.5,
                            palette.chat,
                        );
                    }
                    widgets::paint_avatar(
                        ui,
                        &palette,
                        avatar,
                        name.trim_start_matches('~'),
                        id,
                        view.avatars.get(id).and_then(|picture| picture.as_deref()),
                    );
                }
            }
            ui.add_space(2.0);
        }
        let backdrop = ui.painter().add(egui::Shape::Noop);
        // A one-line message's size: its margins around a line of its text.
        let line = ui.fonts_mut(|fonts| fonts.row_height(&theme::regular(BODY_SIZE)));
        let rect = Frame::new()
            .inner_margin(text_margin(&palette))
            .show(ui, |ui| {
                let recording = typers
                    .iter()
                    .any(|(_, _, activity)| *activity == ChatActivity::RecordingAudio);
                let typing = typers
                    .iter()
                    .any(|(_, _, activity)| *activity == ChatActivity::Typing);
                // As tall as a line of a message's text, with the icon or the
                // dots in its middle: `ui.horizontal` would stretch the row to
                // a control's height and the bubble to twice a message's (#830).
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), line),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_height(line);
                        if recording {
                            theme::icon(ui, Icon::Mic, MIC_ICON.min(line), palette.secondary);
                        }
                        if typing {
                            typing_dots(ui, &palette);
                        }
                    },
                );
            })
            .response
            .rect;
        ui.ctx()
            .data_mut(|data| data.insert_temp(typing_bubble_id(&view.chat.id), rect));
        ui.painter().set(
            backdrop,
            widgets::bubble_shape(
                &palette,
                rect,
                palette.bubble_in,
                Some(widgets::Side::Left),
                ui.ctx().pixels_per_point(),
            ),
        );
    });
}

/// The recording icon's size in the typing bubble.
const MIC_ICON: f32 = 18.0;

/// The three dots' radius, the gap between them, and how far each lifts.
const DOT_RADIUS: f32 = 3.0;

const DOT_GAP: f32 = 5.0;

const DOT_LIFT: f32 = 3.0;

/// The space the typing dots take.
const TYPING_DOTS: Vec2 = vec2(
    DOT_RADIUS * 6.0 + DOT_GAP * 2.0,
    DOT_RADIUS * 2.0 + DOT_LIFT,
);

pub(super) fn typing_dots(ui: &mut egui::Ui, palette: &Palette) {
    let radius = DOT_RADIUS;
    let gap = DOT_GAP;
    let lift = DOT_LIFT;
    let (rect, _) = ui.allocate_exact_size(TYPING_DOTS, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    // A busy indicator, stepped ten frames a second on fastframe-ui's grid
    // whatever the display's rate (#1149), as its spinners are; drawn only
    // while visible, still in a window in the background and under reduced
    // motion.
    let time = fastframe_ui::motion::indicator_time(ui, fastframe_ui::motion::STEPPED_FPS);
    for index in 0..3 {
        let rise = time.map_or(0.0, |time| {
            let wave = (time * std::f64::consts::TAU / 1.2) - f64::from(index) * 0.9;
            wave.sin().max(0.0) as f32
        });
        let center = pos2(
            rect.left() + radius + (radius * 2.0 + gap) * index as f32,
            rect.bottom() - radius - rise * lift,
        );
        ui.painter().circle_filled(
            center,
            radius,
            palette.secondary.gamma_multiply(0.45 + 0.55 * rise),
        );
    }
}

/// Includes the small gap so moving from the bubble to the control does not hide it.
pub(super) fn reaction_affordance_visible(
    pointer: Option<egui::Pos2>,
    bubble: Rect,
    button: Rect,
) -> bool {
    pointer.is_some_and(|pointer| bubble.union(button).contains(pointer))
}

/// Draws the Smile, Reply and Forward controls beside a hovered message; the
/// Smile opens the existing picker.
/// These hover controls are for the pointer only. They use `Sense::CLICK`, which
/// is not focusable and adds no accessibility node; the message menu and the
/// message keys give keyboard and screen-reader users the same actions.
fn reaction_affordance(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    bubble: &egui::Response,
    tiles: &[(Rect, String)],
    actions: &mut Vec<Action>,
) {
    let bounds = ui.clip_rect().shrink(2.0);
    if bounds.width() < REACTION_AFFORDANCE_SIZE || bounds.height() < REACTION_AFFORDANCE_SIZE {
        return;
    }
    // Only the part of the bubble on screen can be hovered. Anchoring to it
    // keeps a bubble scrolled mostly out of view from parking its controls,
    // and catching the pointer, at the edge of the transcript.
    let shown = bubble.rect.intersect(bounds);
    if shown.height() < REACTION_AFFORDANCE_SIZE || shown.width() <= 0.0 {
        return;
    }
    // A call in the chat is a record, as in WhatsApp: no reactions, no replies.
    if matches!(message.content, Content::Call { .. }) {
        return;
    }
    let rect = reaction_affordance_rect(shown, bounds, message.from_me);
    let pointer = ui.input(|input| input.pointer.interact_pos());
    // Stay hidden under any floating layer, as the context menu does. The
    // affordance sits beside the bubble, so test the bubble itself rather than
    // the pointer, which may already be over the button, outside the bubble's
    // layer.
    let uncovered = ui
        .ctx()
        .layer_id_at(bubble.rect.center())
        .is_none_or(|layer| layer == bubble.layer_id);

    // Publish where the control actually landed, the same way the bubble rect is
    // published, so tests can act on the real rect instead of guessing it.
    ui.ctx()
        .data_mut(|data| data.insert_temp(bubble.id.with("react-rect"), rect));

    // Acquire under the same layer as the bubble so the row strip keeps clicks.
    let response = ui.interact(rect, bubble.id.with("react"), Sense::CLICK);
    // Reply sits one step further out, where the chat accepts messages.
    let can_reply = view.chat.can_send()
        && !matches!(
            message.content,
            Content::Revoked | Content::PhoneOnly { .. }
        );
    let step = REACTION_AFFORDANCE_SIZE + 4.0;
    let outward = if rect.center().x < bubble.rect.center().x {
        -step
    } else {
        step
    };
    let reply_rect = rect.translate(vec2(outward, 0.0));
    let reply_fits = can_reply && bounds.contains_rect(reply_rect);
    // Forward takes the next free slot outwards: past reply where the chat can
    // reply, and reply's own place where it cannot, so every message the
    // forward dialog accepts offers the control.
    let forward_rect = rect.translate(vec2(outward * if reply_fits { 2.0 } else { 1.0 }, 0.0));
    let forward_fits =
        crate::app::can_select(&message.content) && bounds.contains_rect(forward_rect);
    let reach = if forward_fits {
        rect.union(forward_rect)
    } else if reply_fits {
        rect.union(reply_rect)
    } else {
        rect
    };
    ui.ctx().data_mut(|data| {
        data.insert_temp(bubble.id.with("forward-rect"), forward_rect);
    });
    let revealed = reaction_affordance_visible(pointer, shown, reach);
    // In an album the control acts on the item under the pointer, as the
    // context menu does. Remember that item: by the time the click lands, the
    // pointer has already left it for the control. It is dropped over anything
    // else in the bubble, such as a caption, and once the controls are hidden,
    // so Forward falls back to the message the row draws instead of forwarding
    // an item from an earlier hover.
    let album_target = bubble.id.with("album-hover-target");
    if !revealed {
        ui.ctx()
            .data_mut(|data| data.remove::<String>(album_target));
    } else if let Some(pos) = pointer {
        if let Some((_, id)) = tiles.iter().find(|(rect, _)| rect.contains(pos)) {
            ui.ctx()
                .data_mut(|data| data.insert_temp(album_target, id.clone()));
        } else if shown.contains(pos) {
            ui.ctx()
                .data_mut(|data| data.remove::<String>(album_target));
        }
    }
    if ui.is_rect_visible(rect) && uncovered && revealed {
        floating_circle(ui, &view.palette, rect, response.hovered());
        theme::paint_icon(
            ui,
            Icon::Smile,
            rect.shrink(5.0),
            15.0,
            if response.hovered() {
                view.palette.text
            } else {
                view.palette.secondary
            },
        );
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::gettext(view.locale, "React"))
        .clicked()
    {
        actions.push(open_reaction_picker_action(
            &view.chat.id,
            &message.id,
            false,
        ));
    }
    if reply_fits {
        let reply = ui.interact(reply_rect, bubble.id.with("reply"), Sense::CLICK);
        if ui.is_rect_visible(reply_rect) && uncovered && revealed {
            floating_circle(ui, &view.palette, reply_rect, reply.hovered());
            theme::paint_icon(
                ui,
                Icon::Reply,
                reply_rect.shrink(5.0),
                15.0,
                if reply.hovered() {
                    view.palette.text
                } else {
                    view.palette.secondary
                },
            );
        }
        if reply
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::gettext(view.locale, "Reply"))
            .clicked()
        {
            actions.push(Action::Reply(message.id.clone()));
        }
    }
    if forward_fits {
        let forward = ui.interact(forward_rect, bubble.id.with("forward"), Sense::CLICK);
        if ui.is_rect_visible(forward_rect) && uncovered && revealed {
            floating_circle(ui, &view.palette, forward_rect, forward.hovered());
            theme::paint_icon(
                ui,
                Icon::Forward,
                forward_rect.shrink(5.0),
                15.0,
                if forward.hovered() {
                    view.palette.text
                } else {
                    view.palette.secondary
                },
            );
        }
        if forward
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::gettext(view.locale, "Forward").as_ref())
            .clicked()
        {
            // An album forwards the item the control is beside, not always
            // its first member.
            let target = ui
                .ctx()
                .data(|data| data.get_temp::<String>(album_target))
                .unwrap_or_else(|| message.id.clone());
            actions.push(Action::ShowDialog(Dialog::Forward {
                chat: view.chat.id.clone(),
                messages: vec![target],
            }));
        }
    }
}

/// Where a message sits in its sender's run: whether it names the sender,
/// shows their picture, and carries the bubble's tail.
#[derive(Clone, Copy)]
pub(super) struct RunPlace {
    pub(super) show_sender: bool,
    pub(super) show_avatar: bool,
    pub(super) tailed: bool,
}

/// The system row a disappearing-message timer change leaves in the
/// transcript: a centred chip naming who changed it and to what, as the
/// phone shows it. It is not a message, so nothing selects or copies it.
fn timer_notice(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    seconds: u32,
) -> egui::Response {
    let name = if message.from_me {
        crate::i18n::gettext(view.locale, "You").into_owned()
    } else {
        (view.names_or)(&message.sender, message.sender_name.as_deref())
    };
    let text = crate::util::disappearing_change(view.locale, &name, seconds);
    ui.vertical_centered(|ui| widgets::chip(ui, &view.palette, &text))
        .inner
}

/// Draws a message row and returns its bubble response for scrolling.
pub(super) fn bubble(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    album: Option<&[Message]>,
    place: RunPlace,
    actions: &mut Vec<Action>,
) -> Option<egui::Response> {
    // A timer change is a system row, not a message: a centred chip naming
    // who changed it and to what, with no bubble, avatar, or selection.
    if let Content::DisappearingTimer { seconds } = &message.content {
        return Some(timer_notice(ui, view, message, *seconds));
    }
    let RunPlace {
        show_sender,
        show_avatar,
        tailed,
    } = place;
    let own = message.from_me;
    // The controls that float beside the bubble sit on the chat, not on it.
    let chat_palette = view.palette;
    // Greys that read on the panel can vanish on the bubble; use its own.
    let view = &View {
        menu: MenuView {
            palette: view.palette.on_bubble(own),
            ..view.menu
        },
        ..*view
    };
    let with_avatar = !own && shows_sender_pictures(view.chat);
    let carousel = matches!(&message.content, Content::Interactive { card: Some(card), .. } if !card.carousel.is_empty());
    let share = if carousel {
        0.95
    } else if view.palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_WIDTH_SHARE
    } else {
        WHATSAPP_WIDTH_SHARE
    };
    let max_width = ((ui.available_width() * share).min(if carousel { 920.0 } else { 560.0 })
        - if with_avatar {
            SENDER_AVATAR + 8.0
        } else {
            0.0
        })
    .max(0.0);
    // Register the empty strip beside the bubble from its previous rect, before
    // the row, so the avatar, the bubble, and the reactions win clicks, and the
    // text wins drags. A drag that starts here, off the text, sweeps messages
    // into a selection (#246).
    let id = bubble_id(&view.chat.id, &message.id);
    let previous = ui.ctx().data(|data| data.get_temp::<Rect>(id.with("rect")));
    if let Some(rect) = previous {
        let strip = Rect::from_x_y_ranges(ui.max_rect().x_range(), rect.y_range());
        let strip = ui.interact(strip, id.with("row"), Sense::click_and_drag());
        if strip.clicked() {
            actions.push(Action::FocusComposer);
        }
        if strip.drag_started() {
            actions.push(Action::SweepMessages {
                anchor: message.id.clone(),
                to: message.id.clone(),
            });
        }
        reply_on_double_click(&strip, message, actions);
    }
    let mut response = None;
    ui.with_layout(
        Layout::top_down(if own { Align::Max } else { Align::Min }),
        |ui| {
            if with_avatar {
                ui.horizontal_top(|ui| {
                    let (space, _) =
                        ui.allocate_exact_size(Vec2::splat(SENDER_AVATAR), Sense::hover());
                    // Keep bubble content vertically laid out inside the row.
                    ui.vertical(|ui| {
                        response = Some(bubble_frame(
                            ui,
                            view,
                            &chat_palette,
                            message,
                            album,
                            show_sender,
                            tailed,
                            max_width,
                            actions,
                        ));
                    });
                    if !show_avatar {
                        return;
                    }
                    // Messages puts the avatar beside the run's last message,
                    // level with its bottom; WhatsApp beside the first, at
                    // its top.
                    let rect = match &response {
                        Some(bubble) if view.palette.bubbles == theme::BubbleStyle::Messages => {
                            Rect::from_min_size(
                                pos2(
                                    space.left(),
                                    (bubble.rect.bottom() - SENDER_AVATAR).max(space.top()),
                                ),
                                Vec2::splat(SENDER_AVATAR),
                            )
                        }
                        _ => space,
                    };
                    let avatar = ui.interact(rect, id.with("avatar"), Sense::CLICK);
                    theme::focus_outline(ui, avatar.id, rect, SENDER_AVATAR / 2.0);
                    if avatar
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(sender_info_action(message));
                    }
                    if ui.is_rect_visible(rect) {
                        let name = (view.names_or)(&message.sender, message.sender_name.as_deref());
                        widgets::paint_avatar(
                            ui,
                            &view.palette,
                            rect,
                            name.trim_start_matches('~'),
                            &message.sender,
                            view.avatars
                                .get(&message.sender)
                                .and_then(|picture| picture.as_deref()),
                        );
                    }
                });
            } else {
                response = Some(bubble_frame(
                    ui,
                    view,
                    &chat_palette,
                    message,
                    album,
                    show_sender,
                    tailed,
                    max_width,
                    actions,
                ));
            }
            // In an album each member's reactions sit on its own tile, as on
            // the phone, so a reader can tell which photo they belong to
            // (#1067); any without a tile drawn keep the row under the
            // bubble.
            let members = album.unwrap_or(std::slice::from_ref(message));
            let tiles: Vec<(Rect, String)> = if album.is_some() {
                ui.ctx()
                    .data(|data| data.get_temp(album_tiles_id(id)))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut below = Vec::new();
            for member in members.iter().filter(|member| !member.reactions.is_empty()) {
                match tiles.iter().find(|(_, tile)| *tile == member.id) {
                    Some((tile, _)) => {
                        let mut on_tile = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(tile.shrink(TILE_REACTION_INSET))
                                .layout(Layout::left_to_right(Align::Max)),
                        );
                        reactions(&mut on_tile, view, member, actions);
                    }
                    None => below.push(member),
                }
            }
            if !below.is_empty() {
                ui.add_space(-7.0);
                ui.horizontal(|ui| {
                    if with_avatar {
                        ui.add_space(SENDER_AVATAR + 8.0);
                    }
                    for member in below {
                        reactions(ui, view, member, actions);
                    }
                });
                ui.add_space(2.0);
            }
        },
    );
    response
}

/// Builds the transcript row used when copying across messages.
fn transcript_row(
    view: &View<'_>,
    message: &Message,
    body: String,
    placements: Vec<String>,
) -> crate::transcript::Row {
    message_copy_row(message, body, placements, view.names_or, view.mention_names)
}

/// Starts a reply when the response was double-clicked, as the menu's "Reply".
fn reply_on_double_click(response: &egui::Response, message: &Message, actions: &mut Vec<Action>) {
    if response.double_clicked()
        && !matches!(message.content, Content::Revoked | Content::Call { .. })
    {
        actions.push(Action::Reply(message.id.clone()));
    }
}

/// What an album row holds, in words: its photos and videos counted, then
/// the captions drawn under them.
fn album_label(view: &View<'_>, members: &[Message]) -> String {
    let videos = members
        .iter()
        .filter(|member| matches!(member.content, Content::Video { .. }))
        .count() as u32;
    let photos = members.len() as u32 - videos;
    let captions: Vec<String> = members
        .iter()
        .filter_map(|member| match &member.content {
            Content::Image { caption, .. } | Content::Video { caption, .. } => caption
                .as_ref()
                .map(|caption| markup::plain(caption, &mentions_of(view, member))),
            _ => None,
        })
        .collect();
    crate::a11y::album_description(view.locale, photos, videos, &captions)
}

/// Where a voice or audio player keeps the rect around its controls this
/// frame, so a selecting row leaves them their clicks and drags (#1054).
fn player_controls_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("player-controls")
}

/// Whether `message` draws without a bubble around it: stickers, round video
/// messages, carousels, and in the Messages style a lone picture.
fn bubbleless(palette: &Palette, message: &Message) -> bool {
    matches!(
        &message.content,
        Content::Sticker { .. } | Content::Video { note: true, .. }
    ) || matches!(&message.content, Content::Interactive { card: Some(card), .. } if !card.carousel.is_empty())
        || bare_picture(palette, message)
}

/// Whether `messages[index]` is the last bubble of its run, which Messages
/// tails: messages drawn without one after it, a lone photo or a sticker,
/// leave the tail to it.
pub(super) fn last_bubble_of_run(palette: &Palette, messages: &[Message], index: usize) -> bool {
    let message = &messages[index];
    !messages[index + 1..]
        .iter()
        .take_while(|next| {
            same_run(message, next)
                && crate::util::day_key(message.timestamp) == crate::util::day_key(next.timestamp)
        })
        .any(|next| !bubbleless(palette, next))
}

/// Room around a bubble's contents: none around a picture that stands
/// without one, Messages' insets in its style, WhatsApp's otherwise.
pub(super) fn bubble_margin(palette: &Palette, message: &Message, over_picture: bool) -> Margin {
    if bare_picture(palette, message) {
        Margin::ZERO
    } else if over_picture && palette.bubbles != theme::BubbleStyle::Messages {
        Margin {
            left: 10,
            right: 10,
            top: 6,
            bottom: 6,
        }
    } else {
        text_margin(palette)
    }
}

/// Whether a bubble's contents begin with a box of their own: a quote, a
/// link's card, or a file's row.
fn opens_with_box(message: &Message) -> bool {
    message.quoted.is_some()
        || match &message.content {
            Content::Text { preview, .. } => preview.is_some(),
            Content::Document { .. } => true,
            Content::Video { note, .. } => !note && message.thumbnail.is_none(),
            _ => false,
        }
}

/// Room around a text bubble's words: Messages' insets in its style,
/// WhatsApp's otherwise.
fn text_margin(palette: &Palette) -> Margin {
    if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_BUBBLE_MARGIN
    } else {
        // As much room below the text as above it. WhatsApp's point more on
        // top read as top-heavy: with equal room a capital sits in the middle
        // of the bubble in Segoe UI and half a point low in Inter, where 6
        // above and 5 below left it a point low (#947).
        Margin {
            left: 10,
            right: 10,
            top: 5,
            bottom: 5,
        }
    }
}

/// Draws a message bubble and its menu. `view` is in the bubble's colours,
/// `chat_palette` the conversation's, for what floats beside the bubble.
#[allow(clippy::too_many_arguments)]
fn bubble_frame(
    ui: &mut egui::Ui,
    view: &View<'_>,
    chat_palette: &Palette,
    message: &Message,
    album: Option<&[Message]>,
    show_sender: bool,
    tailed: bool,
    max_width: f32,
    actions: &mut Vec<Action>,
) -> egui::Response {
    // What the contents ask for, to tell a click they took from one on the
    // message itself.
    let asked_before = actions.len();
    let palette = view.palette;
    let own = message.from_me;
    let fill = if bubbleless(&palette, message) {
        Color32::TRANSPARENT
    } else if own {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    // Register the bubble from its previous rect before its contents so inner
    // links, quotes, and attachments win clicks. The bubble handles right-click.
    let bubble_id = bubble_id(&view.chat.id, &message.id);
    // Store the final rect separately. Reusing the early response would keep
    // the first frame's rect.
    let rect_id = bubble_id.with("rect");
    let previous = ui.ctx().data(|data| data.get_temp::<Rect>(rect_id));
    let early = previous.map(|rect| ui.interact(rect, bubble_id, Sense::CLICK));
    // Painted once the contents are measured, beneath them.
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let tail = (tailed && fill != Color32::TRANSPARENT).then_some(if own {
        widgets::Side::Right
    } else {
        widgets::Side::Left
    });
    // A picture without a caption carries its time over its corner, so
    // the bubble closes under it as evenly as it opens above it.
    let over_picture = album.is_none() && time_over_picture(message);
    let mut tiles: Vec<(Rect, String)> = Vec::new();
    let mut margin = bubble_margin(&palette, message, over_picture);
    // A box at the very top (a quote, a link's card, a file) sits as far
    // from the bubble's top as from its side, so the two read as one even
    // frame; the bubble's text margin above a line of words would crowd it.
    if !(show_sender && view.chat.is_group()) && !message.forwarded && opens_with_box(message) {
        margin.top = if reply_panel(message) { 4 } else { margin.left };
    }
    let inner = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_max_width(max_width);
        ui.spacing_mut().item_spacing.y = 4.0;
        if show_sender && view.chat.is_group() {
            let name = (view.names_or)(&message.sender, message.sender_name.as_deref());
            let response = widgets::rich_text(
                ui,
                &name,
                theme::semibold(13.0),
                palette.sender(crate::util::hue(&message.sender)),
            );
            let response = ui
                .interact(
                    response.rect,
                    ui.scope_id().with(("sender", &message.id)),
                    Sense::CLICK,
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.ctx()
                .data_mut(|data| data.insert_temp(bubble_id.with("sender"), response.rect));
            if response.clicked() {
                actions.push(sender_info_action(message));
            }
        } else {
            // A name from an earlier frame must not trim the text's
            // click target below.
            ui.ctx()
                .data_mut(|data| data.remove::<Rect>(bubble_id.with("sender")));
        }
        // Reserve the label's line now and paint it once the contents
        // are measured, at their start: an own bubble lays out from the
        // right, and its width is known only then.
        let forwarded = message
            .forwarded
            .then(|| forwarded_label(ui, view.locale, &palette));
        // Cards share the bubble's settled width: at least CARD_WIDTH and
        // no more than the cap. Text spans that width and stays left-aligned.
        // Bubbles without cards use the natural text width.
        let inset = if palette.bubbles == theme::BubbleStyle::Messages
            && !bare_picture(&palette, message)
        {
            MESSAGES_BUBBLE_MARGIN.sum().x
        } else {
            20.0
        };
        let cap = ((max_width - inset).min(ui.available_width())).max(0.0);
        let last = album
            .and_then(|messages| messages.last())
            .unwrap_or(message);
        // An album's footer is its last member's, marks included.
        let starred = view.starred.is_some_and(|ids| ids.contains(&last.id));
        let pinned = view.pins.is_some_and(|ids| ids.contains(&last.id));
        let reserve = footer_width(ui, view.locale, last, starred, pinned);
        let settled = album
            .map(|_| CARD_WIDTH.min(cap))
            .or_else(|| settled_width(ui, view, message, cap));
        if ui.input(|input| input.pointer.secondary_clicked()) {
            ui.ctx()
                .data_mut(|data| data.remove::<String>(right_clicked_link_id()));
        }
        let slot = if let Some(messages) = album {
            let mut quoted_targets = HashMap::new();
            let mut quotes: Vec<(&Message, &crate::model::Quoted)> = Vec::new();
            for member in messages {
                if let Some(quoted) = &member.quoted {
                    // WhatsApp can repeat the same reply on every album
                    // item. Show each target once, keeping distinct replies.
                    let target = (
                        quoted.chat.as_deref().unwrap_or(&view.chat.id),
                        quoted.id.as_str(),
                        quoted.sender.as_str(),
                    );
                    let index = *quoted_targets.entry(target).or_insert_with(|| {
                        quotes.push((member, quoted));
                        quotes.len() - 1
                    });
                    // Keep targets in their first-seen order, but let a
                    // later copy supply text missing from the first one.
                    if quotes[index].1.summary.trim().is_empty()
                        && !quoted.summary.trim().is_empty()
                    {
                        quotes[index] = (member, quoted);
                    }
                }
            }
            for (member, quoted) in quotes {
                quote_block(ui, view, member, quoted, settled.unwrap_or(cap), actions);
            }
            tiles = album_content(ui, view, messages, settled.unwrap_or(cap), actions);
            // The row puts each member's reactions on its tile.
            ui.ctx()
                .data_mut(|data| data.insert_temp(album_tiles_id(bubble_id), tiles.clone()));
            None
        } else {
            match settled {
                Some(width) if loose_reply(message) => {
                    if let Some(quoted) = &message.quoted {
                        reply_card(ui, view, message, quoted, width, actions);
                    }
                    let media = ui
                        .scope(|ui| content(ui, view, message, width, reserve, actions))
                        .response
                        .rect;
                    // The time stays under the loose media, at its outer
                    // edge, however wide the quote's card above it is.
                    let (row, _) = ui.allocate_exact_size(
                        vec2(ui.min_rect().width().max(reserve), FOOTER_HEIGHT),
                        Sense::hover(),
                    );
                    let right = media.right().max(row.left() + reserve).min(row.right());
                    Some(Rect::from_x_y_ranges(row.left()..=right, row.y_range()))
                }
                Some(width) => {
                    if let Some(quoted) = &message.quoted {
                        quote_block(ui, view, message, quoted, width, actions);
                    }
                    content(ui, view, message, width, reserve, actions)
                }
                None => content(ui, view, message, cap, reserve, actions),
            }
        };
        if over_picture && let Some(picture) = slot {
            footer_over_picture(ui, view, message, picture, starred, pinned, actions);
        } else {
            footer(ui, view, last, slot, starred, pinned, actions);
        }
        if matches!(message.content, Content::Poll { .. }) {
            ballot_fixture::results_button(
                ui,
                &palette,
                view.locale,
                message,
                settled.unwrap_or(cap),
                actions,
            );
        }
        if let Content::Interactive {
            card: Some(card), ..
        } = &message.content
        {
            interactive_buttons(ui, view, message, card, settled.unwrap_or(cap), actions);
        }
        if let Some((reserved, galley)) = forwarded {
            let at = pos2(ui.min_rect().left(), reserved.top());
            let painted = paint_forwarded_label(ui, &palette, at, galley);
            ui.ctx().data_mut(|data| {
                data.insert_temp(bubble_id.with("forwarded"), painted);
            });
        }
    });
    if fill != Color32::TRANSPARENT && ui.is_rect_visible(inner.response.rect) {
        ui.painter().set(
            backdrop,
            widgets::bubble_shape(
                &palette,
                inner.response.rect,
                fill,
                tail,
                ui.ctx().pixels_per_point(),
            ),
        );
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(rect_id, inner.response.rect));
    let bubble = early.unwrap_or_else(|| ui.interact(inner.response.rect, bubble_id, Sense::CLICK));
    if view.selecting {
        return bubble;
    }
    theme::reveal_focus(&bubble);
    theme::focus_outline(ui, bubble.id, inner.response.rect, 10.0);
    if ui.ctx().data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    }) && let Some(focused) = ui
        .memory(|memory| memory.focused())
        .and_then(|id| ui.ctx().read_response(id))
        && (focused.id == bubble.id || inner.response.rect.contains(focused.rect.center()))
    {
        view.keyboard_navigation.set(true);
        if focused.gained_focus() && !ui.clip_rect().contains_rect(focused.rect) {
            ui.scroll_to_rect_animation(
                inner.response.rect.expand(4.0),
                None,
                egui::style::ScrollAnimation::none(),
            );
        }
    }
    // The context menu stays open beside the picker only when the picker came
    // from the menu itself.
    let reacting = view.reaction_menu && view.reaction == Some(message.id.as_str());
    // Inner widgets own their clicks, so this fires only on the bubble's padding
    // and footer. Double-click on the body keeps selecting the word.
    reply_on_double_click(&bubble, message, actions);
    // A click on the message makes it the list's current message, so the
    // arrows go on from it (#892). Read from input, as the right-click is
    // below, since the text inside owns its clicks; but a click that a
    // quote, button or link inside acted on, or that landed on a menu over
    // the message, is theirs. The ring still waits for the keyboard.
    if actions.len() == asked_before
        && let Some(pointer) = ui.input(|input| {
            (input.pointer.primary_clicked() && input.modifiers.is_none())
                .then(|| input.pointer.interact_pos())
                .flatten()
        })
        && inner.response.rect.contains(pointer)
        && ui.clip_rect().contains(pointer)
        && ui.ctx().layer_id_at(pointer) == Some(ui.layer_id())
    {
        actions.push(Action::PointMessage(message.id.clone()));
    }

    // The hover controls float over the chat beside the bubble, so they take
    // the chat's colours: the bubble's would draw them white on their white
    // circles beside your own light Messages bubble (#1386).
    let beside = &View {
        menu: MenuView {
            palette: *chat_palette,
            ..view.menu
        },
        ..*view
    };
    reaction_affordance(ui, beside, message, &bubble, &tiles, actions);
    // Read right-click from input because inner widgets own their responses.
    // The whole row counts, the empty strip beside the bubble included, as in
    // other messaging apps (#240). Count only the part inside the transcript's
    // viewport: the chat header shares this layer, and a bubble scrolled under
    // it is hidden there. Open only when no floating layer covers the chat
    // panel.
    let viewport = ui.clip_rect();
    let shown =
        Rect::from_x_y_ranges(viewport.x_range(), bubble.rect.y_range()).intersect(viewport);
    let right_clicked = ui.input(|input| {
        input.pointer.secondary_clicked()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| shown.contains(pos))
    }) && ui
        .input(|input| input.pointer.interact_pos())
        .is_some_and(|pos| {
            ui.ctx()
                .layer_id_at(pos)
                .is_none_or(|layer| layer == bubble.layer_id)
        });
    // In an album the menu belongs to the member under the pointer, so a
    // reply, reaction, forward or deletion reaches that item, not the first.
    let target_id = bubble_id.with("album-target");
    if album.is_some() && right_clicked {
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let hit = tiles
            .iter()
            .find(|(rect, _)| pointer.is_some_and(|pos| rect.contains(pos)))
            .map(|(_, id)| id.clone());
        ui.ctx().data_mut(|data| {
            if let Some(id) = hit {
                data.insert_temp(target_id, id);
            } else {
                data.remove::<String>(target_id);
            }
        });
    }
    if let Some(members) = album
        && let Some(opened) = view.open_menu
        && members.iter().any(|member| member.id == opened)
    {
        ui.ctx()
            .data_mut(|data| data.insert_temp(target_id, opened.to_owned()));
    }
    let menu_target = album
        .and_then(|members| {
            let id = ui.ctx().data(|data| data.get_temp::<String>(target_id))?;
            members.iter().find(|member| member.id == id)
        })
        .unwrap_or(message);
    let force_menu = match album {
        Some(members) => view
            .open_menu
            .is_some_and(|opened| members.iter().any(|member| member.id == opened)),
        None => view.open_menu == Some(message.id.as_str()),
    };
    let reacting = reacting
        || (album.is_some()
            && view.reaction_menu
            && view.reaction == Some(menu_target.id.as_str()));
    let width =
        menu_width(ui, view.locale, view.reaction_emoji, menu_target).max(widgets::menu_width(
            ui,
            &[&crate::i18n::gettext(view.locale, "Add private note")],
            true,
        ));
    let keyboard_clicked =
        bubble.clicked() && bubble.has_focus() && !ui.input(|input| input.pointer.any_click());
    let popup_id = bubble_id.with("popup");
    let was_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    // A menu opened without the pointer stays beside its message for as
    // long as it is open, not only in the frame that opened it: the
    // pointer-anchored placement has no position to go to.
    let at_message_id = bubble_id.with("menu-at-message");
    let at_message = force_menu
        || keyboard_clicked
        || (was_open
            && !right_clicked
            && ui
                .ctx()
                .data(|data| data.get_temp::<bool>(at_message_id))
                .unwrap_or(false));
    // Opened by the message list's keys: focus goes into the menu, stays in
    // it, and returns to the list when it closes. True while the first item
    // is still to be focused.
    let from_keys_id = bubble_id.with("menu-from-keys");
    if force_menu {
        // Opened once: from here on the menu closes as any menu does.
        actions.push(Action::MessageMenuOpened);
        let keyboard = ui.ctx().data(|data| {
            data.get_temp::<bool>(theme::keyboard_focus_id())
                .unwrap_or(false)
        });
        if keyboard {
            ui.ctx()
                .data_mut(|data| data.insert_temp(from_keys_id, true));
        }
    }
    let from_keys = ui.ctx().data(|data| data.get_temp::<bool>(from_keys_id));
    // Whether keyboard focus is on one of the menu's items (true), on a
    // widget elsewhere (false), or on nothing drawn (None, as between two
    // items while Tab moves on).
    let focus_in_menu = |ctx: &egui::Context| {
        ctx.memory(|memory| memory.focused())
            .and_then(|id| ctx.read_response(id))
            .map(|response| response.layer_id.id == popup_id)
    };
    if from_keys == Some(false) && was_open && !reacting && focus_in_menu(ui.ctx()) == Some(true) {
        // Up and Down walk the items in order and wrap, as Tab does, as in
        // any desktop menu. egui's own arrow moves go to the nearest widget
        // on screen, which can be one under the menu.
        let step = ui.ctx().input_mut(|input| {
            if super::super::keys::take_plain(input, egui::Key::ArrowDown) {
                Some(egui::FocusDirection::Next)
            } else if super::super::keys::take_plain(input, egui::Key::ArrowUp) {
                Some(egui::FocusDirection::Previous)
            } else {
                None
            }
        });
        if let Some(step) = step {
            ui.memory_mut(|memory| memory.move_focus(step));
        }
    }
    // Opened from the keys, the menu also lists what only a click reaches
    // in the bubble (`inner_entries`), and is wide enough for it. A menu
    // opened with the pointer is as it was.
    let keys_menu = from_keys.is_some();
    ui.ctx()
        .data_mut(|data| data.insert_temp(keys_menu_id(popup_id), keys_menu));
    if right_clicked {
        let link = ui.ctx().data_mut(|data| {
            let url = data.get_temp::<String>(right_clicked_link_id());
            data.remove::<String>(right_clicked_link_id());
            url
        });
        ui.ctx().data_mut(|data| {
            if let Some(url) = link {
                data.insert_temp(context_link_id(popup_id), url);
            } else {
                data.remove::<String>(context_link_id(popup_id));
            }
        });
    } else if force_menu || keyboard_clicked {
        ui.ctx()
            .data_mut(|data| data.remove::<String>(context_link_id(popup_id)));
    }
    let width = if keys_menu {
        let labels: Vec<String> = inner_entries(view, menu_target)
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        width.max(widgets::menu_width(ui, &labels, true))
    } else {
        width
    };
    let open = if right_clicked || force_menu || reacting || keyboard_clicked {
        Some(egui::SetOpenCommand::Bool(true))
    } else if bubble.clicked() {
        Some(egui::SetOpenCommand::Bool(false))
    } else {
        None
    };
    // egui gives a popup's background a focusable sense, a nameless Tab
    // stop; it only needs the clicks.
    let popup = egui::Popup::menu(&bubble)
        .sense(Sense::CLICK)
        .open_memory(open)
        .close_behavior(if reacting {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClickOutside
        })
        .width(width)
        .frame(widgets::menu_frame(&palette));
    let popup = if reacting {
        // Keep the menu next to the picker, anchored to this message rather
        // than whichever pointer position happened to open the emoji grid.
        let screen = ui.ctx().content_rect();
        let menu = ui
            .ctx()
            .data(|data| data.get_temp::<Rect>(bubble_id.with("menu-rect")))
            .unwrap_or(bubble.rect);
        let x = menu.left().clamp(
            screen.left() + 8.0,
            (screen.right() - width - 468.0).max(screen.left() + 8.0),
        );
        popup.at_position(pos2(x, menu.top()))
    } else if at_message {
        popup.at_position(bubble.rect.left_top() + vec2(12.0, 8.0))
    } else {
        popup.at_pointer_fixed()
    };
    let menu = popup.show(|ui| {
        context_menu(ui, view, menu_target, MenuOrigin::Chat, actions);
    });
    if let Some(menu) = &menu {
        ui.ctx()
            .data_mut(|data| data.insert_temp(bubble_id.with("menu-rect"), menu.response.rect));
    }
    let mut open_now = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if let Some(focus_pending) = from_keys {
        if open_now && !focus_pending && !reacting && focus_in_menu(ui.ctx()) == Some(false) {
            // A shortcut (Ctrl+L, Ctrl+K, Alt+2) took focus out of the menu:
            // it closes, as a desktop menu does when focus leaves, rather
            // than staying open unseen and holding on to the arrows, Tab and
            // the next Escape. Focus stays where the shortcut put it.
            egui::Popup::close_id(ui.ctx(), popup_id);
            open_now = false;
            ui.ctx().data_mut(|data| data.remove::<bool>(from_keys_id));
        } else if !open_now {
            ui.ctx().data_mut(|data| data.remove::<bool>(from_keys_id));
            // Closed in this pass by Escape or a chosen item: back to the
            // message list, drawn earlier in this pass. A click elsewhere
            // keeps the focus it gave. A menu that went away unseen, its
            // message not drawn (another chat, Settings), returns nothing:
            // focus has moved on since.
            if was_open
                && !ui.input(|input| input.pointer.any_pressed() || input.pointer.any_click())
            {
                let item = ui.memory(|memory| memory.focused());
                super::super::overlay::hand_back(ui.ctx(), messages_list_id(&view.chat.id), item);
            }
        } else if let Some(menu) = &menu
            && !reacting
        {
            // Tab stays among the menu's items. Not beside the reaction
            // picker, whose own layer must keep its focus.
            ui.memory_mut(|memory| memory.set_modal_layer(menu.response.layer_id));
            // The first item, drawn in this pass, takes focus once.
            if focus_pending
                && let Some(first) = ui
                    .ctx()
                    .data(|data| {
                        data.get_temp::<Option<egui::Id>>(menu_first_item_id(
                            &view.chat.id,
                            &menu_target.id,
                        ))
                    })
                    .flatten()
            {
                ui.memory_mut(|memory| memory.request_focus(first));
                ui.ctx()
                    .data_mut(|data| data.insert_temp(from_keys_id, false));
            }
        }
    }
    if !open_now {
        ui.ctx()
            .data_mut(|data| data.remove::<String>(context_link_id(popup_id)));
    }
    if at_message || was_open {
        ui.ctx().data_mut(|data| {
            if at_message && open_now {
                data.insert_temp(at_message_id, true);
            } else {
                data.remove::<bool>(at_message_id);
            }
        });
    }
    // Keep the target explicit for every menu action, not just the emoji
    // picker. Paint in the message layer so the menu itself remains above it.
    if open_now {
        ui.painter().rect_stroke(
            inner.response.rect.expand(2.0),
            12.0,
            Stroke::new(theme::FOCUS_STROKE_WIDTH, palette.accent),
            egui::StrokeKind::Outside,
        );
    }
    if reacting && !egui::Popup::is_id_open(ui.ctx(), bubble_id.with("popup")) {
        actions.push(Action::ClosePicker);
    }
    // This frame's final rect, for later scrolling, with the bubble's own
    // clicks: the frame alone only senses hover, so a Ctrl-click to select
    // or a click to add to a selection would never register.
    inner.response.union(bubble)
}

/// Minimum shared width for cards inside message bubbles.
pub(super) const CARD_WIDTH: f32 = 320.0;

const CAROUSEL_CARD_WIDTH: f32 = 280.0;

/// Location cards: a map preview across the top, then the details.
const LOCATION_CARD_WIDTH: f32 = 300.0;

const CAROUSEL_GAP: f32 = 8.0;

/// Returns the shared card width, bounded by [`CARD_WIDTH`] and `cap`. A
/// sticker's or round video's reply settles on its quote card's width.
fn settled_width(ui: &egui::Ui, view: &View<'_>, message: &Message, cap: f32) -> Option<f32> {
    if let Some(quoted) = &message.quoted
        && let Some(media) = loose_media_width(message)
    {
        return Some(reply_card_width(ui, view, quoted, media, cap));
    }
    if matches!(
        message.content,
        Content::Location { .. } | Content::LiveLocation { .. }
    ) {
        return Some(LOCATION_CARD_WIDTH.min(cap));
    }
    if let Content::Interactive {
        card: Some(card), ..
    } = &message.content
        && !card.carousel.is_empty()
    {
        // Keep short carousels, their heading and their timestamp together.
        // Wider strips still occupy the cap and scroll horizontally.
        let count = card.carousel.len();
        let cards = count as f32 * (CAROUSEL_CARD_WIDTH + 20.0);
        let gaps = count.saturating_sub(1) as f32 * CAROUSEL_GAP;
        return Some((cards + gaps).min(cap));
    }
    if let Content::Interactive {
        card: Some(card), ..
    } = &message.content
        && card.image.is_some()
    {
        return Some(CARD_WIDTH.min(cap));
    }
    let card = message.quoted.is_some()
        || match &message.content {
            Content::Text { preview, .. } => preview.is_some(),
            Content::Document { .. } | Content::Audio { .. } | Content::Poll { .. } => true,
            Content::Interactive { card, .. } => card.is_some(),
            // Videos without a poster use the file-row layout, except the
            // round ones, which always draw as a circle.
            Content::Video { note, .. } => !note && message.thumbnail.is_none(),
            _ => false,
        };
    card.then(|| {
        let floor = if reply_panel(message) {
            296.0
        } else {
            CARD_WIDTH
        }
        .min(cap)
        .max(0.0);
        natural_text_width(ui, view, message, cap).map_or(floor, |width| width.clamp(floor, cap))
    })
}

/// Widest wrapped text row, including footer space on the last line.
fn natural_text_width(ui: &egui::Ui, view: &View<'_>, message: &Message, cap: f32) -> Option<f32> {
    let palette = view.palette;
    let text = match &message.content {
        Content::Text { text, .. } | Content::Interactive { text, .. } => text,
        Content::Image {
            caption: Some(caption),
            ..
        }
        | Content::Video {
            caption: Some(caption),
            ..
        }
        | Content::Document {
            caption: Some(caption),
            ..
        } => caption,
        _ => return None,
    };
    let style = markup::Style {
        message_emoji: true,
        size: BODY_SIZE,
        color: palette.text,
        secondary: palette.secondary,
        link: palette.link,
        mention: palette.accent,
    };
    let laid = markup::layout(ui, text, &mentions_of(view, message), &style, cap);
    let widest = laid
        .galley
        .rows
        .iter()
        .map(|row| row.row.size.x)
        .fold(0.0, f32::max);
    let last = laid.galley.rows.last().map_or(0.0, |row| row.row.size.x);
    let starred = view.starred.is_some_and(|ids| ids.contains(&message.id));
    let pinned = view.pins.is_some_and(|ids| ids.contains(&message.id));
    let reserve = footer_width(ui, view.locale, message, starred, pinned);
    Some(if last + 8.0 + reserve <= cap {
        widest.max(last + 8.0 + reserve)
    } else {
        widest
    })
}

/// Width of the media a message draws loose, without a bubble around it,
/// even when it replies: a sticker or a round video.
pub(super) fn loose_media_width(message: &Message) -> Option<f32> {
    match &message.content {
        Content::Sticker { media, .. } => Some(
            fit_sticker(
                media.width.unwrap_or(STICKER_SIDE as u32) as f32,
                media.height.unwrap_or(STICKER_SIDE as u32) as f32,
            )
            .x,
        ),
        Content::Video { note: true, .. } => Some(NOTE_SIDE),
        _ => None,
    }
}

/// Whether `message` is a sticker or round video replying to another: as
/// in WhatsApp, the media stays loose and only its quote sits on a card in
/// the bubble's colour, above it.
pub(super) fn loose_reply(message: &Message) -> bool {
    message.quoted.is_some() && loose_media_width(message).is_some()
}

/// Room between a loose reply's card and the quote inside it.
const REPLY_CARD_PAD: f32 = 4.0;

/// A loose reply's card width: the quote on one line, no narrower than the
/// media under it, so a short quote lines up with both its edges, and no
/// wider than the quote of any other reply.
pub(super) fn reply_card_width(
    ui: &egui::Ui,
    view: &View<'_>,
    quoted: &crate::model::Quoted,
    media: f32,
    cap: f32,
) -> f32 {
    let who = quoted_sender_name(view, quoted, &crate::i18n::gettext(view.locale, "You"));
    let summary = markup::plain(
        &quoted.summary_in(view.locale),
        &quote_mentions(view, quoted),
    );
    let line = |text: &str, font| {
        widgets::line(ui, text, font, view.palette.text, cap.max(1.0), 1)
            .size()
            .x
    };
    let text = line(&who, theme::semibold(12.5)).max(line(&summary, theme::regular(12.5)));
    let natural = text + QUOTE_BAR + 21.0 + 2.0 * REPLY_CARD_PAD;
    natural
        .max(media.min(cap))
        .min(CARD_WIDTH.min(cap))
        .max(0.0)
}

/// Draws a loose reply's quote on a card of its own in the bubble's colour.
fn reply_card(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    quoted: &crate::model::Quoted,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let fill = if message.from_me {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let rect = Frame::new()
        .inner_margin(Margin::same(REPLY_CARD_PAD as i8))
        .show(ui, |ui| {
            quote_block(
                ui,
                view,
                message,
                quoted,
                (width - 2.0 * REPLY_CARD_PAD).max(0.0),
                actions,
            );
        })
        .response
        .rect;
    if ui.is_rect_visible(rect) {
        ui.painter().set(
            backdrop,
            widgets::bubble_shape(&palette, rect, fill, None, ui.ctx().pixels_per_point()),
        );
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("reply-card"),
            rect,
        );
    });
}

/// Width of a quote's accent bar.
const QUOTE_BAR: f32 = 4.0;

/// Corner radius of a quote.
const QUOTE_RADIUS: u8 = 9;

/// How a quoted reply is coloured inside its bubble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct QuoteColours {
    pub(super) fill: Color32,
    pub(super) bar: Color32,
    pub(super) name: Color32,
    pub(super) text: Color32,
}

/// The bar and name take the quoted sender's colour.
pub(super) fn quote_colours(palette: &Palette, tint: impl FnOnce() -> Color32) -> QuoteColours {
    let tint = tint();
    QuoteColours {
        fill: palette.tint(0.045),
        bar: tint,
        name: tint,
        text: palette.text.gamma_multiply(0.85),
    }
}

/// Whether a quote is of one of our own messages.
fn quotes_me(view: &View<'_>, quoted: &crate::model::Quoted) -> bool {
    view.me == Some(quoted.sender.as_str())
}

/// The name a quote's block draws for its sender, and the message label
/// reads: `you` for our own message, otherwise the name `names_or` resolves,
/// which prefers a saved contact name to the one the quote carries.
fn quoted_sender_name(view: &View<'_>, quoted: &crate::model::Quoted, you: &str) -> String {
    if quotes_me(view, quoted) {
        return you.to_owned();
    }
    let resolved = (view.names_or)(&quoted.sender, quoted.sender_name.as_deref());
    preferred_quote_name(quoted, resolved, direct_peer(view, quoted), &view.chat.name)
}

fn direct_peer(view: &View<'_>, quoted: &crate::model::Quoted) -> bool {
    !view.chat.is_group()
        && quoted.sender == view.chat.id
        && quoted.chat.as_ref().is_none_or(|id| id == &view.chat.id)
}

/// Quotes store one line. Borrow a few more from an unchanged, already
/// loaded source in this chat. Never look up a private reply across chats.
fn quote_preview<'a>(
    view: &View<'a>,
    quoted: &'a crate::model::Quoted,
) -> std::borrow::Cow<'a, str> {
    loaded_quote_preview(view.loaded, &view.chat.id, view.locale, quoted)
}

fn reply_panel(message: &Message) -> bool {
    message.quoted.is_some()
        && matches!(
            message.content,
            Content::Text { preview: None, .. } | Content::Interactive { card: None, .. }
        )
}

fn quote_block(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    quoted: &crate::model::Quoted,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let mine = quotes_me(view, quoted);
    let who = quoted_sender_name(view, quoted, &crate::i18n::gettext(view.locale, "You"));
    let summary = quote_preview(view, quoted);
    let bubble = if message.from_me {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    let colours = quote_colours(&palette, || {
        quote_tint(
            &palette,
            bubble,
            mine,
            direct_peer(view, quoted),
            &quoted.sender,
        )
    });
    // Extend just the background into the bubble padding. The reply text
    // and its timestamp keep the same baseline and inset as other messages.
    let bleed = if reply_panel(message) {
        (text_margin(&palette).left - 4) as f32
    } else {
        0.0
    };
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let response = Frame::new()
        .inner_margin(Margin {
            left: QUOTE_BAR as i8 + 11 - bleed as i8,
            right: 10 - bleed as i8,
            top: 8,
            bottom: 11,
        })
        .show(ui, |ui| {
            // Include frame margins in the settled width. Use a bounded,
            // left-aligned layout because own bubbles inherit right-to-left flow.
            let inner_width = (width + 2.0 * bleed - QUOTE_BAR - 21.0).max(0.0);
            ui.allocate_ui_with_layout(
                vec2(inner_width, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(inner_width);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    widgets::rich_text(ui, &who, theme::bold(13.0), colours.name);
                    let style = markup::Style {
                        message_emoji: true,
                        size: 12.5,
                        color: colours.text,
                        secondary: colours.text,
                        link: colours.text,
                        mention: colours.text,
                    };
                    let body = markup::layout_rows(
                        ui,
                        &summary,
                        &quote_mentions(view, quoted),
                        &style,
                        inner_width.max(1.0),
                        3,
                    );
                    let (rect, _) = ui.allocate_exact_size(body.galley.size(), Sense::hover());
                    if ui.is_rect_visible(rect) {
                        markup::paint(ui, &body, rect.min, colours.text);
                    }
                },
            );
        })
        .response;
    let panel = response.rect.expand2(vec2(bleed, 0.0));
    ui.painter().set(
        backdrop,
        egui::Shape::rect_filled(panel, QUOTE_RADIUS, colours.fill),
    );
    // The bar runs the quote's full height along its rounded left edge.
    let bar = Rect::from_min_size(panel.min, vec2(QUOTE_BAR, panel.height()));
    ui.painter()
        .with_clip_rect(bar)
        .rect_filled(panel, QUOTE_RADIUS, colours.bar);
    ui.ctx().data_mut(|data| {
        data.insert_temp(bubble_id(&view.chat.id, &message.id).with("quote"), panel);
    });
    let response = ui
        .interact(
            panel,
            ui.scope_id().with(("quote", &message.id, &quoted.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        actions.push(quote_jump_action(quoted));
    }
}

/// Diameter of the tinted disc behind a call entry's glyph.
const CALL_BADGE: f32 = 36.0;

/// Size of the glyph inside it.
const CALL_GLYPH: f32 = 18.0;

/// Room between the disc and the words.
const CALL_BADGE_GAP: f32 = 10.0;

/// Room between the title and the line under it.
const CALL_LINE_GAP: f32 = 2.0;

/// Height of the time's line, as [`footer`] draws it.
const FOOTER_HEIGHT: f32 = 15.0;

/// Draws a call entry as WhatsApp does: the glyph in a tinted disc, centred
/// on the title and the detail beside it, and the time at the end of the
/// detail's line when it fits there. Painted at measured positions inside one
/// allocation, so an own bubble's right-to-left layout cannot reorder or
/// stretch it. Returns the time's slot, or `None` when the time needs a line
/// of its own.
fn call_entry(
    ui: &mut egui::Ui,
    palette: &Palette,
    entry: &super::super::calls::Entry,
    locale: crate::i18n::Locale,
    tint: Color32,
    width: f32,
    reserve: f32,
) -> Option<Rect> {
    let title = entry.title(locale);
    let detail = entry.detail(locale);
    let title_galley =
        ui.painter()
            .layout_no_wrap(title.clone(), theme::medium(14.0), palette.text);
    let detail_galley = detail.as_ref().map(|detail| {
        ui.painter()
            .layout_no_wrap(detail.clone(), theme::regular(12.5), palette.secondary)
    });
    let detail_width = detail_galley.as_ref().map_or(0.0, |galley| galley.size().x);
    // The time follows the detail on its line, 8 points after it as after a
    // text's last line; with no detail it has that line to itself.
    let gap = if detail_galley.is_some() { 8.0 } else { 0.0 };
    let lead = CALL_BADGE + CALL_BADGE_GAP;
    let inline = lead + detail_width + gap + reserve <= width;
    let second_width = if inline {
        detail_width + gap + reserve
    } else {
        detail_width
    };
    let second_height = match (&detail_galley, inline) {
        (Some(galley), true) => galley.size().y.max(FOOTER_HEIGHT),
        (Some(galley), false) => galley.size().y,
        (None, true) => FOOTER_HEIGHT,
        (None, false) => 0.0,
    };
    let block_height = title_galley.size().y
        + if second_height > 0.0 {
            CALL_LINE_GAP + second_height
        } else {
            0.0
        };
    let content_width = lead + title_galley.size().x.max(second_width);
    // Span the bubble when a sender's name above made it wider, so the time
    // keeps to the bubble's end as it does under text.
    let row_width = content_width
        .max(ui.min_rect().width())
        .min(width.max(content_width));
    let (rect, response) = ui.allocate_exact_size(
        vec2(row_width, block_height.max(CALL_BADGE)),
        Sense::hover(),
    );
    response.widget_info(|| {
        let label = match &detail {
            Some(detail) => format!("{title}, {detail}"),
            None => title.clone(),
        };
        egui::WidgetInfo::labeled(egui::Role::Label, true, label)
    });
    let badge = Rect::from_center_size(
        pos2(rect.left() + CALL_BADGE / 2.0, rect.center().y),
        Vec2::splat(CALL_BADGE),
    );
    let text_left = badge.right() + CALL_BADGE_GAP;
    let top = rect.center().y - block_height / 2.0;
    let second_top = top + title_galley.size().y + CALL_LINE_GAP;
    let second_middle = second_top + second_height / 2.0;
    if ui.is_rect_visible(rect) {
        ui.painter()
            .circle_filled(badge.center(), CALL_BADGE / 2.0, tint.gamma_multiply(0.16));
        theme::paint_icon(
            ui,
            entry.icon(),
            Rect::from_center_size(badge.center(), Vec2::splat(CALL_GLYPH)),
            CALL_GLYPH,
            tint,
        );
        ui.painter()
            .galley(pos2(text_left, top), title_galley, palette.text);
        if let Some(galley) = detail_galley {
            let at = pos2(text_left, second_middle - galley.size().y / 2.0);
            ui.painter().galley(at, galley, palette.secondary);
        }
    }
    inline.then(|| {
        Rect::from_min_size(
            pos2(rect.right() - reserve, second_middle - FOOTER_HEIGHT / 2.0),
            vec2(reserve, FOOTER_HEIGHT),
        )
    })
}

/// Keeps row contents left-to-right inside right-aligned own bubbles.
fn mirrored_row(
    ui: &mut egui::Ui,
    own: bool,
    first: impl FnOnce(&mut egui::Ui),
    second: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        if own {
            second(ui);
            first(ui);
        } else {
            first(ui);
            second(ui);
        }
    });
}

/// Size of the forwarded label's arrow.
const FORWARDED_ICON: f32 = 14.0;

/// Gap between the forwarded label's arrow and its word.
const FORWARDED_GAP: f32 = 4.0;

/// Height of the forwarded label's line: its word's height, without the
/// taller line an icon and a label in a row would take.
const FORWARDED_HEIGHT: f32 = 15.0;

/// Reserves the line for a forwarded message's label at the top of its
/// bubble and returns that space with the laid-out word, for
/// [`paint_forwarded_label`] once the bubble's contents are measured.
fn forwarded_label(
    ui: &mut egui::Ui,
    locale: crate::i18n::Locale,
    palette: &Palette,
) -> (Rect, std::sync::Arc<egui::Galley>) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &crate::i18n::gettext(locale, "Forwarded"),
        0.0,
        egui::TextFormat {
            font_id: theme::regular(12.5),
            color: palette.dim,
            italics: true,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let width = FORWARDED_ICON + FORWARDED_GAP + galley.size().x;
    let (reserved, response) =
        ui.allocate_exact_size(vec2(width, FORWARDED_HEIGHT), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Label,
            true,
            crate::i18n::gettext(locale, "Forwarded").as_ref(),
        )
    });
    // Sit closer to what follows than the bubble's usual spacing.
    ui.add_space(-1.0);
    (reserved, galley)
}

/// Paints a forwarded label with its left edge at `at`, as WhatsApp does:
/// at the start of the bubble on either side. Returns where it went.
fn paint_forwarded_label(
    ui: &egui::Ui,
    palette: &Palette,
    at: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
) -> Rect {
    let rect = Rect::from_min_size(
        at,
        vec2(
            FORWARDED_ICON + FORWARDED_GAP + galley.size().x,
            FORWARDED_HEIGHT,
        ),
    );
    let icon = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - FORWARDED_ICON / 2.0),
        Vec2::splat(FORWARDED_ICON),
    );
    theme::paint_icon(ui, Icon::Forward, icon, FORWARDED_ICON, palette.dim);
    ui.painter().galley(
        pos2(
            icon.right() + FORWARDED_GAP,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        palette.dim,
    );
    rect
}

/// Painted size of the star mark in the bubble footer.
const FOOTER_MARK: f32 = 13.0;

/// One gap: time to the mark.
const FOOTER_MARK_GAP: f32 = 8.0;

/// Room one visible mark keeps next to the clock.
pub(super) const FOOTER_MARK_SLOT: f32 = FOOTER_MARK + FOOTER_MARK_GAP;

pub(super) const FOOTER_STAR: Color32 = Color32::from_rgb(0xEA, 0xB3, 0x08);

/// The clock's own width at the footer's size: the floor a footer starts from,
/// and the one part of it that depends on the reader's clock format.
pub(super) fn clock_width(ui: &egui::Ui, message: &Message) -> f32 {
    ui.painter()
        .layout_no_wrap(
            crate::util::clock(message.timestamp),
            theme::regular(11.0),
            Color32::WHITE,
        )
        .size()
        .x
}

/// Width of the message footer, including the room its marks take.
pub(super) fn footer_width(
    ui: &egui::Ui,
    locale: crate::i18n::Locale,
    message: &Message,
    starred: bool,
    pinned: bool,
) -> f32 {
    let font = theme::regular(11.0);
    let time = clock_width(ui, message);
    let edited = if message.edited {
        ui.painter()
            .layout_no_wrap(
                crate::i18n::gettext(locale, "edited").into_owned(),
                font,
                Color32::WHITE,
            )
            .size()
            .x
            + 4.0
    } else {
        0.0
    };
    let not_sent = if not_sent(message) {
        ui.painter()
            .layout_no_wrap(
                crate::i18n::gettext(locale, "Not sent").into_owned(),
                theme::medium(11.0),
                Color32::WHITE,
            )
            .size()
            .x
            + 6.0
    } else {
        0.0
    };
    // Only a message that carries a mark reserves its slot, as WhatsApp does:
    // a plain footer is the clock and the ticks alone. Starring or pinning
    // grows that bubble's footer by one slot each.
    let marks =
        if starred { FOOTER_MARK_SLOT } else { 0.0 } + if pinned { FOOTER_MARK_SLOT } else { 0.0 };
    time + edited + not_sent + if message.from_me { 19.0 } else { 0.0 } + marks
}

/// Whether the message's time and ticks sit over its picture rather than
/// on a line of their own: a picture without a caption, as in WhatsApp.
fn time_over_picture(message: &Message) -> bool {
    matches!(message.content, Content::Image { caption: None, .. })
}

/// The ticks a message in this view shows (see [`display_delivery`]).
fn shown_delivery(view: &View<'_>, message: &Message) -> Delivery {
    display_delivery(
        message.status,
        message.from_me,
        view.chat.kind,
        view.account_receipts_off,
    )
}

/// Whether a picture stands without a bubble, as Messages draws a photo
/// with nothing else in its message: it takes the bubble's round shape
/// itself. A quote or the forwarded label keeps the bubble around it.
pub(super) fn bare_picture(palette: &Palette, message: &Message) -> bool {
    palette.bubbles == theme::BubbleStyle::Messages
        && time_over_picture(message)
        && message.quoted.is_none()
        && !message.forwarded
}

/// How round a picture's corners are: a bubble's, when it has none.
pub(super) fn picture_radius(palette: &Palette, message: &Message) -> f32 {
    if bare_picture(palette, message) {
        f32::from(widgets::MESSAGES_BUBBLE_RADIUS)
    } else {
        6.0
    }
}

/// Space between a picture's edges and the time drawn over it: the scrim
/// around the time keeps a few points clear of the rounded corner.
const OVER_PICTURE_INSET: Vec2 = vec2(10.0, 6.0);

/// Paints the time and ticks over the bottom corner of a picture without a
/// caption, in white on a soft dark scrim so they read on any picture.
pub(super) fn footer_over_picture(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    picture: Rect,
    starred: bool,
    pinned: bool,
    actions: &mut Vec<Action>,
) {
    let palette = &view.palette;
    let font = theme::regular(11.0);
    let time =
        ui.painter()
            .layout_no_wrap(crate::util::clock(message.timestamp), font, Color32::WHITE);
    let failed = not_sent(message).then(|| {
        ui.painter().layout_no_wrap(
            crate::i18n::gettext(view.locale, "Not sent").into_owned(),
            theme::medium(11.0),
            Color32::WHITE,
        )
    });
    let tick_width = if message.from_me { 19.0 } else { 0.0 };
    let marks =
        if starred { FOOTER_MARK_SLOT } else { 0.0 } + if pinned { FOOTER_MARK_SLOT } else { 0.0 };
    let width = time.size().x
        + failed.as_ref().map_or(0.0, |galley| galley.size().x + 6.0)
        + tick_width
        + marks;
    let row = Rect::from_min_max(
        pos2(
            picture.right() - OVER_PICTURE_INSET.x - width,
            picture.bottom() - OVER_PICTURE_INSET.y - 15.0,
        ),
        picture.right_bottom() - OVER_PICTURE_INSET,
    );
    if ui.is_rect_visible(picture) {
        let scrim = row.expand2(vec2(6.0, 2.0)).intersect(picture);
        ui.painter()
            .rect_filled(scrim, scrim.height() / 2.0, Color32::from_black_alpha(110));
    }
    let mut x = row.right();
    if message.from_me {
        let ticks = Rect::from_center_size(pos2(x - 7.5, row.center().y), Vec2::splat(15.0));
        widgets::ticks_in(
            ui,
            palette,
            ticks,
            shown_delivery(view, message),
            Color32::WHITE,
        );
        x -= tick_width;
    }
    x -= time.size().x;
    ui.painter().galley(
        pos2(x, row.center().y - time.size().y / 2.0),
        time,
        Color32::WHITE,
    );
    let status =
        Rect::from_x_y_ranges(x..=row.right(), row.center().y - 7.5..=row.center().y + 7.5);
    status_opens_info(ui, view, message, status, actions);
    if let Some(failed) = failed {
        x -= failed.size().x + 6.0;
        let label = Rect::from_min_size(
            pos2(x, row.center().y - failed.size().y / 2.0),
            failed.size(),
        );
        ui.painter().galley(label.min, failed, Color32::WHITE);
        let status = Rect::from_min_max(label.min, pos2(row.right(), label.max.y));
        let response = ui.interact(
            status,
            ui.scope_id().with(("not-sent", &message.id)),
            Sense::hover(),
        );
        let hint = crate::i18n::gettext(
            view.locale,
            "This message could not be sent, and FS Whats will not retry it. Send it again yourself.",
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, hint.as_ref()));
        response.on_hover_text(hint);
    }
    if pinned {
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::Pin,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, row.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            Color32::WHITE,
        );
    }
    if starred {
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::StarFill,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, row.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            FOOTER_STAR,
        );
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(footer_id(&message.chat, &message.id), row);
    });
}

/// Clicking our time and ticks opens "Message info", as in WhatsApp.
fn status_opens_info(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    status: Rect,
    actions: &mut Vec<Action>,
) {
    if !has_message_info(message) {
        return;
    }
    let label = crate::i18n::gettext(view.locale, "Message info");
    let response = ui.interact(
        status.expand(2.0),
        ui.scope_id().with(("status", &message.id)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&*label);
    if response.clicked() {
        actions.push(Action::ShowDialog(Dialog::MessageInfo {
            chat: message.chat.clone(),
            message: message.id.clone(),
        }));
    }
}

fn not_sent(message: &Message) -> bool {
    message.from_me && message.status == Delivery::Failed
}

/// Paints the time and ticks at the bubble's right edge without widening it.
pub(super) fn footer(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    slot: Option<Rect>,
    starred: bool,
    pinned: bool,
    actions: &mut Vec<Action>,
) {
    let palette = &view.palette;
    let font = theme::regular(11.0);
    let time = ui.painter().layout_no_wrap(
        crate::util::clock(message.timestamp),
        font.clone(),
        palette.secondary,
    );
    let edited = message.edited.then(|| {
        ui.painter().layout_no_wrap(
            crate::i18n::gettext(view.locale, "edited").into_owned(),
            font,
            palette.dim,
        )
    });
    // A red dot alone does not say what went wrong or what to do. The word
    // uses the text colour: the danger red on an outgoing bubble is too faint
    // to read, and the red icon beside it already carries the alarm.
    let failed = not_sent(message).then(|| {
        ui.painter().layout_no_wrap(
            crate::i18n::gettext(view.locale, "Not sent").into_owned(),
            theme::medium(11.0),
            palette.text,
        )
    });
    let tick_width = if message.from_me { 19.0 } else { 0.0 };
    let width = time.size().x
        + edited.as_ref().map_or(0.0, |galley| galley.size().x + 4.0)
        + failed.as_ref().map_or(0.0, |galley| galley.size().x + 6.0)
        + tick_width;
    let rect = match slot {
        Some(slot) => slot,
        None => {
            let row_width = ui.min_rect().width().max(width);
            let (rect, _) = ui.allocate_exact_size(vec2(row_width, 15.0), Sense::hover());
            rect
        }
    };
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            footer_id(&message.chat, &message.id),
            Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max),
        );
    });
    let mut x = rect.right();
    if message.from_me {
        let ticks = Rect::from_center_size(pos2(x - 7.5, rect.center().y), Vec2::splat(15.0));
        widgets::ticks(ui, palette, ticks, shown_delivery(view, message));
        x -= tick_width;
    }
    x -= time.size().x;
    ui.painter().galley(
        pos2(x, rect.center().y - time.size().y / 2.0),
        time,
        palette.secondary,
    );
    let status = Rect::from_x_y_ranges(
        x..=rect.right(),
        rect.center().y - 7.5..=rect.center().y + 7.5,
    );
    status_opens_info(ui, view, message, status, actions);
    if pinned {
        // Left of the clock, in the room `footer_width` counted for it.
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::Pin,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, rect.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            palette.secondary,
        );
    }
    if let Some(edited) = edited {
        x -= edited.size().x + 4.0;
        ui.painter().galley(
            pos2(x, rect.center().y - edited.size().y / 2.0),
            edited,
            palette.dim,
        );
    }
    if let Some(failed) = failed {
        x -= failed.size().x + 6.0;
        let label = Rect::from_min_size(
            pos2(x, rect.center().y - failed.size().y / 2.0),
            failed.size(),
        );
        ui.painter().galley(label.min, failed, palette.text);
        // Explain on hover and to screen readers; hovering takes no clicks
        // from the bubble.
        let status = Rect::from_min_max(label.min, pos2(rect.right(), label.max.y));
        let response = ui.interact(
            status,
            ui.scope_id().with(("not-sent", &message.id)),
            Sense::hover(),
        );
        let hint = crate::i18n::gettext(
            view.locale,
            "This message could not be sent, and FS Whats will not retry it. Send it again yourself.",
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, hint.as_ref()));
        response.on_hover_text(hint);
    }
    if starred {
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::StarFill,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, rect.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            FOOTER_STAR,
        );
    }
}

pub(super) fn reactions(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let groups = reaction_groups(message);
    let mine = message.reactions.iter().any(|reaction| reaction.from_me);
    let label = format!(
        "{} {}",
        groups
            .iter()
            .take(3)
            .map(|(emoji, _)| *emoji)
            .collect::<Vec<_>>()
            .join(" "),
        message.reactions.len()
    );
    let line = widgets::line(ui, &label, theme::regular(13.0), palette.text, 200.0, 1);
    let (_, rect) = ui.allocate_space(line.size() + vec2(12.0, 6.0));
    ui.ctx()
        .data_mut(|data| data.insert_temp(reactions_rect_id(&message.chat, &message.id), rect));
    let response = ui.interact(
        rect,
        bubble_id(&message.chat, &message.id).with("reactions"),
        Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        let mut shadow = palette.bubble_shadow();
        shadow.color = shadow.color.gamma_multiply(0.6);
        ui.painter()
            .add(shadow.as_shape(rect, CornerRadius::from(rect.height() / 2.0)));
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, palette.overlay);
        ui.painter().rect_stroke(
            rect,
            rect.height() / 2.0,
            Stroke::new(1.0, if mine { palette.accent } else { palette.chat }),
            egui::StrokeKind::Inside,
        );
        line.paint(ui, rect.center() - line.size() / 2.0, palette.text);
    }
    let name = |reaction: &crate::model::Reaction| {
        if reaction.from_me {
            crate::i18n::gettext(view.locale, "You").into_owned()
        } else {
            (view.names_or)(&reaction.sender, None)
        }
    };
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(
            groups
                .iter()
                .map(|(emoji, people)| {
                    format!(
                        "{emoji}: {}",
                        people
                            .iter()
                            .map(|reaction| name(reaction))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    egui::Popup::menu(&response)
        .id(bubble_id(&message.chat, &message.id).with("reaction-list"))
        .width(280.0)
        .frame(widgets::menu_frame(&palette))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            egui::ScrollArea::horizontal()
                .id_salt("reaction-summary")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let own = own_reaction(message);
                        for (emoji, people) in &groups {
                            if summary_chip(ui, view, message, emoji, people.len(), own) {
                                // Ours removes it, any other sends it, as
                                // the menu's quick reactions do.
                                actions.push(Action::React {
                                    chat: view.chat.id.clone(),
                                    message: message.id.clone(),
                                    emoji: reaction_choice(own, emoji),
                                });
                                ui.close();
                            }
                        }
                    });
                });
            widgets::menu_separator(ui, &palette);
            // Each row names its emoji only when the list mixes several: with
            // one, the summary above already says it. The list takes the
            // popup's width, so its scroll bar runs along the popup's edge
            // rather than beside the longest name, and the emoji line up at
            // the right, clear of the bar (#1270).
            let mixed = groups.len() > 1;
            let scroll = ui.spacing().scroll;
            let bar_room = scroll.bar_width + scroll.bar_outer_margin;
            let mut emoji_rects = Vec::new();
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (emoji, people) in &groups {
                        for reaction in people {
                            ui.horizontal(|ui| {
                                let who = name(reaction);
                                let id = if reaction.from_me {
                                    view.me.unwrap_or(&reaction.sender)
                                } else {
                                    &reaction.sender
                                };
                                widgets::avatar(
                                    ui,
                                    &palette,
                                    &who,
                                    id,
                                    28.0,
                                    view.avatars.get(id).and_then(|path| path.as_deref()),
                                );
                                if reaction.from_me {
                                    if ui
                                        .add_enabled(view.chat.can_send(), egui::Button::new(&who))
                                        .on_hover_text(crate::i18n::gettext(
                                            view.locale,
                                            "Remove reaction",
                                        ))
                                        .clicked()
                                    {
                                        actions.push(Action::React {
                                            chat: view.chat.id.clone(),
                                            message: message.id.clone(),
                                            emoji: String::new(),
                                        });
                                        ui.close();
                                    }
                                } else {
                                    theme::text(ui, who, theme::regular(13.0), palette.text);
                                }
                                if mixed {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add_space(bar_room);
                                            let drawn = widgets::rich_text(
                                                ui,
                                                emoji,
                                                theme::regular(16.0),
                                                palette.text,
                                            );
                                            emoji_rects.push(drawn.rect);
                                        },
                                    );
                                }
                            });
                        }
                    }
                });
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    reaction_list_emoji_id(&message.chat, &message.id),
                    emoji_rects,
                )
            });
        });
}

/// One emoji of a reaction list's summary with how many sent it, as a chip
/// that reacts with the same emoji, or takes ours back when it is ours (then
/// ringed in the accent). Returns whether it was clicked.
fn summary_chip(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    emoji: &str,
    count: usize,
    own: Option<&str>,
) -> bool {
    let palette = view.palette;
    let ours = own == Some(emoji);
    let enabled = view.chat.can_send();
    let line = widgets::line(
        ui,
        &format!("{emoji} {count}"),
        theme::regular(13.0),
        palette.text,
        120.0,
        1,
    );
    let (rect, _) = ui.allocate_exact_size(line.size() + vec2(16.0, 8.0), Sense::hover());
    let response = ui.interact(
        rect,
        reaction_chip_id(&message.chat, &message.id, emoji),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let label = if ours {
        crate::i18n::gettext(view.locale, "Remove your reaction").into_owned()
    } else {
        crate::i18n::gettext(view.locale, "React with {emoji}").replace("{emoji}", emoji)
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
    // A chip past the summary's edge scrolls into view when it takes focus.
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, rect.height() / 2.0);
    if ui.is_rect_visible(rect) {
        let radius = rect.height() / 2.0;
        if ours {
            ui.painter()
                .rect_filled(rect, radius, palette.surface_active);
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.5, palette.accent),
                egui::StrokeKind::Inside,
            );
        } else if enabled && response.hovered() {
            ui.painter()
                .rect_filled(rect, radius, palette.surface_hover);
        }
        line.paint(ui, rect.center() - line.size() / 2.0, palette.text);
    }
    if !enabled {
        return false;
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
}

/// Draws batch actions for the selected messages, including separate deletion choices.
fn selection_menu(
    ui: &mut egui::Ui,
    view: &View<'_>,
    messages: &[Message],
    selected: &[String],
    actions: &mut Vec<Action>,
) {
    selection_delete_items(
        ui,
        &view.palette,
        view.locale,
        &view.chat.id,
        selection_can_revoke(messages, selected, view.now),
        selected,
        actions,
    );
}

/// Where the bubble currently being drawn records a right-clicked link.
/// Cleared before each bubble draws its contents so nested bodies (album
/// member captions, carousel cards) report to their enclosing bubble.
fn right_clicked_link_id() -> egui::Id {
    egui::Id::unique("bubble-right-clicked-link")
}

/// Returns the link under `pos` inside laid-out message text at `origin`.
pub(super) fn link_at_pos(
    laid: &markup::Text,
    origin: egui::Pos2,
    pos: egui::Pos2,
) -> Option<&str> {
    if laid.links().is_empty()
        || !laid
            .galley
            .rows
            .iter()
            .any(|row| Rect::from_min_size(origin + row.pos.to_vec2(), row.row.size).contains(pos))
    {
        return None;
    }
    let cursor = laid.galley.cursor_from_pos(pos - origin);
    laid.link_at(cursor.index.0)
}

fn quote_mentions(view: &View<'_>, quoted: &crate::model::Quoted) -> Vec<markup::Mention> {
    quoted
        .mentions
        .iter()
        .map(|mention| markup::Mention {
            user: mention.user.clone(),
            name: (view.mention_names)(&mention.id),
        })
        .collect()
}

/// Draws a message body and returns optional footer space on its last line.
pub(super) fn content(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    width: f32,
    reserve: f32,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let palette = view.palette;
    let own = message.from_me;
    // Add non-text messages to cross-message transcript copies.
    let has_body = match &message.content {
        Content::Text { .. } => true,
        // Image-only cards and carousels without a body draw no text.
        Content::Interactive { card, .. } => card.as_ref().is_none_or(|card| {
            !card.body.is_empty() || (card.image.is_none() && card.carousel.is_empty())
        }),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => caption.is_some(),
        _ => false,
    };
    if !has_body && let Some(copy_rows) = view.copy_rows {
        copy_rows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(transcript_row(view, message, String::new(), Vec::new()));
    }
    match &message.content {
        Content::Interactive { text, card } => {
            let Some(card) = card else {
                let span = message.quoted.is_some().then_some(width);
                return rich_body(ui, view, message, text, width, Some(reserve), span, actions);
            };
            if !card.carousel.is_empty() {
                carousel(ui, view, message, card, width, actions);
                return None;
            }
            if let Some(image) = &card.image {
                picture(ui, view, message, image, width, None, actions);
                ui.add_space(4.0);
                if card.body.is_empty() {
                    return None;
                }
            }
            let fallback = crate::i18n::gettext(view.locale, "Interactive message");
            let body = if card.body.is_empty() {
                fallback.as_ref()
            } else {
                card.body.as_str()
            };
            rich_body(
                ui,
                view,
                message,
                body,
                width,
                Some(reserve),
                Some(width),
                actions,
            )
        }
        Content::Text { text, preview } => {
            if let Some(preview) = preview {
                preview_card(ui, view, message, preview, width, actions);
            }
            let span = (message.quoted.is_some() || preview.is_some()).then_some(width);
            rich_body(ui, view, message, text, width, Some(reserve), span, actions)
        }
        Content::Image {
            caption,
            media,
            motion,
        } => {
            let drawn = picture(ui, view, message, media, width, None, actions);
            if let Some(motion) = motion {
                motion_clip(ui, view, message, motion, drawn, actions);
            }
            ui.ctx().data_mut(|data| {
                data.insert_temp(bubble_id(&view.chat.id, &message.id).with("picture"), drawn);
            });
            let Some(caption) = caption else {
                // The time and ticks go over the picture's corner.
                return Some(drawn);
            };
            let drawn = drawn.width();
            {
                // Wrap the caption to the settled image or quote width.
                let wrap = if message.quoted.is_some() {
                    width.max(drawn)
                } else {
                    drawn
                };
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    wrap,
                    Some(reserve),
                    Some(wrap),
                    actions,
                )
            }
        }
        Content::Sticker {
            media,
            animated,
            audio,
        } => {
            let drawn = picture(ui, view, message, media, width, Some(*animated), actions);
            if let Some(audio) = audio {
                sticker_sound(ui, view, message, audio, drawn, actions);
            }
            None
        }
        Content::Video {
            caption,
            media,
            seconds,
            gif,
            note,
        } => {
            let drawn = if *note {
                video_note(ui, view, message, media, *seconds, actions)
            } else {
                video(ui, view, message, media, *seconds, *gif, width, actions)
            };
            caption.as_ref().and_then(|caption| {
                let wrap = if message.quoted.is_some() {
                    width.max(drawn)
                } else {
                    drawn
                };
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    wrap,
                    Some(reserve),
                    Some(wrap),
                    actions,
                )
            })
        }
        Content::Audio {
            media,
            seconds,
            waveform,
            ..
        } => voice_player(
            ui, view, message, media, *seconds, waveform, width, reserve, actions,
        ),
        Content::Document {
            media,
            file_name,
            caption,
            pages,
        } => {
            let mut detail = Vec::new();
            detail.extend(page_count(view.locale, *pages));
            detail.push(crate::util::bytes(media.size));
            attachment(
                ui,
                view,
                message,
                media,
                Icon::FileText,
                file_name,
                &detail.join(" · "),
                width,
                actions,
            );
            caption.as_ref().and_then(|caption| {
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    width,
                    Some(reserve),
                    Some(width),
                    actions,
                )
            })
        }
        Content::Location {
            latitude,
            longitude,
            name,
            address,
        } => {
            let title = name
                .clone()
                .unwrap_or_else(|| crate::i18n::gettext(view.locale, "Location").into_owned());
            // A spot sent from here names no place, so the coordinates take the
            // line an address would.
            let detail = address.clone().or_else(|| {
                Some(
                    Spot {
                        latitude: *latitude,
                        longitude: *longitude,
                    }
                    .text(),
                )
            });
            location_card(
                ui,
                view,
                message,
                &message.id,
                &title,
                detail,
                None,
                (*latitude, *longitude),
                actions,
            );
            None
        }
        Content::LiveLocation {
            latitude,
            longitude,
            sequence,
            updated,
            ..
        } => {
            let over = message
                .content
                .live_location_over(message.timestamp, view.now);
            if !over {
                let until_expiry =
                    (message.timestamp + crate::model::LIVE_LOCATION_LIMIT - view.now).max(1);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(until_expiry as u64));
            }
            let (title, detail, note) = shared_card::live_text(view.locale, message, view.now);
            // Each position gets its own preview, as a later one replaces the first.
            let key = format!("{}-{sequence}-{updated}", message.id);
            location_card(
                ui,
                view,
                message,
                &key,
                &title,
                detail,
                note,
                (*latitude, *longitude),
                actions,
            );
            None
        }
        Content::Contact {
            display_name,
            vcard,
        } => {
            let icon = |ui: &mut egui::Ui| {
                theme::icon(ui, Icon::Contact, 18.0, palette.accent);
            };
            let details = shared_contact_details(vcard, display_name);
            mirrored_row(ui, own, icon, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    let name = details
                        .as_ref()
                        .map_or(display_name.as_str(), |contact| contact.name.as_str());
                    widgets::rich_text(ui, name, theme::medium(14.0), palette.text);
                    if let Some(contact) = details.as_ref() {
                        theme::text(
                            ui,
                            shared_contact_number(contact),
                            theme::regular(12.5),
                            palette.secondary,
                        );
                    }
                    if let Some(SharedContact {
                        account: Some(account),
                        first_name,
                        ..
                    }) = details.as_ref()
                    {
                        let id = format!("{account}@s.whatsapp.net");
                        ui.horizontal(|ui| {
                            if theme::pill_button(
                                ui,
                                &palette,
                                crate::i18n::gettext(view.locale, "Chat").as_ref(),
                                true,
                            )
                            .clicked()
                            {
                                actions.push(Action::StartChat {
                                    id: id.clone(),
                                    name: name.to_owned(),
                                    dismiss_dialog: true,
                                });
                            }
                            if !view.contacts.contains_key(&id)
                                && theme::pill_button(
                                    ui,
                                    &palette,
                                    crate::i18n::gettext(view.locale, "Add").as_ref(),
                                    false,
                                )
                                .clicked()
                            {
                                // Split where the card's first name ends, so a
                                // first name of several words stays whole.
                                let (first, last) =
                                    crate::util::editor_names(name, first_name.as_deref());
                                actions.push(Action::NewContact {
                                    phone: format!("+{account}"),
                                    first,
                                    last,
                                    to_phone: None,
                                });
                            }
                        });
                    }
                });
            });
            None
        }
        Content::StickerPack {
            name,
            publisher,
            count,
            caption,
        } => {
            let icon = |ui: &mut egui::Ui| {
                theme::icon(ui, Icon::Sticker, 20.0, palette.accent);
            };
            mirrored_row(ui, own, icon, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    widgets::rich_text(ui, name, theme::medium(14.0), palette.text);
                    let detail = shared_card::pack_detail(view.locale, publisher, *count);
                    widgets::rich_text(ui, &detail, theme::regular(12.5), palette.secondary);
                    if let Some(caption) = caption {
                        widgets::rich_text(ui, caption, theme::regular(13.5), palette.text);
                    }
                    if theme::link(
                        ui,
                        crate::i18n::gettext(view.locale, "View stickers"),
                        theme::regular(12.5),
                        palette.link,
                    )
                    .clicked()
                    {
                        actions.push(Action::ViewStickerPack(message.id.clone()));
                    }
                });
            });
            None
        }
        Content::Poll { .. } => {
            ballot_fixture::ballot(
                ui,
                &palette,
                view.locale,
                message,
                width,
                view.connected,
                view.poll_voting
                    .contains(&(message.chat.clone(), message.id.clone())),
                actions,
            );
            None
        }
        Content::Call {
            video,
            status,
            duration,
            group,
            participants,
        } => {
            let entry = super::super::calls::Entry {
                from_me: own,
                video: *video,
                status: *status,
                duration: *duration,
                group: *group,
                participants: *participants,
            };
            let tint = if status.is_bad() {
                palette.danger
            } else {
                palette.accent
            };
            call_entry(ui, &palette, &entry, view.locale, tint, width, reserve)
        }
        Content::Revoked => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::Ban, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(
                        ui,
                        crate::i18n::gettext(view.locale, "This message was deleted"),
                        theme::regular(13.5),
                        palette.secondary,
                    );
                },
            );
            None
        }
        Content::PhoneOnly {
            live_location: true,
            ..
        } => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::MapPin, 18.0, palette.accent);
                },
                |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        widgets::rich_text(
                            ui,
                            &crate::i18n::gettext(view.locale, "Live location"),
                            theme::medium(14.0),
                            palette.text,
                        );
                        widgets::rich_text(
                            ui,
                            &crate::i18n::gettext(
                                view.locale,
                                "Open WhatsApp on your phone to follow it.",
                            ),
                            theme::regular(12.5),
                            palette.secondary,
                        );
                    });
                },
            );
            None
        }
        Content::PhoneOnly {
            view_once, once, ..
        } => {
            let text = shared_card::phone_text(view.locale, *view_once, *once);
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::Smartphone, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(ui, text, theme::regular(13.5), palette.secondary);
                },
            );
            None
        }
        Content::Unsupported { what } => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::CircleAlert, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(
                        ui,
                        crate::i18n::gettext(view.locale, "Unsupported: {what}")
                            .replace("{what}", &crate::model::unsupported_kind(view.locale, what)),
                        theme::regular(13.5),
                        palette.secondary,
                    );
                },
            );
            None
        }
        Content::DisappearingTimer { .. } => {
            // Drawn as a centred system row by `bubble`, which returns before
            // the bubble is built. This arm only keeps the match exhaustive.
            None
        }
    }
}

/// Horizontal, independently cached cards with overlaid previous/next controls.
/// Keep a partial next card visible and preserve native wheel/touchpad scrolling.
pub(super) fn carousel(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    if !card.body.is_empty() {
        rich_body(
            ui,
            view,
            message,
            &card.body,
            width,
            None,
            Some(width),
            actions,
        );
        ui.add_space(4.0);
    }
    // Reserve a glimpse of the next card only when there is another card.
    let inset = if card.carousel.len() > 1 { 36.0 } else { 20.0 };
    let card_width = CAROUSEL_CARD_WIDTH.min((width - inset).max(140.0));
    let id = bubble_id(&message.chat, &message.id);
    for direction in [-1, 1] {
        ui.ctx().data_mut(|data| {
            data.remove::<Rect>(id.with(("carousel-arrow", direction)));
        });
    }
    let output = egui::ScrollArea::horizontal()
        .id_salt(("carousel", &message.chat, &message.id))
        .max_width(width)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true])
        .show_viewport(ui, |ui, viewport| {
            let strip = ui
                .with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = CAROUSEL_GAP;
                    for (index, child) in card.carousel.iter().enumerate() {
                        let row = carousel_row(message, index, child);
                        ui.push_id(("carousel-card", index), |ui| {
                            let response = Frame::new()
                                .fill(if message.from_me {
                                    view.palette.bubble_out
                                } else {
                                    view.palette.bubble_in
                                })
                                .corner_radius(10)
                                .inner_margin(Margin {
                                    left: 10,
                                    right: 10,
                                    top: 6,
                                    bottom: 5,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(card_width);
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                        ui.set_width(card_width);
                                        if child.image.is_some() {
                                            carousel_picture(
                                                ui, view, message, index, child, card_width,
                                                actions,
                                            );
                                        }
                                        if !child.body.is_empty() {
                                            rich_body(
                                                ui,
                                                view,
                                                &row,
                                                &child.body,
                                                card_width,
                                                None,
                                                Some(card_width),
                                                actions,
                                            );
                                        }
                                        interactive_buttons(
                                            ui, view, &row, child, card_width, actions,
                                        );
                                    });
                                });
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(
                                    bubble_id(&message.chat, &message.id)
                                        .with(("carousel-card", index)),
                                    response.response.rect,
                                )
                            });
                        });
                    }
                })
                .response
                .rect;
            let limit = (strip.width() - viewport.width()).max(0.0);
            let visible = Rect::from_min_size(
                pos2(strip.left() + viewport.left(), strip.top()),
                vec2(viewport.width(), strip.height()),
            );
            if limit > 1.0 {
                for direction in [-1, 1] {
                    let available = if direction < 0 {
                        viewport.left() > 1.0
                    } else {
                        viewport.left() < limit - 1.0
                    };
                    if !available {
                        continue;
                    }
                    let x = if direction < 0 {
                        visible.left() + 26.0
                    } else {
                        visible.right() - 26.0
                    };
                    let rect =
                        Rect::from_center_size(pos2(x, visible.center().y), Vec2::splat(40.0));
                    let arrow = carousel_arrow(
                        ui,
                        view.locale,
                        &view.palette,
                        rect,
                        id.with(("carousel-arrow", direction)),
                        direction < 0,
                    );
                    if arrow.clicked() {
                        let step = card_width + 20.0 + CAROUSEL_GAP;
                        let target = (viewport.left() + direction as f32 * step).clamp(0.0, limit);
                        // Issue this inside the horizontal ScrollArea so the
                        // conversation's vertical scroll cannot consume it.
                        ui.scroll_with_delta(vec2(viewport.left() - target, 0.0));
                    }
                }
            }
            visible
        });
    ui.ctx()
        .data_mut(|data| data.insert_temp(id.with("carousel-viewport"), output.inner));
}

fn carousel_arrow(
    ui: &mut egui::Ui,
    locale: crate::i18n::Locale,
    palette: &Palette,
    rect: Rect,
    id: egui::Id,
    previous: bool,
) -> egui::Response {
    let label = if previous {
        crate::i18n::gettext(locale, "Previous card")
    } else {
        crate::i18n::gettext(locale, "Next card")
    };
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_ref()));
    ui.ctx().data_mut(|data| data.insert_temp(id, rect));
    theme::reveal_focus(&response);
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() || response.has_focus() {
            palette.surface_hover
        } else {
            palette.overlay
        };
        ui.painter()
            .circle_filled(rect.center() + vec2(0.0, 2.0), 21.0, palette.shadow);
        ui.painter().circle_filled(rect.center(), 20.0, fill);
        ui.painter().circle_stroke(
            rect.center(),
            19.5,
            Stroke::new(
                1.0,
                if response.has_focus() {
                    palette.link
                } else {
                    palette.outline
                },
            ),
        );
        theme::paint_icon(
            ui,
            if previous {
                Icon::ChevronLeft
            } else {
                Icon::ChevronRight
            },
            rect,
            if response.is_pointer_button_down_on() {
                21.0
            } else {
                23.0
            },
            palette.text,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// Draws WhatsApp's media-album items as one compact grid with one batch
/// action, and returns where each member's tile was drawn.
fn album_content(
    ui: &mut egui::Ui,
    view: &View<'_>,
    messages: &[Message],
    width: f32,
    actions: &mut Vec<Action>,
) -> Vec<(Rect, String)> {
    let gap = 3.0;
    let columns = 2;
    let tile = ((width - gap * (columns - 1) as f32) / columns as f32).max(80.0);
    let mut tiles = Vec::with_capacity(messages.len());
    for (row, chunk) in messages.chunks(columns).enumerate() {
        // An own bubble lays out right to left; the grid keeps reading order.
        ui.allocate_ui_with_layout(
            vec2(tile * columns as f32 + gap, tile),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, message) in chunk.iter().enumerate() {
                    if let Some(rect) =
                        album_tile(ui, view, message, vec2(tile, tile), row, column, actions)
                    {
                        tiles.push((rect, message.id.clone()));
                    }
                }
            },
        );
    }

    for message in messages {
        let caption = match &message.content {
            Content::Image { caption, .. } | Content::Video { caption, .. } => caption.as_deref(),
            _ => None,
        };
        if let Some(caption) = caption.filter(|caption| !caption.is_empty()) {
            let _ = rich_body(
                ui,
                view,
                message,
                caption,
                width,
                None,
                Some(width),
                actions,
            );
        } else if let Some(copy_rows) = view.copy_rows {
            copy_rows
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(transcript_row(view, message, String::new(), Vec::new()));
        }
    }

    let missing: Vec<&Message> = messages
        .iter()
        .filter(|message| {
            message
                .content
                .media()
                .is_some_and(|media| media.path.is_none())
        })
        .collect();
    let files: Vec<(PathBuf, String)> = messages
        .iter()
        .filter_map(|message| {
            let path = message.content.media()?.path.as_ref()?;
            Some((path.clone(), attachment_name(&message.content, path)))
        })
        .collect();
    if !files.is_empty()
        && theme::pill_button(
            ui,
            &view.palette,
            &crate::i18n::gettext(view.locale, "Save all…"),
            true,
        )
        .clicked()
    {
        actions.push(Action::SaveAttachments { files });
    }
    if !missing.is_empty() {
        let downloading = missing.iter().all(|message| {
            message
                .content
                .media()
                .is_some_and(|media| matches!(media.state, MediaState::Downloading))
        });
        if theme::pill_button(
            ui,
            &view.palette,
            &if downloading {
                crate::i18n::gettext(view.locale, "Downloading…")
            } else {
                crate::i18n::gettext(view.locale, "Download all")
            },
            !downloading,
        )
        .clicked()
        {
            for message in missing {
                if let Some(media) = message.content.media()
                    && !matches!(media.state, MediaState::Downloading)
                {
                    actions.push(Action::Download {
                        manual: true,
                        card: None,
                        chat: message.chat.clone(),
                        message: message.id.clone(),
                    });
                }
            }
        }
    }
    tiles
}

/// Draws one album member with its own download, selection and activation
/// targets, and returns its rect.
fn album_tile(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    size: Vec2,
    row: usize,
    column: usize,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let media = message.content.media()?;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let kind = if matches!(message.content, Content::Image { .. }) {
        crate::i18n::gettext(view.locale, "Photo")
    } else {
        crate::i18n::gettext(view.locale, "Video")
    };
    let state = match (&media.path, &media.state) {
        (Some(_), _) => crate::i18n::gettext(view.locale, "Open").into_owned(),
        (None, MediaState::Downloading) => {
            crate::i18n::gettext(view.locale, "Downloading").into_owned()
        }
        (None, MediaState::Failed(error)) => {
            crate::i18n::gettext(view.locale, "Failed: {error}").replace("{error}", error)
        }
        (None, MediaState::Idle) => crate::i18n::gettext(view.locale, "Download").into_owned(),
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{kind}, {state}"))
    });
    theme::reveal_focus(&response);
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 5.0, view.palette.surface);
        let uri = media
            .path
            .as_ref()
            .filter(|_| matches!(message.content, Content::Image { .. }))
            .map(|path| {
                let uri = crate::bounded_image::scaled_uri(path, size, ui.ctx().pixels_per_point());
                crate::bounded_image::touch(ui.ctx(), &uri);
                uri
            })
            .or_else(|| {
                message.thumbnail.as_deref().map(|bytes| {
                    thumbnail_uri(
                        ui.ctx(),
                        &message.chat,
                        &format!("{}-album-{row}-{column}", message.id),
                        bytes,
                    )
                })
            });
        if let Some(uri) = uri {
            let image = egui::Image::new(uri);
            let dimensions = match image.load_for_size(ui.ctx(), size) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
                Ok(egui::load::TexturePoll::Pending { .. }) => Some(vec2(
                    media.width.unwrap_or(1) as f32,
                    media.height.unwrap_or(1) as f32,
                )),
                Err(_) => None,
            };
            if let Some(dimensions) = dimensions {
                let ratio = dimensions.x / dimensions.y.max(1.0);
                let target = size.x / size.y.max(1.0);
                let uv = if ratio > target {
                    vec2(target / ratio, 1.0)
                } else {
                    vec2(1.0, ratio / target)
                };
                image
                    .uv(Rect::from_center_size(pos2(0.5, 0.5), uv))
                    .fit_to_exact_size(size)
                    .corner_radius(5.0)
                    .paint_at(ui, rect);
            }
        }
        if matches!(message.content, Content::Video { .. }) {
            theme::paint_icon(ui, Icon::Play, rect, 30.0, Color32::WHITE);
        }
        if media.path.is_none() {
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(42.0));
            ui.painter()
                .circle_filled(disc.center(), 21.0, Color32::from_black_alpha(130));
            match media.state {
                MediaState::Downloading => theme::paint_progress(
                    ui,
                    disc,
                    20.0,
                    download_fraction(view, message),
                    Color32::WHITE,
                ),
                MediaState::Failed(_) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 20.0, Color32::WHITE)
                }
                MediaState::Idle => {
                    theme::paint_icon(ui, Icon::Download, disc, 20.0, Color32::WHITE)
                }
            }
        }
        if not_sent(message) {
            let starred = view.starred.is_some_and(|ids| ids.contains(&message.id));
            let pinned = view.pins.is_some_and(|ids| ids.contains(&message.id));
            footer_over_picture(ui, view, message, rect, starred, pinned, actions);
        }
    }
    // A motion photo in an album keeps its own badge and clip.
    if let Content::Image {
        motion: Some(motion),
        ..
    } = &message.content
    {
        motion_clip(ui, view, message, motion, rect, actions);
    }
    theme::focus_outline(ui, response.id, rect, 5.0);
    // Each member keeps its own failure: the others stay usable, and a click
    // on this one retries it.
    let response = if let MediaState::Failed(error) = &media.state {
        response.on_hover_text(
            crate::i18n::gettext(view.locale, "{error} · Click to retry.")
                .replace("{error}", error),
        )
    } else {
        response
    };
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        if let Some(path) = &media.path {
            // A photo or a clip the viewer plays opens there, over the
            // chat's album; anything else goes to the system's own viewer.
            actions.push(match crate::image_preview::open_target(path, true) {
                crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                    path: path.clone(),
                    chat: message.chat.clone(),
                    message: message.id.clone(),
                    card: None,
                },
                crate::image_preview::OpenTarget::External => Action::OpenFile(path.clone()),
            });
        } else if !matches!(media.state, MediaState::Downloading) {
            actions.push(Action::Download {
                manual: true,
                card: None,
                chat: message.chat.clone(),
                message: message.id.clone(),
            });
        }
    } else if media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && ui.is_rect_visible(rect)
        && auto_download_allowed(media, false, view.auto_download)
    {
        // A member comes into view as a single photo or video would, and
        // downloads by itself under the same setting and size limit.
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: message.chat.clone(),
            message: message.id.clone(),
        });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(album_tile_id(&view.chat.id, &message.id), rect));
    Some(rect)
}

/// This frame's tiles of the album drawn in the bubble `bubble`, each with
/// its member's id.
fn album_tiles_id(bubble: egui::Id) -> egui::Id {
    bubble.with("album-tiles")
}

/// How far a member's reactions sit inside its album tile's corner.
const TILE_REACTION_INSET: f32 = 6.0;

/// A carousel uses a short image preview; opening it shows the full picture.
fn carousel_picture(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    index: usize,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let Some(media) = &card.image else { return };
    let size = vec2(width, width * 0.56);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let label = match (&media.path, &media.state) {
        (Some(_), _) => crate::i18n::gettext(view.locale, "Open card image"),
        (None, MediaState::Failed(_)) => {
            crate::i18n::gettext(view.locale, "Retry card image download")
        }
        (None, MediaState::Downloading) => {
            crate::i18n::gettext(view.locale, "Downloading card image")
        }
        (None, MediaState::Idle) => crate::i18n::gettext(view.locale, "Download card image"),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_ref()));
    // Tab can land on a card scrolled out of the carousel's viewport.
    theme::reveal_focus(&response);
    let visible = ui.is_rect_visible(rect);
    if visible {
        ui.painter().rect_filled(rect, 6.0, view.palette.surface);
        let uri = media
            .path
            .as_ref()
            .map(|path| {
                let uri = crate::bounded_image::scaled_uri(path, size, ui.ctx().pixels_per_point());
                crate::bounded_image::touch(ui.ctx(), &uri);
                uri
            })
            .or_else(|| {
                card.thumbnail.as_deref().map(|bytes| {
                    thumbnail_uri(
                        ui.ctx(),
                        &message.chat,
                        &format!("{}-card-{index}", message.id),
                        bytes,
                    )
                })
            });
        if let Some(uri) = uri {
            let image = egui::Image::new(uri);
            let dimensions = match image.load_for_size(ui.ctx(), size) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
                Ok(egui::load::TexturePoll::Pending { .. }) => Some(vec2(
                    media.width.unwrap_or(16) as f32,
                    media.height.unwrap_or(9) as f32,
                )),
                Err(_) => None,
            };
            if let Some(dimensions) = dimensions {
                let ratio = dimensions.x / dimensions.y.max(1.0);
                let target = size.x / size.y.max(1.0);
                let uv_size = if ratio > target {
                    vec2(target / ratio, 1.0)
                } else {
                    vec2(1.0, ratio / target)
                };
                image
                    .uv(Rect::from_center_size(pos2(0.5, 0.5), uv_size))
                    .fit_to_exact_size(size)
                    .corner_radius(6.0)
                    .paint_at(ui, rect);
            } else if media.path.is_some() {
                theme::paint_icon(ui, Icon::CircleAlert, rect, 24.0, view.palette.danger);
                paint_tile_notice(
                    ui,
                    rect,
                    rect.center().y + 24.0,
                    crate::i18n::gettext(
                        view.locale,
                        "Could not display this picture. Click to open it.",
                    ),
                    view.palette.secondary,
                );
            }
        }
        if media.path.is_none() {
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(42.0));
            ui.painter()
                .circle_filled(disc.center(), 21.0, Color32::from_black_alpha(130));
            match &media.state {
                MediaState::Downloading => theme::paint_spinner(ui, disc, 20.0, Color32::WHITE),
                MediaState::Failed(_) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 20.0, Color32::WHITE);
                    paint_tile_notice(
                        ui,
                        rect,
                        rect.center().y + 34.0,
                        crate::i18n::gettext(view.locale, "Download failed. Click to retry."),
                        Color32::WHITE,
                    );
                }
                MediaState::Idle => {
                    theme::paint_icon(ui, Icon::Download, disc, 20.0, Color32::WHITE)
                }
            }
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                6.0,
                Stroke::new(theme::FOCUS_STROKE_WIDTH, view.palette.link),
                egui::StrokeKind::Inside,
            );
        }
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = response.clicked();
    if let MediaState::Failed(error) = &media.state {
        response.on_hover_text(
            crate::i18n::gettext(view.locale, "{error} · Click to retry.")
                .replace("{error}", error),
        );
    }
    if let Some(path) = &media.path {
        if clicked {
            // A card's picture opens in the viewer, among the chat's album,
            // as any other photo does.
            actions.push(match crate::image_preview::open_target(path, true) {
                crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                    path: path.clone(),
                    chat: message.chat.clone(),
                    message: message.id.clone(),
                    card: Some(index),
                },
                crate::image_preview::OpenTarget::External => Action::OpenFile(path.clone()),
            });
        }
    } else if !matches!(media.state, MediaState::Downloading)
        && (clicked
            || (visible
                && auto_download_allowed(media, false, view.auto_download)
                && matches!(media.state, MediaState::Idle)))
    {
        actions.push(Action::Download {
            manual: clicked,
            chat: message.chat.clone(),
            message: message.id.clone(),
            card: Some(index),
        });
    }
}

/// Full-width action rows below the message timestamp, matching business cards.
/// Show only executable actions as active, with the same keyboard path as clicks.
fn interactive_buttons(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    use crate::model::InteractiveAction;
    let palette = &view.palette;
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    for (index, button) in card.buttons.iter().enumerate() {
        let enabled = interactive_enabled(view, message, button);
        // Muted/link colours target incoming surfaces; outgoing tinted bubbles
        // need the main foreground to keep small labels readable in both themes.
        let color = if message.from_me {
            palette.text
        } else if enabled {
            theme::readable_on(palette.bubble_in, palette.accent, palette.text, 4.5)
        } else {
            palette.secondary
        };
        let icon = if button.url.is_some() {
            Some(Icon::ExternalLink)
        } else {
            match button.action {
                InteractiveAction::Reply => Some(Icon::Reply),
                InteractiveAction::Select(_) => Some(Icon::ListChecks),
                InteractiveAction::Copy(_) => Some(Icon::Copy),
                InteractiveAction::Unavailable => Some(Icon::Smartphone),
            }
        };
        let line = widgets::line(
            ui,
            &button.label,
            theme::regular(12.0),
            color,
            (width - 48.0).max(1.0),
            2,
        );
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, (line.size().y + 22.0).max(44.0)),
            Sense::hover(),
        );
        // Action rows belong to the card itself, including its side padding.
        // The final row follows the bubble's bottom corners and margin.
        let last = index + 1 == card.buttons.len() && !card.needs_phone;
        let row_rect = Rect::from_min_max(
            rect.min - vec2(10.0, 0.0),
            rect.max + vec2(10.0, if last { 5.0 } else { 0.0 }),
        );
        let corners = CornerRadius {
            sw: if last { 10 } else { 0 },
            se: if last { 10 } else { 0 },
            ..CornerRadius::ZERO
        };
        let response = ui.interact(
            row_rect,
            bubble_id(&message.chat, &message.id).with(("interactive-action", index)),
            sense,
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &button.label));
        theme::reveal_focus(&response);
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                bubble_id(&message.chat, &message.id).with(("interactive-button", index)),
                row_rect,
            )
        });
        if ui.is_rect_visible(rect) {
            if enabled && (response.hovered() || response.has_focus()) {
                ui.painter().rect_filled(
                    row_rect,
                    corners,
                    palette
                        .text
                        .gamma_multiply(if response.is_pointer_button_down_on() {
                            0.08
                        } else {
                            0.04
                        }),
                );
            }
            ui.painter().hline(
                row_rect.x_range(),
                rect.top(),
                Stroke::new(1.0, palette.secondary.gamma_multiply(0.2)),
            );
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(2.0),
                    4.0,
                    Stroke::new(1.0, palette.link),
                    egui::StrokeKind::Inside,
                );
            }
            let inset = if icon.is_some() { 22.0 } else { 0.0 };
            let content_width = line.size().x + inset;
            let left = rect.center().x - content_width / 2.0;
            if let Some(icon) = icon {
                theme::paint_icon(
                    ui,
                    icon,
                    Rect::from_center_size(
                        egui::pos2(left + 7.0, rect.center().y),
                        Vec2::splat(14.0),
                    ),
                    14.0,
                    color,
                );
            }
            line.paint(
                ui,
                egui::pos2(left + inset, rect.center().y - line.size().y / 2.0),
                color,
            );
        }
        if let Some(reason) = button_blocker(view, message, button) {
            let reason = reason.said(view.locale);
            response.on_hover_text(format!("{}\n{reason}", button.label));
        } else if let Some(url) = &button.url {
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{url}", button.label))
                .clicked()
                && let Some(action) = interactive_action(message, index, button)
            {
                actions.push(action);
            }
        } else {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            let response = match &button.action {
                InteractiveAction::Reply => response.on_hover_text(
                    crate::i18n::gettext(view.locale, "Send reply: {label}")
                        .replace("{label}", &button.label),
                ),
                InteractiveAction::Copy(_) => {
                    response.on_hover_text(crate::i18n::gettext(view.locale, "Copy code"))
                }
                InteractiveAction::Select(_) | InteractiveAction::Unavailable => response,
            };
            if response.clicked()
                && let Some(action) = interactive_action(message, index, button)
            {
                actions.push(action);
            }
        }
    }
    if card.needs_phone {
        ui.add_space(6.0);
        widgets::rich_text(
            ui,
            &crate::i18n::gettext(view.locale, "More content in WhatsApp Web or on your phone"),
            theme::regular(12.0),
            palette.secondary,
        );
    }
    ui.spacing_mut().item_spacing.y = spacing;
}

/// Draws formatted message text. `reserve` leaves footer space on the last
/// line. `span` sets a minimum left-aligned row width for text below cards.
#[allow(clippy::too_many_arguments)]
fn rich_body(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    text: &str,
    width: f32,
    reserve: Option<f32>,
    span: Option<f32>,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let palette = view.palette;
    let mentions = mentions_of(view, message);
    let style = markup::Style {
        message_emoji: true,
        size: BODY_SIZE,
        color: palette.text,
        secondary: palette.secondary,
        link: palette.link,
        mention: palette.accent,
    };
    let laid = markup::layout(ui, text, &mentions, &style, width);
    let rtl = crate::bidi::message_rtl(text);
    let last_row = laid.galley.rows.last().map_or(0.0, |row| row.row.size.x);
    // Right-aligned text ends at the block's edge. Like official WhatsApp,
    // only a single line keeps the time beside it; otherwise it gets a row.
    let single = laid.galley.rows.len() == 1 && span.is_none();
    let inline = reserve.filter(|reserve| last_row + 8.0 + reserve <= width && (!rtl || single));
    let size = laid.galley.size();
    let mut allocation = match inline {
        Some(reserve) => vec2(size.x.max(last_row + 8.0 + reserve), size.y),
        None => size,
    };
    if let Some(span) = span {
        // Span the card width and keep the text left-aligned in own bubbles.
        allocation.x = allocation.x.max(span);
    }
    // Register the body for transcript formatting when copying across messages.
    if let Some(copy_rows) = view.copy_rows {
        copy_rows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(transcript_row(
                view,
                message,
                laid.galley.text().to_owned(),
                laid.placements().to_vec(),
            ));
    }
    // Click links and drag to select text.
    // Text selection and web links do not need a sequential Tab stop.
    // The surrounding transcript remains available to accessibility readers.
    let (_, rect) = ui.allocate_space(allocation);
    // egui matches selection endpoints to widgets by id every frame and drops
    // the selection when one is missed. A positional auto id shifts whenever
    // a sibling allocates differently (virtualized rows), killing the
    // selection mid-drag; an explicit id keeps the anchor alive.
    let id = bubble_id(&view.chat.id, &message.id);
    // Starting a browser-style sweep on a plain text message should work from
    // anywhere in its bubble, including the footer and generous side padding.
    // Captioned media keeps the narrower expansion so this response cannot
    // cover the picture or another control inside the same bubble.
    let selection_rect = ui
        .ctx()
        .data(|data| data.get_temp::<Rect>(id.with("rect")))
        .map(|bubble| {
            // Virtualized rows can move between frames. Align the cached bubble
            // to this frame's body before expanding its input target, so it
            // cannot cover a neighboring message after a layout change.
            let bubble = ui
                .ctx()
                .data(|data| data.get_temp::<Rect>(id.with("body")))
                .map(|previous| {
                    let mut bubble = bubble.translate(rect.min - previous.min);
                    bubble.max += rect.size() - previous.size();
                    bubble
                })
                .unwrap_or(bubble);
            if matches!(message.content, Content::Text { .. }) {
                let mut target = bubble.union(rect);
                // Quote and preview cards have their own click actions and
                // were registered before the text. Keep their current-frame
                // rectangles outside this later, enlarged input target.
                for kind in ["quote", "preview"] {
                    let present = if kind == "quote" {
                        message.quoted.is_some()
                    } else {
                        matches!(
                            message.content,
                            Content::Text {
                                preview: Some(_),
                                ..
                            }
                        )
                    };
                    if !present {
                        continue;
                    }
                    if let Some(card) = ui.ctx().data(|data| data.get_temp::<Rect>(id.with(kind))) {
                        target.min.y = target.min.y.max(card.bottom());
                    }
                }
                // A group sender's name, drawn above the text this frame,
                // opens their info on a click: keep it outside as well.
                if let Some(name) = ui
                    .ctx()
                    .data(|data| data.get_temp::<Rect>(id.with("sender")))
                {
                    target.min.y = target.min.y.max(name.bottom());
                }
                target
            } else {
                rect.expand2(vec2(10.0, 6.0)).intersect(bubble).union(rect)
            }
        })
        .unwrap_or(rect);
    let response = ui.interact(
        selection_rect,
        id.with("body-text"),
        Sense::CLICK | Sense::DRAG,
    );
    // The expanded target owns pointer input in the padding. Preserve the
    // bubble gestures that lived there before, while double-clicks on actual
    // text still select a word.
    let padding = response
        .interact_pointer_pos()
        .is_some_and(|pointer| !rect.contains(pointer));
    if padding {
        reply_on_double_click(&response, message, actions);
        if response.clicked() && !response.double_clicked() {
            let modifiers = ui.input(|input| input.modifiers);
            if view.selecting {
                actions.push(if modifiers.shift {
                    Action::SelectRange(message.id.clone())
                } else {
                    Action::ToggleSelected(message.id.clone())
                });
            } else if modifiers.command {
                actions.push(Action::SelectMessage(message.id.clone()));
            }
        }
    }
    // Store the body rect for selection tests.
    ui.ctx().data_mut(|data| {
        data.insert_temp(id.with("body"), rect);
    });
    // Keep off-screen selected bodies registered so scrolling does not lose
    // the selection anchor or omit copied text.
    let visible = ui.is_rect_visible(rect);
    let selection_alive = ui.input(|input| input.pointer.primary_down())
        || ui
            .ctx()
            .plugin_opt::<egui::text_selection::LabelSelectionState>()
            .is_some_and(|plugin| plugin.lock().has_selection());
    let origin = if rtl && inline.is_none() {
        pos2(rect.right() - size.x, rect.top())
    } else {
        rect.min
    };
    if visible || selection_alive {
        markup::paint_selectable(ui, &laid, &response, origin, palette.text, visible);
    }
    let message_number = crate::i18n::gettext(view.locale, "Message");
    let copy_number = crate::i18n::gettext(view.locale, "Copy number");
    let menu_labels = [message_number.as_ref(), copy_number.as_ref()];
    for (range, url) in laid.links() {
        let Some(phone) = url.strip_prefix("tel:") else {
            continue;
        };
        let number = phone.strip_prefix('+').unwrap_or(phone);
        let copy_text: String = laid
            .galley
            .text()
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect();
        for (row, bounds) in
            fastframe_ui::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)
        {
            let link = ui
                .interact(
                    bounds.translate(origin.to_vec2()).expand(2.0),
                    bubble_id(&view.chat.id, &message.id).with((
                        "phone-link",
                        range.start,
                        range.end,
                        row,
                    )),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            link.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), number)
            });
            theme::reveal_focus(&link);
            let link = focus::phone_link(link);
            egui::Popup::menu(&link)
                .id(link.id.with("popup"))
                .width(widgets::menu_width(ui, &menu_labels, true))
                .frame(widgets::menu_frame(&view.palette))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
                .show(|ui| {
                    #[cfg(test)]
                    let message_rect =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 28.0));
                    let message_clicked =
                        widgets::menu_item(ui, &view.palette, None, message_number.as_ref());
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(link.id.with("test-message-action"), message_rect);
                    });
                    if message_clicked {
                        actions.push(Action::NewContact {
                            phone: phone.to_owned(),
                            first: String::new(),
                            last: String::new(),
                            to_phone: None,
                        });
                    }
                    #[cfg(test)]
                    let copy_rect =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 28.0));
                    let copy_clicked = widgets::menu_item(
                        ui,
                        &view.palette,
                        Some(Icon::Copy),
                        copy_number.as_ref(),
                    );
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(link.id.with("test-copy-action"), copy_rect);
                    });
                    if copy_clicked {
                        actions.push(Action::CopyText(copy_text.clone()));
                    }
                });
        }
    }
    if let Some(pos) = response.hover_pos()
        && let Some(url) = link_at_pos(&laid, origin, pos)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !url.starts_with("tel:") && response.clicked() {
            actions.push(Action::OpenUrl(url.to_owned()));
        }
    }
    if ui.input(|input| input.pointer.secondary_clicked())
        && let Some(pos) = ui.input(|input| input.pointer.interact_pos())
        && ui.clip_rect().contains(pos)
        && let Some(url) = link_at_pos(&laid, origin, pos).and_then(copyable_link)
    {
        ui.ctx().data_mut(|data| {
            data.insert_temp(right_clicked_link_id(), url.to_owned());
        });
    }
    inline.map(|reserve| {
        Rect::from_min_max(
            pos2(rect.right() - reserve, rect.bottom() - 15.0),
            rect.right_bottom(),
        )
    })
}

/// Link preview with image, title, and description.
fn preview_card(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    preview: &LinkPreview,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let thumbnail = message
        .thumbnail
        .as_deref()
        .map(|bytes| (message.chat.as_str(), message.id.as_str(), bytes));
    let response = Frame::new()
        .fill(palette.window.gamma_multiply(0.35))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            // Include margins in the settled card width.
            let card_width = (width - 16.0).max(0.0);
            ui.set_width(card_width);
            preview_layout(ui, &palette, preview, thumbnail, card_width);
        })
        .response;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("preview"),
            response.rect,
        );
    });
    let response = ui
        .interact(
            response.rect,
            ui.scope_id().with(("preview", &message.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        actions.push(Action::OpenUrl(preview.url.clone()));
    }
    if ui.input(|input| input.pointer.secondary_clicked())
        && let Some(pos) = ui.input(|input| input.pointer.interact_pos())
        && ui.clip_rect().contains(pos)
        && response.rect.contains(pos)
        && let Some(url) = copyable_link(&preview.url)
    {
        ui.ctx().data_mut(|data| {
            data.insert_temp(right_clicked_link_id(), url.to_owned());
        });
    }
}

/// A location as a card: the map preview WhatsApp sent across the top, then
/// a pinned title, an optional detail line, and a link to open the spot.
#[expect(clippy::too_many_arguments)]
fn location_card(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    preview_key: &str,
    title: &str,
    detail: Option<String>,
    note: Option<String>,
    (latitude, longitude): (f64, f64),
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    // A bounded, left-aligned layout: own bubbles inherit right-to-left flow,
    // which would otherwise stretch the card and make its width oscillate.
    let card = ui.available_width().min(LOCATION_CARD_WIDTH);
    ui.allocate_ui_with_layout(vec2(card, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(card);
        ui.spacing_mut().item_spacing.y = 2.0;
        // The preview already marks the spot. Crop the square preview to the
        // card's shape.
        if let Some(bytes) = message.thumbnail.as_deref()
            && !bytes.is_empty()
        {
            let uri = thumbnail_uri(ui.ctx(), &message.chat, preview_key, bytes);
            let height = (card * 0.56).round();
            let crop = (1.0 - height / card) / 2.0;
            ui.add(
                egui::Image::new(uri)
                    .maintain_aspect_ratio(false)
                    .uv(Rect::from_min_max(pos2(0.0, crop), pos2(1.0, 1.0 - crop)))
                    .fit_to_exact_size(Vec2::new(card, height))
                    .corner_radius(8.0),
            );
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::MapPin, 16.0, palette.accent);
            widgets::rich_text(ui, title, theme::medium(14.0), palette.text);
        });
        if let Some(detail) = detail {
            widgets::rich_text(ui, &detail, theme::regular(12.5), palette.secondary);
        }
        if let Some(note) = note {
            widgets::rich_text(ui, &note, theme::regular(12.5), palette.secondary);
        }
        if theme::link(
            ui,
            crate::i18n::gettext(view.locale, "Open in a map").as_ref(),
            theme::regular(12.5),
            palette.link,
        )
        .clicked()
        {
            let spot = Spot {
                latitude,
                longitude,
            };
            actions.push(Action::OpenUrl(crate::geo::map_url(spot)));
        }
    });
}

/// Paints a picture over `rect` as a photo fills its tile: scaled to cover
/// it and cut to the middle, never stretched to another shape. A video's
/// poster can have another shape than the video it stands for (#1191).
/// Until the picture has loaded and its shape is known, nothing is painted.
fn paint_cover(ui: &egui::Ui, uri: String, rect: Rect, radius: f32) {
    let image = egui::Image::new(uri);
    let Ok(egui::load::TexturePoll::Ready { texture }) = image.load_for_size(ui.ctx(), rect.size())
    else {
        return;
    };
    image
        .uv(crate::ui::cover_uv(texture.size, rect.size()))
        .fit_to_exact_size(rect.size())
        .corner_radius(radius)
        .paint_at(ui, rect);
}

/// Where a tile's notice is laid out: centred, wrapped to the tile less a
/// margin on each side, so a narrow picture keeps it inside (#1191).
fn tile_notice(
    ui: &egui::Ui,
    rect: Rect,
    text: impl Into<String>,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.into(),
        theme::regular(11.5),
        color,
        (rect.width() - 2.0 * TILE_NOTICE_MARGIN).max(1.0),
    );
    job.halign = Align::Center;
    ui.painter().layout_job(job)
}

/// The room a tile's notice keeps from each side of its tile.
const TILE_NOTICE_MARGIN: f32 = 8.0;

/// Paints a tile's notice with its first line centred on `line_middle`.
fn paint_tile_notice(
    ui: &egui::Ui,
    rect: Rect,
    line_middle: f32,
    text: impl Into<String>,
    color: Color32,
) {
    let galley = tile_notice(ui, rect, text, color);
    let first = galley.rows.first().map_or(0.0, |row| row.height());
    ui.painter().galley(
        pos2(rect.center().x, line_middle - first / 2.0),
        galley,
        color,
    );
}

/// Default image bounds based on [`CARD_WIDTH`].
#[cfg(test)]
pub(crate) const PICTURE_WIDTH: f32 = CARD_WIDTH;
#[cfg(test)]
pub(crate) const PICTURE_HEIGHT: f32 = 440.0;
pub(super) const STICKER_SIDE: f32 = 180.0;

/// Fits an image within bounds without upscaling and with a readable minimum.
pub(super) fn fit_picture(width: f32, height: f32, max_width: f32, max_height: f32) -> Vec2 {
    let (width, height) = if width > 0.0 && height > 0.0 {
        (width, height)
    } else {
        (4.0, 3.0)
    };
    let max_width = max_width.max(0.0);
    let max_height = max_height.max(0.0);
    let scale = (max_width / width).min(max_height / height).clamp(0.0, 1.0);
    let scale = if width * scale < 120.0 {
        (120.0 / width).min(max_width / width).max(0.0)
    } else {
        scale
    };
    vec2(
        (width * scale).max(0.0),
        (height * scale).max(90.0).max(0.0),
    )
}

/// Fits a sticker to the standard square size.
fn fit_sticker(width: f32, height: f32) -> Vec2 {
    let (width, height) = if width > 0.0 && height > 0.0 {
        (width, height)
    } else {
        (1.0, 1.0)
    };
    let scale = (STICKER_SIDE / width).min(STICKER_SIDE / height);
    vec2(width * scale, height * scale)
}

/// Reserved size for an image or video before and after download.
pub(super) fn frame_size(
    media: &Media,
    thumbnail_hint: Option<(u32, u32)>,
    max_width: f32,
    max_height: f32,
) -> Vec2 {
    let (w, h) = match (media.width, media.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => match thumbnail_hint {
            Some((w, h)) if w > 0 && h > 0 => (w as f32, h as f32),
            _ => (4.0, 3.0),
        },
    };
    fit_picture(w, h, max_width, max_height)
}

/// Draws an image or sticker, using its preview until downloaded. Returns its width.
pub(super) fn picture(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    width: f32,
    sticker: Option<bool>,
    actions: &mut Vec<Action>,
) -> Rect {
    let palette = view.palette;
    let radius = picture_radius(&palette, message);
    let (max_width, max_height) = match sticker {
        Some(_) => (STICKER_SIDE, STICKER_SIDE),
        None => (width.min(PICTURE_WIDTH), PICTURE_HEIGHT),
    };
    if let Some(path) = &media.path {
        // Phones often leave a sticker's animated flag out, so a downloaded
        // file that says it moves is played as well.
        let sticker = sticker.map(|animated| animated || crate::ui::picker::moves(path));
        if sticker == Some(true) {
            let size = fit_sticker(
                media.width.unwrap_or(180) as f32,
                media.height.unwrap_or(180) as f32,
            );
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let mut unreadable = false;
            if ui.is_rect_visible(rect) {
                // An audio sticker moves while its sound plays, in step with it.
                let sounding = matches!(message.content, Content::Sticker { audio: Some(_), .. })
                    && sound_in_step(
                        ui.ctx(),
                        bubble_id(&view.chat.id, &message.id).with("sound-step"),
                        path,
                        view.player.status(&message.id).state,
                    );
                let moving = view.animate && (sounding || response.hovered());
                match fixture_animation(ui, path, rect, moving) {
                    FixtureFrame::Ready(texture) => {
                        ui.painter().image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    frame => {
                        ui.painter().rect_filled(rect, radius, palette.surface);
                        theme::paint_icon(ui, Icon::Sticker, rect, 32.0, palette.secondary);
                        // A file that is gone or does not decode would stay
                        // this placeholder for good (#603).
                        unreadable = matches!(frame, FixtureFrame::Unavailable);
                    }
                }
            }
            if unreadable {
                actions.push(unreadable_media(view, message, path));
            } else if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::PreviewSticker(path.clone()));
            }
            return rect;
        }
        // A row that is off screen only reserves its space. Loading the image
        // decodes it and uploads a texture, so it waits until it is scrolled
        // into view, and `image_cache` can release it once it leaves again.
        // The space is the size the picture was last drawn at, when known:
        // a message without dimensions (or with wrong ones) would otherwise
        // take one height on screen and another off it, and a picture across
        // the top edge of a transcript held at its end would flip between
        // them on every frame, shaking the whole chat (#179).
        let fit = |pixels: Vec2| {
            if sticker.is_some() {
                fit_sticker(pixels.x, pixels.y)
            } else {
                fit_picture(pixels.x, pixels.y, max_width, max_height)
            }
        };
        let pixels_id = egui::Id::unique(("picture-pixels", path));
        let drawn = ui.ctx().data(|data| data.get_temp::<Vec2>(pixels_id));
        let reserved = drawn.map_or_else(|| frame_size(media, None, max_width, max_height), fit);
        let position = ui.next_widget_position();
        if !ui.is_rect_visible(Rect::from_min_size(position, reserved)) {
            return ui.allocate_exact_size(reserved, Sense::hover()).0;
        }
        // A photo decodes at the bubble's largest size, whatever the window's
        // width, so a resize keeps its texture; a sticker keeps its own.
        let image = match sticker {
            Some(_) => widgets::file_image(ui, path),
            None => widgets::scaled_image(ui, path, vec2(PICTURE_WIDTH, PICTURE_HEIGHT)),
        };
        return match image.load_for_size(ui.ctx(), vec2(max_width, max_height)) {
            Ok(egui::load::TexturePoll::Ready { texture }) => {
                if drawn != Some(texture.size) {
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(pixels_id, texture.size));
                }
                let size = fit(texture.size);
                let response = ui.add(
                    image
                        .fit_to_exact_size(size)
                        .corner_radius(if sticker.is_some() { 0.0 } else { radius })
                        .sense(Sense::click()),
                );
                let rect = response.rect;
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let action = match sticker {
                        Some(_) => Action::PreviewSticker(path.clone()),
                        None => match crate::image_preview::open_target(path, true) {
                            crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                                path: path.clone(),
                                chat: view.chat.id.clone(),
                                message: message.id.clone(),
                                card: None,
                            },
                            crate::image_preview::OpenTarget::External => {
                                Action::OpenFile(path.clone())
                            }
                        },
                    };
                    actions.push(action);
                }
                rect
            }
            Ok(egui::load::TexturePoll::Pending { .. }) => {
                // A picture released while away loads again at its old size.
                let size = match drawn {
                    Some(pixels) => fit(pixels),
                    None if sticker.is_some() => Vec2::splat(STICKER_SIDE),
                    None => frame_size(media, None, max_width, max_height),
                };
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                    theme::paint_spinner(ui, rect, 22.0, palette.accent);
                }
                rect
            }
            Err(_) if sticker.is_some() || !path.is_file() => {
                // A sticker has nothing else to open it with, and a file that
                // is gone has nothing to open: the bubble downloads it again,
                // or offers to, instead of drawing a dead picture (#603).
                let size = drawn.map_or_else(
                    || {
                        if sticker.is_some() {
                            Vec2::splat(STICKER_SIDE)
                        } else {
                            frame_size(media, None, max_width, max_height)
                        }
                    },
                    fit,
                );
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                }
                actions.push(unreadable_media(view, message, path));
                rect
            }
            Err(_) => {
                let size = frame_size(media, None, max_width, max_height);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                    theme::paint_icon(ui, Icon::CircleAlert, rect, 24.0, palette.danger);
                    paint_tile_notice(
                        ui,
                        rect,
                        rect.center().y + 24.0,
                        crate::i18n::gettext(
                            view.locale,
                            "Could not display this picture. Click to open it.",
                        ),
                        palette.secondary,
                    );
                }
                if response.clicked() {
                    actions.push(Action::OpenFile(path.clone()));
                }
                rect
            }
        };
    }
    let size = frame_size(media, None, max_width, max_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let thumbnail = message
            .thumbnail
            .as_deref()
            .filter(|_| sticker.is_none())
            .map(|bytes| thumbnail_uri(ui.ctx(), &message.chat, &message.id, bytes));
        match thumbnail {
            Some(uri) => {
                paint_cover(ui, uri, rect, radius);
                ui.painter()
                    .rect_filled(rect, radius, Color32::from_black_alpha(60));
            }
            None => {
                ui.painter().rect_filled(rect, radius, palette.surface);
            }
        }
        let disc = Rect::from_center_size(rect.center(), Vec2::splat(44.0));
        match &media.state {
            MediaState::Downloading => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_progress(
                    ui,
                    disc,
                    22.0,
                    download_fraction(view, message),
                    Color32::WHITE,
                );
            }
            MediaState::Failed(_) => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_icon(ui, Icon::CircleAlert, disc, 22.0, palette.danger);
                paint_tile_notice(
                    ui,
                    rect,
                    rect.center().y + 34.0,
                    crate::i18n::gettext(view.locale, "Download failed. Click to retry."),
                    Color32::WHITE,
                );
            }
            MediaState::Idle => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_icon(
                    ui,
                    if sticker.is_some() {
                        Icon::Sticker
                    } else {
                        Icon::Download
                    },
                    disc,
                    22.0,
                    Color32::WHITE,
                );
                if sticker.is_none() {
                    ui.painter().text(
                        rect.center() + vec2(0.0, 34.0),
                        Align2::CENTER_CENTER,
                        crate::util::bytes(media.size),
                        theme::regular(11.5),
                        Color32::WHITE,
                    );
                }
            }
        }
    }
    let wants = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && !matches!(media.state, MediaState::Downloading);
    let auto = ui.is_rect_visible(rect)
        && matches!(media.state, MediaState::Idle)
        && auto_download_allowed(media, sticker.is_some(), view.auto_download);
    if wants || auto {
        actions.push(Action::Download {
            manual: wants,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    rect
}

/// Reports a downloaded picture or sticker that could not be drawn, so the app
/// forgets its file and downloads it again or offers a retry.
fn unreadable_media(view: &View<'_>, message: &Message, path: &Path) -> Action {
    Action::UnreadableMedia {
        chat: view.chat.id.clone(),
        message: message.id.clone(),
        path: path.to_path_buf(),
    }
}

/// Draws a motion photo's badge in the corner of its picture, and its clip
/// over the picture while it plays, muted and looping.
fn motion_clip(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    motion: &crate::model::Motion,
    picture: Rect,
    actions: &mut Vec<Action>,
) {
    if !ui.is_rect_visible(picture) {
        return;
    }
    let playing = view.motion_playing == Some(message.id.as_str());
    let toggle = || Action::ToggleMotion {
        chat: view.chat.id.clone(),
        message: message.id.clone(),
    };
    let frame = motion
        .path
        .as_ref()
        .filter(|_| playing)
        .map(|path| (path, fixture_animation(ui, path, picture, view.animate)));
    let icon = match (&frame, &motion.state) {
        (Some((_, FixtureFrame::Ready(texture))), _) => {
            ui.painter().rect_filled(picture, 6.0, Color32::BLACK);
            paint_texture(
                ui,
                fit_within(texture.resolution_vec2(), picture),
                texture.id(),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                6.0,
            );
            Some(Icon::Pause)
        }
        (Some((path, FixtureFrame::Unavailable)), _) => {
            // No decoder here plays it: the system player gets the clip.
            actions.push(toggle());
            actions.push(Action::OpenFile((*path).clone()));
            Some(Icon::Play)
        }
        (Some((_, FixtureFrame::Pending)), _) => None,
        (None, MediaState::Downloading) if playing => None,
        (None, MediaState::Failed(_)) => Some(Icon::CircleAlert),
        (None, _) => Some(Icon::Play),
    };
    let id = bubble_id(&view.chat.id, &message.id).with("motion");
    let response = corner_badge(ui, id, picture, icon);
    if response.clicked() {
        actions.push(toggle());
    }
    if let MediaState::Failed(error) = &motion.state {
        response.on_hover_text(error);
    }
}

/// Draws an audio sticker's speaker in the corner of its picture. A click
/// plays or stops the sound, fetching it first.
fn sticker_sound(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    audio: &crate::model::Motion,
    picture: Rect,
    actions: &mut Vec<Action>,
) {
    if !ui.is_rect_visible(picture) {
        return;
    }
    let state = view.player.status(&message.id).state;
    let id = bubble_id(&view.chat.id, &message.id).with("sticker-sound");
    if sound_badge(ui, id, picture, state, audio, view.locale).clicked() {
        actions.push(sound_action(&view.chat.id, &message.id, audio, state));
    }
}

/// Whether this content downloads on its own once drawn, as the bubbles decide
/// with `auto_download_allowed`: stickers always load, other media and
/// documents follow the setting, and nothing over the size limit starts.
pub(super) fn download_starts_by_itself(content: &Content, auto_download: bool) -> bool {
    match content {
        Content::Sticker { media, .. } => auto_download_allowed(media, true, auto_download),
        other => other
            .media()
            .is_some_and(|media| auto_download_allowed(media, false, auto_download)),
    }
}

/// Stickers always download when visible, while other media follows the setting.
/// Every automatic download still respects the shared size limit.
pub(super) fn auto_download_allowed(media: &Media, sticker: bool, auto_download: bool) -> bool {
    media.is_within_download_limit() && (sticker || auto_download)
}

/// Draws a video. GIFs play in place; other videos play in the bubble once
/// clicked, downloading first when needed, with controls along the bottom.
#[allow(clippy::too_many_arguments)]
pub(super) fn video(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    gif: bool,
    width: f32,
    actions: &mut Vec<Action>,
) -> f32 {
    use crate::video::State;
    let palette = view.palette;
    // A video sent before FS Whats made thumbnails has none; its file is
    // here, so its first frame stands in. Without either, it is a file card.
    let thumbnail = message.thumbnail.as_deref();
    if thumbnail.is_none() && media.path.is_none() {
        let title = if gif {
            "GIF".to_owned()
        } else {
            crate::i18n::gettext(view.locale, "Video").into_owned()
        };
        let mut detail = Vec::new();
        if let Some(seconds) = seconds {
            detail.push(crate::util::duration(seconds));
        }
        detail.push(crate::util::bytes(media.size));
        attachment(
            ui,
            view,
            message,
            media,
            Icon::Video,
            &title,
            &detail.join(" · "),
            width,
            actions,
        );
        return width;
    }
    let limit = width.min(PICTURE_WIDTH);
    // Without its size, a widescreen frame that fills the bubble: the hint is
    // in pixels, so a bare 16 by 9 would shrink it to the narrowest picture.
    let size = frame_size(
        media,
        Some((1280, 720)),
        limit,
        PICTURE_HEIGHT.min(limit * 1.3),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let playing = match (&media.path, gif) {
        (Some(path), true) => Some(fixture_animation(
            ui,
            path,
            rect,
            view.animate && response.hovered(),
        )),
        _ => None,
    };
    if let Some(FixtureFrame::Ready(texture)) = &playing {
        if ui.is_rect_visible(rect) {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && let Some(path) = &media.path
        {
            actions.push(Action::OpenFile(path.clone()));
        }
        return size.x;
    }
    let status = media
        .path
        .as_ref()
        .filter(|_| !gif)
        .and_then(|_| view.video.status(&message.id));
    if ui.is_rect_visible(rect) {
        if status.is_some() {
            view.video.saw(&message.id);
        }
        match status
            .as_ref()
            .and_then(|_| fixture_video_frame(ui, view.video))
        {
            Some(frame) => {
                ui.painter().rect_filled(rect, 6.0, Color32::BLACK);
                paint_texture(
                    ui,
                    fit_within(frame.resolution_vec2(), rect),
                    frame.id(),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    6.0,
                );
            }
            None => match (thumbnail, &media.path) {
                (Some(thumbnail), _) => {
                    // Registering the poster decodes it, so it waits for the row to show.
                    let uri = thumbnail_uri(ui.ctx(), &message.chat, &message.id, thumbnail);
                    paint_cover(ui, uri, rect, 6.0);
                }
                (None, Some(path)) => {
                    ui.painter().rect_filled(rect, 6.0, Color32::BLACK);
                    if let FixtureFrame::Ready(texture) = fixture_animation(ui, path, rect, false) {
                        paint_texture(
                            ui,
                            fit_within(texture.resolution_vec2(), rect),
                            texture.id(),
                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            6.0,
                        );
                    }
                }
                (None, None) => {}
            },
        }
        let state = status.as_ref().map(|status| status.state);
        if state != Some(State::Playing) {
            ui.painter()
                .rect_filled(rect, 6.0, Color32::from_black_alpha(40));
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(48.0));
            ui.painter()
                .circle_filled(disc.center(), 24.0, Color32::from_black_alpha(140));
            match (&media.path, &media.state) {
                (Some(_), _)
                    if state == Some(State::Loading)
                        || matches!(playing, Some(FixtureFrame::Pending)) =>
                {
                    theme::paint_spinner(ui, disc, 24.0, Color32::WHITE)
                }
                (Some(_), _) if gif => {
                    theme::paint_icon(ui, Icon::ExternalLink, disc, 22.0, Color32::WHITE)
                }
                (None, MediaState::Downloading) => theme::paint_progress(
                    ui,
                    disc,
                    24.0,
                    download_fraction(view, message),
                    Color32::WHITE,
                ),
                (None, MediaState::Failed(_)) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 22.0, palette.danger)
                }
                (Some(_), _) | (None, MediaState::Idle) => {
                    theme::paint_icon(ui, Icon::Play, disc, 22.0, Color32::WHITE)
                }
            }
        }
        match (&status, &media.path) {
            (Some(status), Some(path)) => {
                // Controls show while paused and while the pointer is over
                // the video, as in other players.
                if status.state == State::Paused
                    || (status.state == State::Playing && ui.rect_contains_pointer(rect))
                {
                    video_controls(
                        ui,
                        &VideoControls {
                            player: view.video,
                            locale: view.locale,
                            accent: view.palette.accent,
                            expanded: false,
                            window: true,
                        },
                        &message.id,
                        path,
                        rect,
                        status,
                        actions,
                    );
                }
            }
            _ => {
                let mut label = Vec::new();
                if gif {
                    label.push("GIF".to_owned());
                }
                if let Some(seconds) = seconds {
                    label.push(crate::util::duration(seconds));
                }
                if media.path.is_none() {
                    label.push(crate::util::bytes(media.size));
                }
                if !label.is_empty() {
                    let galley = ui.painter().layout_no_wrap(
                        label.join(" · "),
                        theme::medium(11.5),
                        Color32::WHITE,
                    );
                    let chip = Rect::from_min_size(
                        pos2(rect.left() + 8.0, rect.bottom() - galley.size().y - 14.0),
                        galley.size() + vec2(12.0, 6.0),
                    );
                    ui.painter().rect_filled(
                        chip,
                        chip.height() / 2.0,
                        Color32::from_black_alpha(140),
                    );
                    ui.painter()
                        .galley(chip.min + vec2(6.0, 3.0), galley, Color32::WHITE);
                }
            }
        }
    }
    let auto = ui.is_rect_visible(rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        video_clicked(view, message, media, gif, auto, actions);
    }
    // The two clicks of a double-click play and pause between them; the
    // video then opens over the window as it was.
    if response.double_clicked()
        && !gif
        && let Some(path) = &media.path
    {
        actions.push(expand_video_action(&message.id, path));
    }
    size.x
}

/// What a click on a video does: a downloaded video plays or pauses, a GIF
/// that cannot play here opens in the system viewer, and a video still on
/// WhatsApp's servers downloads and then plays. The full-window viewer is a
/// separate way in, from the message's own menu, so a clip keeps playing in
/// its bubble here. `downloading` is set when this frame already asked for the
/// download.
fn video_clicked(
    view: &View<'_>,
    message: &Message,
    media: &Media,
    gif: bool,
    downloading: bool,
    actions: &mut Vec<Action>,
) {
    match &media.path {
        Some(path) if gif => actions.push(Action::OpenFile(path.clone())),
        Some(path) => actions.push(Action::PlayVideo {
            message: message.id.clone(),
            path: path.clone(),
        }),
        None => {
            if !downloading && !matches!(media.state, MediaState::Downloading) {
                actions.push(Action::Download {
                    manual: true,
                    card: None,
                    chat: view.chat.id.clone(),
                    message: message.id.clone(),
                });
            }
            if !gif {
                actions.push(Action::PlayVideoWhenDownloaded(message.id.clone()));
            }
        }
    }
}

/// The offscreen reference painter has no AppKit host. Only materialize
/// a frame here when a test actually paints the active, visible video.
fn fixture_video_frame(ui: &egui::Ui, video: &crate::video::Player) -> Option<egui::TextureHandle> {
    Some(ui.ctx().load_texture(
        "fixture-video",
        crate::bounded_image::texture_image(video.fixture_frame()?),
        egui::TextureOptions::LINEAR,
    ))
}

/// Draws a round video message (PTV) as a circle that plays in place when
/// clicked, with a ring for the progress. Returns its width.
fn video_note(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    actions: &mut Vec<Action>,
) -> f32 {
    use crate::video::State;
    let palette = view.palette;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(NOTE_SIDE), Sense::click());
    let status = media
        .path
        .as_ref()
        .and_then(|_| view.video.status(&message.id));
    if ui.is_rect_visible(rect) {
        if status.is_some() {
            view.video.saw(&message.id);
        }
        let center = rect.center();
        // Leave room around the picture for the progress ring.
        let picture = rect.shrink(5.0);
        let rendered = status
            .as_ref()
            .and_then(|_| fixture_video_frame(ui, view.video));
        let frame = rendered
            .as_ref()
            .map(|frame| (frame.id(), frame.resolution_vec2()));
        let poster = || {
            let bytes = message.thumbnail.as_deref()?;
            let uri = thumbnail_uri(ui.ctx(), &message.chat, &message.id, bytes);
            match egui::Image::new(uri).load_for_size(ui.ctx(), picture.size()) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some((texture.id, texture.size)),
                _ => None,
            }
        };
        match frame.or_else(poster) {
            Some((texture, size)) => paint_texture(
                ui,
                picture,
                texture,
                {
                    let [min, max] = crate::video::square_uv(size.x, size.y);
                    Rect::from_min_max(min.into(), max.into())
                },
                picture.width() / 2.0,
            ),
            None => {
                ui.painter()
                    .circle_filled(center, picture.width() / 2.0, palette.surface);
            }
        }
        let state = status.as_ref().map(|status| status.state);
        let ring = NOTE_SIDE / 2.0 - 2.0;
        if let Some(status) = &status {
            ui.painter().circle_stroke(
                center,
                ring,
                Stroke::new(3.0, palette.secondary.gamma_multiply(0.35)),
            );
            ui.painter().add(egui::Shape::line(
                crate::video::arc(center.into(), ring, status.fraction())
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                Stroke::new(3.0, palette.accent),
            ));
        }
        let hovered = ui.rect_contains_pointer(rect);
        let disc = Rect::from_center_size(center, Vec2::splat(48.0));
        let waiting = matches!(
            (&media.path, &media.state, state),
            (Some(_), _, Some(State::Loading)) | (None, MediaState::Downloading, _)
        );
        let icon = match (&media.path, &media.state, state) {
            _ if waiting => None,
            // Only a pause sign under the pointer covers a playing video.
            (Some(_), _, Some(State::Playing)) => hovered.then_some(Icon::Pause),
            (None, MediaState::Failed(_), _) => Some(Icon::CircleAlert),
            _ => Some(Icon::Play),
        };
        if state != Some(State::Playing) {
            ui.painter().circle_filled(
                center,
                picture.width() / 2.0,
                Color32::from_black_alpha(40),
            );
        }
        if waiting || icon.is_some() {
            ui.painter()
                .circle_filled(center, 24.0, Color32::from_black_alpha(140));
        }
        if waiting {
            // A clip still loading into the player has no amount to show.
            let fraction = media
                .path
                .is_none()
                .then(|| download_fraction(view, message))
                .flatten();
            theme::paint_progress(ui, disc, 24.0, fraction, Color32::WHITE);
        } else if let Some(icon) = icon {
            let color = if icon == Icon::CircleAlert {
                palette.danger
            } else {
                Color32::WHITE
            };
            theme::paint_icon(ui, icon, disc, 22.0, color);
        }
        // The time while it plays, otherwise its length.
        let label = match &status {
            Some(status) => Some(crate::util::duration(status.position.as_secs() as u32)),
            None => seconds
                .map(crate::util::duration)
                .or_else(|| media.path.is_none().then(|| crate::util::bytes(media.size))),
        };
        if let Some(label) = label {
            let galley = ui.painter().layout_no_wrap(
                label,
                theme::tabular(fastframe_fonts::Weight::Medium, 11.5),
                Color32::WHITE,
            );
            let chip = Rect::from_center_size(
                pos2(center.x, picture.bottom() - galley.size().y / 2.0 - 16.0),
                galley.size() + vec2(12.0, 6.0),
            );
            ui.painter()
                .rect_filled(chip, chip.height() / 2.0, Color32::from_black_alpha(140));
            ui.painter()
                .galley(chip.min + vec2(6.0, 3.0), galley, Color32::WHITE);
        }
    }
    let auto = ui.is_rect_visible(rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        video_clicked(view, message, media, false, auto, actions);
    }
    NOTE_SIDE
}

/// Paints a texture into `rect` with rounded corners; a radius of half the
/// side makes a circle.
fn paint_texture(ui: &egui::Ui, rect: Rect, texture: egui::TextureId, uv: Rect, radius: f32) {
    ui.painter().add(
        egui::epaint::RectShape::filled(
            rect,
            CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8),
            Color32::WHITE,
        )
        .with_texture(texture, uv),
    );
}

/// The largest rect with the proportions of `size` centred in `rect`.
fn fit_within(size: Vec2, rect: Rect) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return rect;
    }
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    Rect::from_center_size(rect.center(), size * scale)
}

/// Lines an attachment's name may take before it is cut.
const ATTACHMENT_NAME_ROWS: usize = 2;

/// The width of an attachment card's name in a card `card` points wide: what
/// the icon, the action and the gaps between them leave.
fn attachment_name_width(card: f32) -> f32 {
    (card - 70.0).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attachment(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    icon: Icon,
    title: &str,
    detail: &str,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    // Include margins in the settled row width.
    let card = (width - 20.0).max(0.0);
    // The name takes a second line before it is cut, so files whose long
    // names share their start can be told apart; one still cut shows whole
    // under the pointer.
    let name = widgets::line(
        ui,
        title,
        theme::medium(14.0),
        palette.text,
        attachment_name_width(card),
        ATTACHMENT_NAME_ROWS,
    );
    let rows = name.galley.rows.len().max(1) as f32;
    let taller = name.size().y * (rows - 1.0) / rows;
    let cut = name.galley.elided;
    let response = Frame::new()
        .fill(palette.window.gamma_multiply(0.35))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(card);

            let disc = |ui: &mut egui::Ui| {
                let (disc, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                ui.painter().circle_filled(
                    disc.center(),
                    18.0,
                    palette.accent.gamma_multiply(0.25),
                );
                theme::paint_icon(ui, icon, disc, 18.0, palette.accent);
            };
            let action = |ui: &mut egui::Ui| match (&media.path, &media.state) {
                (Some(_), _) => {
                    theme::icon(ui, Icon::ExternalLink, 18.0, palette.secondary);
                }
                (None, MediaState::Downloading) => {
                    theme::progress(ui, 18.0, download_fraction(view, message), palette.accent);
                }
                (None, _) => {
                    theme::icon(ui, Icon::Download, 18.0, palette.secondary);
                }
            };
            let column = |ui: &mut egui::Ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.set_width(attachment_name_width(card));
                    let (_, rect) = ui.allocate_space(name.size());
                    name.paint(ui, rect.min, palette.text);
                    let detail = match &media.state {
                        MediaState::Failed(error) => {
                            crate::i18n::gettext(view.locale, "{error}. Click to retry.")
                                .replace("{error}", error)
                        }
                        _ => detail.to_owned(),
                    };
                    theme::text(ui, detail, theme::regular(12.0), palette.secondary);
                });
            };
            // Fix the row left-to-right at the card width in own bubbles.
            ui.allocate_ui_with_layout(
                vec2(card, 52.0 + taller),
                Layout::left_to_right(egui::Align::Center),
                |ui| {
                    disc(ui);
                    column(ui);
                    action(ui);
                },
            );
        })
        .response;
    let auto = ui.is_rect_visible(response.rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && auto_download_allowed(media, false, view.auto_download);
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("card"),
            response.rect,
        );
    });
    let response = ui
        .interact(
            response.rect,
            ui.scope_id().with(("attachment", &message.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if cut {
        response.on_hover_text(title)
    } else {
        response
    };
    if response.clicked() && !auto {
        match &media.path {
            Some(path) => actions.push(Action::OpenFile(path.clone())),
            None if !matches!(media.state, MediaState::Downloading) => {
                actions.push(Action::Download {
                    manual: true,
                    card: None,
                    chat: view.chat.id.clone(),
                    message: message.id.clone(),
                })
            }
            None => {}
        }
    }
}

/// The space above a conversation's messages that keeps a short one at the
/// bottom of the view: what `natural`, the height the messages took last
/// frame, leaves of the viewport. Unmeasured, there is none.
fn bottom_filler(viewport: f32, natural: Option<f32>, spacing: f32) -> f32 {
    natural.map_or(0.0, |natural| (viewport - natural - spacing).max(0.0))
}

/// Draws the in-chat player with a waveform for voice notes or a track and music badge
/// for audio files. Playback, seeking and speed controls remain shared between both types.
#[allow(clippy::too_many_arguments)]
fn voice_player(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    waveform: &[u8],
    width: f32,
    reserve: f32,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    use crate::audio::State;
    let palette = view.palette;
    let status = view.player.status(&message.id);
    let button = 36.0;
    let bar_height = 30.0;
    let chip = 44.0;
    let voice_note = matches!(
        message.content,
        Content::Audio {
            voice_note: true,
            ..
        }
    );
    // The chip appears with the playable clip; the waveform takes its space
    // back while the audio is still downloading.
    let shows_chip = media.path.is_some();
    let wave_width = (width
        - button
        - 10.0
        - if shows_chip { chip + 10.0 } else { 0.0 }
        - if voice_note { 0.0 } else { button + 10.0 })
    .max(0.0);
    let bars: Vec<u8> = if !waveform.is_empty() {
        waveform.to_vec()
    } else if let Some(bars) = view.player.bars(&message.id) {
        bars.to_vec()
    } else {
        vec![12; crate::voice::BARS]
    };
    let fill = palette.accent.gamma_multiply(0.22);
    let hover = palette.accent.gamma_multiply(0.38);
    let waiting = |ui: &mut egui::Ui, fraction: Option<f32>| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(button), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), button / 2.0, fill);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.centered_and_justified(|ui| {
                theme::progress(ui, 18.0, fraction, palette.accent);
            });
        });
    };
    // Force left-to-right layout at the player's width inside own bubbles.
    let mut duration = None;
    // The play button, waveform and speed chip, which keep their clicks
    // while messages are being selected (#1054).
    let mut controls = Rect::NOTHING;
    let row = ui.allocate_ui_with_layout(
        vec2(width.max(0.0), button),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            match (&media.path, &media.state) {
                (None, MediaState::Downloading) => waiting(ui, download_fraction(view, message)),
                (None, _) => {
                    if theme::circle_button(
                        ui,
                        Icon::Download,
                        button,
                        fill,
                        hover,
                        palette.accent,
                        crate::i18n::gettext(view.locale, "Download").as_ref(),
                    )
                    .clicked()
                    {
                        actions.push(Action::Download {
                            manual: true,
                            card: None,
                            chat: view.chat.id.clone(),
                            message: message.id.clone(),
                        });
                    }
                }
                (Some(path), _) => match status.state {
                    State::Loading => waiting(ui, None),
                    State::Playing | State::Paused | State::Idle => {
                        let (icon, tooltip) = if status.state == State::Playing {
                            (Icon::Pause, crate::i18n::gettext(view.locale, "Pause"))
                        } else {
                            (Icon::Play, crate::i18n::gettext(view.locale, "Play"))
                        };
                        let response = theme::circle_button(
                            ui,
                            icon,
                            button,
                            fill,
                            hover,
                            palette.accent,
                            &tooltip,
                        );
                        controls = controls.union(response.rect);
                        if response.clicked() {
                            actions.push(Action::PlayVoice {
                                message: message.id.clone(),
                                path: path.clone(),
                            });
                        }
                    }
                },
            }
            let mut wave_middle = None;
            ui.vertical(|ui| {
                // The waveform's column may be narrower than the row: an audio
                // file keeps room for its music badge on the right. A failure
                // notice as wide as the row would otherwise push the bubble
                // past its settled card width, out to the right, and the whole
                // transcript with it.
                ui.set_width(wave_width.max(0.0));
                ui.spacing_mut().item_spacing.y = 2.0;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(wave_width, bar_height), Sense::click());
                wave_middle = Some(rect.center().y);
                let pitch = 3.0;
                let count = (rect.width() / pitch).floor() as usize;
                let fraction = if status.total > Duration::ZERO {
                    status.position.as_secs_f32() / status.total.as_secs_f32()
                } else {
                    0.0
                };
                let played_until = rect.left() + fraction * rect.width();
                let quiet = palette.secondary.gamma_multiply(0.7);
                let kind = if voice_note {
                    "voice-waveform"
                } else {
                    "audio-track"
                };
                ui.ctx().data_mut(|data| {
                    data.insert_temp(bubble_id(&view.chat.id, &message.id).with(kind), rect);
                });
                if !voice_note {
                    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
                    ui.painter().rect_filled(track, 2.0, quiet);
                    if fraction > 0.0 {
                        ui.painter().rect_filled(
                            Rect::from_min_max(track.min, pos2(played_until, track.bottom())),
                            2.0,
                            palette.accent,
                        );
                    }
                } else if count > 0 {
                    for index in 0..count {
                        let level = f32::from(bars[index * bars.len() / count]) / 100.0;
                        let height = (2.0 + level * (bar_height - 4.0)).max(2.0);
                        let x = rect.left() + index as f32 * pitch + 1.0;
                        let colour = if status.state != State::Idle && x <= played_until {
                            palette.accent
                        } else {
                            quiet
                        };
                        ui.painter().rect_filled(
                            Rect::from_center_size(
                                egui::pos2(x, rect.center().y),
                                vec2(2.0, height),
                            ),
                            1.0,
                            colour,
                        );
                    }
                }
                if (!voice_note || matches!(status.state, State::Playing | State::Paused))
                    && rect.width() >= 10.0
                {
                    let knob = played_until.clamp(rect.left() + 5.0, rect.right() - 5.0);
                    ui.painter().circle_filled(
                        egui::pos2(knob, rect.center().y),
                        5.0,
                        palette.accent,
                    );
                }
                if let Some(path) = &media.path {
                    controls = controls.union(rect);
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked()
                        && let Some(pointer) = response.interact_pointer_pos()
                    {
                        let fraction = if rect.width() > 0.0 {
                            ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        actions.push(Action::SeekVoice {
                            message: message.id.clone(),
                            path: path.clone(),
                            fraction,
                        });
                    }
                }
                // Show playback position while active, otherwise total duration.
                let shown = match status.state {
                    State::Playing | State::Paused => {
                        crate::util::duration(status.position.as_secs() as u32)
                    }
                    _ => seconds
                        .or_else(|| {
                            (status.total > Duration::ZERO).then_some(status.total.as_secs() as u32)
                        })
                        .map(crate::util::duration)
                        .unwrap_or_else(|| crate::util::bytes(media.size)),
                };
                let (text, font) = match &media.state {
                    MediaState::Failed(error) => (
                        crate::i18n::gettext(view.locale, "{error}. Click to retry.")
                            .replace("{error}", error),
                        theme::regular(11.5),
                    ),
                    _ => (
                        shown,
                        theme::tabular(fastframe_fonts::Weight::Regular, 11.5),
                    ),
                };
                let shown = theme::text(ui, text, font, palette.secondary).rect;
                duration = Some(shown);
                // A dot beside the length until their voice message is heard,
                // here or on another device.
                if voice_note
                    && !message.from_me
                    && message.status != Delivery::Played
                    && !matches!(media.state, MediaState::Failed(_))
                {
                    let dot = Rect::from_center_size(
                        pos2(shown.right() + 7.0, shown.center().y),
                        Vec2::splat(6.0),
                    );
                    ui.painter()
                        .circle_filled(dot.center(), 3.0, palette.accent);
                    // The time beside it keeps clear of the dot too.
                    duration = Some(shown.union(dot));
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            bubble_id(&view.chat.id, &message.id).with("unheard"),
                            dot,
                        );
                    });
                }
            });
            if !voice_note {
                let (slot, response) = ui.allocate_exact_size(Vec2::splat(button), Sense::hover());
                let at = Rect::from_center_size(
                    pos2(slot.center().x, wave_middle.unwrap_or(slot.center().y)),
                    Vec2::splat(button),
                );
                ui.painter().circle_filled(at.center(), button / 2.0, fill);
                theme::paint_icon(ui, Icon::Music, at, 20.0, palette.accent);
                let label = crate::i18n::gettext(view.locale, "Audio");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, label.as_ref())
                });
                ui.ctx().data_mut(|data| {
                    data.insert_temp(bubble_id(&view.chat.id, &message.id).with("audio-file"), at);
                });
            }
            // Speed chip, cycling 1x, 1.5x, and 2x like the phone. The
            // message menu lists every speed, including 1.25x and 1.75x.
            if shows_chip {
                let speed = view.voice_speed;
                // The label follows the click at once, faded until this
                // clip actually plays at that speed.
                let preparing = view.player.preparing_speed(&message.id);
                // Reserve the chip's place in the row, then draw it level
                // with the middle of the waveform rather than the whole row.
                let size = vec2(chip, 20.0);
                let (slot, _) = ui.allocate_exact_size(size, Sense::hover());
                let at = Rect::from_center_size(
                    egui::pos2(slot.center().x, wave_middle.unwrap_or(slot.center().y)),
                    size,
                );
                let response = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                        speed_pill(ui, view, size, speed, speed > 1.0, preparing)
                    })
                    .inner;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(speed_chip_id(&view.chat.id, &message.id), response.rect);
                });
                controls = controls.union(response.rect);
                if response.clicked() {
                    actions.push(speed_action(
                        view.chat,
                        crate::audio::next_cycled_speed(speed),
                    ));
                }
                response.on_hover_text(if preparing {
                    crate::i18n::gettext(view.locale, "Preparing playback speed")
                } else {
                    crate::i18n::gettext(
                        view.locale,
                        "Playback speed. Right-click for every speed.",
                    )
                });
            }
        },
    );
    // Only this frame's rect: one left from an earlier frame, before the row
    // scrolled or the controls went, would keep its clicks from the row.
    let controls_id = player_controls_id(&view.chat.id, &message.id);
    ui.ctx().data_mut(|data| {
        if controls.is_positive() {
            data.insert_temp(controls_id, controls);
        } else {
            data.remove::<Rect>(controls_id);
        }
    });
    let auto = media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    // The time and ticks share the duration's line, as on the phone. A long
    // error leaves them no room, so they keep a line of their own.
    let right = row.response.rect.right();
    duration
        .filter(|duration| duration.right() + 8.0 + reserve <= right)
        .map(|duration| {
            Rect::from_min_max(
                pos2(right - reserve, duration.center().y - 7.5),
                pos2(right, duration.center().y + 7.5),
            )
        })
}

/// A selecting row's check box: an outline, or ticked in the accent.
fn select_box(ui: &egui::Ui, palette: &Palette, rect: Rect, checked: bool) {
    if checked {
        ui.painter().rect_filled(rect, 4.0, palette.accent);
        theme::paint_icon(ui, Icon::Check, rect, 14.0, palette.on_accent);
    } else {
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.5, palette.secondary),
            egui::StrokeKind::Inside,
        );
    }
}

/// Loading state above the oldest visible message.
fn top_of_history(
    ui: &mut egui::Ui,
    locale: crate::i18n::Locale,
    palette: &Palette,
    conversation: &Conversation,
) {
    ui.vertical_centered(|ui| {
        if !conversation.complete {
            if conversation.loading_older {
                theme::spinner(ui, 18.0, palette.accent);
            } else {
                ui.add_space(18.0);
            }
        } else if conversation.fetching_phone {
            ui.horizontal(|ui| {
                let width = 260.0;
                ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                theme::spinner(ui, 16.0, palette.accent);
                theme::text(
                    ui,
                    crate::i18n::gettext(locale, "Loading older messages from your phone…"),
                    theme::regular(12.5),
                    palette.secondary,
                );
            });
        } else if conversation.messages.is_empty() {
            ui.add_space(24.0);
            if conversation.fetching_phone {
                widgets::chip(
                    ui,
                    palette,
                    &crate::i18n::gettext(locale, "Loading messages from your phone…"),
                );
            } else {
                widgets::chip(
                    ui,
                    palette,
                    &crate::i18n::gettext(locale, "No messages here yet"),
                );
            }
        } else {
            ui.add_space(6.0);
        }
    });
}

/// Clamps message-selection drags to the view while the pointer is outside it.
/// This keeps a row under the pointer during edge scrolling. The input hook
/// adjusts positions before egui processes them, using the previous frame's
/// view rectangle.
pub struct SelectionLeash {
    pub view: std::sync::Arc<std::sync::Mutex<Option<Rect>>>,
    rows: std::sync::Arc<std::sync::Mutex<Vec<crate::transcript::Row>>>,
    holding: bool,
}

impl SelectionLeash {
    pub fn new(
        view: std::sync::Arc<std::sync::Mutex<Option<Rect>>>,
        rows: std::sync::Arc<std::sync::Mutex<Vec<crate::transcript::Row>>>,
    ) -> Self {
        Self {
            view,
            rows,
            holding: false,
        }
    }
}

impl egui::plugin::Plugin for SelectionLeash {
    fn debug_name(&self) -> &'static str {
        "fs-whats-selection-leash"
    }

    // Only the test renderer represents selected emoji with placeholders.
    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        for command in &mut output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                let rows = self.rows.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(refined) = crate::transcript::refine(text, &rows) {
                    *text = refined;
                }
            }
        }
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let Some(view) = *self.view.lock().unwrap_or_else(|p| p.into_inner()) else {
            self.holding = false;
            return;
        };
        // The chat list's resize handle reaches into the view from its left
        // edge, as the scroll bar does on the right. Leashing a drag of the
        // handle pinned the pointer, and the list's edge, just inside the
        // view: stuck at its widest, or growing while dragged left (#239).
        let handle = ctx.global_style().interaction.resize_grab_radius_side;
        let inside = |pos: &egui::Pos2| {
            view.contains(*pos) && pos.x >= view.left() + handle && pos.x < view.right() - 16.0
        };
        let mut gone = Vec::new();
        for (index, event) in input.events.iter_mut().enumerate() {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        self.holding = inside(pos);
                    } else {
                        if self.holding && !view.contains(*pos) {
                            *pos = clamp_into(*pos, view);
                        }
                        self.holding = false;
                    }
                }
                egui::Event::PointerMoved(pos) if self.holding && !view.contains(*pos) => {
                    *pos = clamp_into(*pos, view);
                }
                // Ignore PointerGone during a drag so selection continues.
                egui::Event::PointerGone if self.holding => gone.push(index),
                _ => {}
            }
        }
        for index in gone.into_iter().rev() {
            input.events.remove(index);
        }
    }
}

fn clamp_into(pos: egui::Pos2, view: Rect) -> egui::Pos2 {
    egui::pos2(
        pos.x.clamp(view.left() + 2.0, view.right() - 18.0),
        pos.y.clamp(view.top() + 2.0, view.bottom() - 2.0),
    )
}

/// The live ballot is HistoryChoices.swift. These controls exist exclusively
/// for the windowless input tests alongside the rest of their transcript.
mod ballot_fixture {
    use crate::model::{Action, Content, Dialog, Message};
    use crate::theme::{self, Icon, Palette};
    use crate::ui::polls::{selection_after_click, vote_detail};
    use crate::ui::widgets;
    use egui::{Align, Layout, Sense, Stroke, pos2, vec2};
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ballot(
        ui: &mut egui::Ui,
        palette: &Palette,
        locale: crate::i18n::Locale,
        message: &Message,
        width: f32,
        enabled: bool,
        pending: bool,
        actions: &mut Vec<Action>,
    ) {
        let Content::Poll {
            question,
            options,
            state,
        } = &message.content
        else {
            return;
        };
        let response =
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                let question = widgets::line(
                    ui,
                    question,
                    theme::semibold(14.0),
                    palette.text,
                    width,
                    usize::MAX,
                );
                let (rect, _) = ui.allocate_exact_size(question.size(), Sense::hover());
                if ui.is_rect_visible(rect) {
                    question.paint(ui, rect.min, palette.text);
                }
                theme::text(
                    ui,
                    if state.selectable == 1 {
                        crate::i18n::gettext(locale, "Select one answer")
                    } else {
                        crate::i18n::gettext(locale, "Select answers")
                    },
                    theme::regular(11.5),
                    palette.secondary,
                );
                ui.add_space(4.0);
                for (index, option) in options.iter().enumerate() {
                    let selected = state.selected.contains(&index);
                    let label = widgets::line(
                        ui,
                        option,
                        theme::regular(13.5),
                        palette.text,
                        (width - 58.0).max(50.0),
                        3,
                    );
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(width, label.size().y.max(18.0) + 34.0),
                        if enabled && state.can_vote && !pending {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let active = enabled && state.can_vote && !pending;
                    if ui.is_rect_visible(rect) {
                        if active && response.hovered() {
                            ui.painter().rect_filled(rect, 5.0, palette.surface_hover);
                        }
                        let center = pos2(rect.left() + 10.0, rect.top() + 16.0);
                        if selected {
                            ui.painter().circle_filled(center, 8.0, palette.accent);
                            theme::paint_icon(
                                ui,
                                Icon::Check,
                                egui::Rect::from_center_size(center, vec2(12.0, 12.0)),
                                12.0,
                                palette.window,
                            );
                        } else {
                            ui.painter().circle_stroke(
                                center,
                                8.0,
                                Stroke::new(1.5, palette.secondary),
                            );
                        }
                        label.paint(ui, pos2(rect.left() + 25.0, rect.top() + 6.0), palette.text);
                        let count = state.counts.get(index).copied().unwrap_or_default();
                        ui.painter().text(
                            pos2(rect.right() - 5.0, center.y),
                            egui::Align2::RIGHT_CENTER,
                            count.to_string(),
                            theme::regular(12.0),
                            palette.secondary,
                        );
                        let track = egui::Rect::from_min_size(
                            pos2(rect.left() + 25.0, rect.bottom() - 12.0),
                            vec2((width - 30.0).max(0.0), 6.0),
                        );
                        ui.painter()
                            .rect_filled(track, 3.0, palette.text.gamma_multiply(0.10));
                        if state.voters > 0 && count > 0 {
                            let fraction = (count as f32 / state.voters as f32).min(1.0);
                            let bar = egui::Rect::from_min_size(
                                track.min,
                                vec2(track.width() * fraction, track.height()),
                            );
                            ui.painter().rect_filled(
                                bar,
                                3.0,
                                if selected {
                                    palette.accent
                                } else {
                                    palette.secondary
                                },
                            );
                        }
                    }
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            crate::ui::conversation::bubble_id(&message.chat, &message.id)
                                .with(("poll-option", index)),
                            rect,
                        )
                    });
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, active, selected, option)
                    });
                    if active
                        && response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        && let Some(choices) = selection_after_click(state, index)
                    {
                        actions.push(Action::VotePoll {
                            chat: message.chat.clone(),
                            message: message.id.clone(),
                            choices,
                        });
                    }
                }
                let detail = vote_detail(locale, state, pending);
                let line = widgets::line(
                    ui,
                    &detail,
                    theme::regular(11.0),
                    palette.dim,
                    width,
                    usize::MAX,
                );
                let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
                if ui.is_rect_visible(rect) {
                    line.paint(ui, rect.min, palette.dim);
                }
                if !state.can_vote {
                    widgets::rich_text(
                        ui,
                        &crate::i18n::gettext(locale, "Voting key unavailable · use your phone"),
                        theme::regular(11.0),
                        palette.dim,
                    );
                } else if !enabled {
                    theme::text(
                        ui,
                        crate::i18n::gettext(locale, "Reconnect to vote"),
                        theme::regular(11.0),
                        palette.dim,
                    );
                }
            });
        if enabled
            && state.refresh_needed
            && !state.refreshing
            && ui.is_rect_visible(response.response.rect)
        {
            actions.push(Action::RefreshPoll {
                chat: message.chat.clone(),
                message: message.id.clone(),
            });
        }
    }

    /// The message timestamp stays above this full-width action, like interactive cards.
    pub(super) fn results_button(
        ui: &mut egui::Ui,
        palette: &Palette,
        locale: crate::i18n::Locale,
        message: &Message,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        let Content::Poll { state, .. } = &message.content else {
            return;
        };
        let enabled = state.voters > 0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
        let rect = rect.expand2(vec2(10.0, 0.0));
        let rect = egui::Rect::from_min_max(rect.min, rect.max + vec2(0.0, 5.0));
        let response = ui.interact(
            rect,
            crate::ui::conversation::bubble_id(&message.chat, &message.id).with("poll-results"),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let show_votes = crate::i18n::gettext(locale, "Show votes");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, show_votes.as_ref())
        });
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                crate::ui::conversation::bubble_id(&message.chat, &message.id)
                    .with("poll-results-rect"),
                rect,
            )
        });
        if enabled && (response.hovered() || response.has_focus()) {
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius {
                    sw: 10,
                    se: 10,
                    ..Default::default()
                },
                palette.text.gamma_multiply(0.04),
            );
        }
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            Stroke::new(1.0, palette.secondary.gamma_multiply(0.2)),
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            crate::i18n::gettext(locale, "Show votes"),
            theme::medium(13.5),
            if enabled {
                palette.link
            } else {
                palette.secondary
            },
        );
        theme::reveal_focus(&response);
        if enabled
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            actions.push(Action::ShowDialog(Dialog::PollResults {
                chat: message.chat.clone(),
                message: message.id.clone(),
            }));
        }
    }

    #[test]
    fn visible_polls_request_history_automatically_without_a_control() {
        use crate::model::PollState;
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut row = crate::archive::fixture_message("chat", "poll", 100, false);
        row.content = Content::Poll {
            question: "Lunch?".into(),
            options: vec!["Pizza".into(), "Pasta".into()],
            state: PollState {
                selectable: 1,
                can_vote: true,
                refresh_needed: true,
                ..Default::default()
            },
        };
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ballot(
                ui,
                &Palette::dark(),
                crate::i18n::Locale::English,
                &row,
                320.0,
                true,
                false,
                &mut actions,
            )
        });
        output.textures_delta.clear();
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::RefreshPoll { .. }))
        );
        let Content::Poll { state, .. } = &mut row.content else {
            panic!("poll")
        };
        state.refreshing = true;
        actions.clear();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ballot(
                ui,
                &Palette::dark(),
                crate::i18n::Locale::English,
                &row,
                320.0,
                true,
                false,
                &mut actions,
            )
        });
        output.textures_delta.clear();
        assert!(
            actions.is_empty(),
            "rendering while waiting cannot submit more requests"
        );
    }
}

// A windowless test has no NSScrollView or NSTextView. Model their
// accessible hierarchy for the same geometry and navigation assertions.
mod accessibility {
    use egui::accesskit::{Rect as AkRect, Role};

    /// A rect in AccessKit's physical pixels.
    fn bounds(rect: egui::Rect, ppp: f32) -> AkRect {
        AkRect {
            x0: f64::from(rect.min.x * ppp),
            y0: f64::from(rect.min.y * ppp),
            x1: f64::from(rect.max.x * ppp),
            y1: f64::from(rect.max.y * ppp),
        }
    }

    /// Only request a spoken label for a visible node attached to the tree.
    pub(super) fn container(
        ui: &mut egui::Ui,
        id: egui::Id,
        rect: egui::Rect,
        label: impl FnOnce() -> String,
        len: usize,
    ) -> egui::Response {
        let response = crate::ui::widgets::messages_stop(ui, id, rect);
        if ui.ctx().accesskit_node_builder(id, |_| ()).is_some() {
            let label = label();
            let ppp = ui.ctx().pixels_per_point();
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_role(Role::ListBox);
                node.set_label(label);
                node.set_size_of_set(len);
                node.set_bounds(bounds(rect, ppp));
            });
        }
        response
    }

    /// The builder of a row's `Ui` in the list `list`: the row's node is an item
    /// of the list's node rather than of the containers in between, and the
    /// row's ids come from `salt` alone, as with `id_salt`. Unlike `id_salt`,
    /// which leaves the row's own node id counting the rows drawn before it, the
    /// node id is fixed too: a list that lays out only the rows near the view
    /// would otherwise rename its current row whenever that count changes, and
    /// a screen reader would hear the same item again.
    pub(super) fn row_builder(
        ui: &egui::Ui,
        salt: impl std::hash::Hash + std::fmt::Debug,
        list: egui::Id,
    ) -> egui::UiBuilder {
        // `id_salt` hashes its salt into an `IdSalt` before combining it with
        // the `Ui`'s id: the same here keeps the row's `Ui` id, and every id
        // made from it, as it was. Automatic ids inside the row now come from
        // the fixed id too, so they no longer shift either.
        egui::UiBuilder::new()
            .scope_id(ui.make_persistent_id(egui::IdSalt::new(salt)))
            .accessibility_parent(list)
    }

    pub(super) fn mark_row(
        ctx: &egui::Context,
        row: egui::Id,
        label: String,
        index: usize,
        len: usize,
        rect: egui::Rect,
    ) {
        let ppp = ctx.pixels_per_point();
        ctx.accesskit_node_builder(row, |node| {
            node.set_role(Role::ListBoxOption);
            node.set_label(label);
            node.set_position_in_set(index);
            node.set_size_of_set(len);
            node.set_bounds(bounds(rect, ppp));
        });
    }

    /// The list's node hangs from the node of the Ui around it, and its
    /// label is worked out then; a hidden list has no node and no label.
    #[test]
    fn the_container_node_has_its_place_and_none_while_hidden() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let id = egui::Id::unique("list");
        let list = id.accesskit_id();
        let run = |hidden: bool| {
            let mut asked = false;
            let mut outer = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let builder = egui::UiBuilder::new().id_salt("outer");
                let builder = if hidden { builder.invisible() } else { builder };
                ui.scope_builder(builder, |ui| {
                    // A node of its own, as the conversation around the
                    // message list has.
                    outer = Some(ui.unique_id().accesskit_id());
                    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                        node.set_role(Role::GenericContainer);
                    });
                    let rect = ui.max_rect();
                    container(
                        ui,
                        id,
                        rect,
                        || {
                            asked = true;
                            "Messages".to_owned()
                        },
                        3,
                    );
                });
            });
            output.textures_delta.clear();
            let tree = output
                .platform_output
                .accesskit_update
                .expect("accessibility tree");
            (tree, asked, outer.expect("drawn"))
        };
        let (tree, asked, outer) = run(false);
        assert!(asked);
        let parent = tree
            .nodes
            .iter()
            .find(|(_, node)| node.children().contains(&list))
            .map(|(id, _)| *id);
        assert_eq!(parent, Some(outer), "under the Ui around it");
        let (_, node) = tree.nodes.iter().find(|(node, _)| *node == list).unwrap();
        assert_eq!(node.role(), Role::ListBox);
        assert_eq!(node.label(), Some("Messages"));
        let (tree, asked, _) = run(true);
        assert!(!asked, "no label for a hidden list");
        assert!(
            tree.nodes.iter().all(|(node, _)| *node != list),
            "no node for a hidden list"
        );
    }
}
