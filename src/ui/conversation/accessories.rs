//! Short-lived rows surrounding the native composer. Callback indexes are
//! scoped to one frame and one draft. Swift never has to resolve a chat id.
use super::*;
use serde_json::{Value, json};
use std::ffi::c_void;

unsafe extern "C" {
    fn fs_chat_accessories(
        host: *mut c_void,
        token: u64,
        scale: f64,
        data: *const u8,
        len: usize,
        thumb: *const u8,
        thumb_len: usize,
        callback: extern "C" fn(u64, i32),
    );
}
#[derive(Default)]
struct State {
    pending: Option<Accessories>,
    displayed: Option<(u64, u64, Vec<Command>)>,
    click: Option<(u64, Command)>,
    serial: u64,
    // Menu tracking can spin the AppKit event loop. A concurrent frame
    // must not resolve this menu's indexes against a different set of rows.
    tracking: bool,
    pin: Option<(u64, String)>,
}
enum Command {
    Actions(Vec<Action>),
    Pin(Action, String),
    Info,
    Labels,
}

thread_local! {static STATE:RefCell<State>=RefCell::default();}
pub(super) fn begin() {
    STATE.with_borrow_mut(|s| s.pending = None);
}
extern "C" fn notify(token: u64, index: i32) {
    STATE.with_borrow_mut(|state| {
        let Some((live, owner, commands)) = &mut state.displayed else {
            return;
        };
        if token != *live {
            return;
        }
        if matches!(index, -3 | -4) {
            state.tracking = index == -3;
            return;
        }
        let command = match index {
            -1 => Command::Info,
            -2 => Command::Labels,
            n if (n as usize) < commands.len() => {
                std::mem::replace(&mut commands[n as usize], Command::Actions(Vec::new()))
            }
            _ => return,
        };
        state.click = Some((*owner, command));
    });
    crate::macos::wake_process()
}

fn allowed(app: &App) -> bool {
    app.accounts.get(app.active).is_some()
        && !app.app_lock.is_locked()
        && !app.call_screen_up()
        && !app.media_overlay_up()
        && !app.dropping
        && app.dialog.is_none()
}

pub(super) fn sync(app: &App, host: WindowHost<'_>, ppp: f32) {
    let Some(view) = host.view() else { return };
    if STATE.with_borrow(|s| {
        s.tracking
            && allowed(app)
            && s.pending
                .as_ref()
                .is_some_and(|b| b.same && b.owner == app.composer_owner_key())
    }) {
        return;
    }
    let (token, data) = STATE.with_borrow_mut(|s| {
        s.tracking = false;
        s.serial = s.serial.wrapping_add(1);
        if let Some(bars) = s
            .pending
            .take()
            .filter(|bars| allowed(app) && bars.owner == app.composer_owner_key())
        {
            s.displayed = Some((s.serial, bars.owner, bars.commands));
            // The usual idle frame has only a title chip. Keep the command
            // owner active without serializing a model or mounting a full
            // window overlay for an empty set of controls.
            let has_rows = bars.data["rows"].as_array().is_some_and(|r| !r.is_empty());
            let bytes = if has_rows
                || ["empty", "menu", "pin"]
                    .iter()
                    .any(|k| bars.data.get(*k).is_some())
            {
                serde_json::to_vec(&bars.data).unwrap_or_default()
            } else {
                Vec::new()
            };
            (s.serial, bytes)
        } else {
            s.displayed = None;
            s.click = None;
            (0, Vec::new())
        }
    });
    let thumbnail = if !data.is_empty() {
        app.shown_preview()
            .and_then(|p| match &p.state {
                LinkPreviewState::Ready(c) => c.thumbnail.as_deref(),
                _ => None,
            })
            .unwrap_or_default()
    } else {
        &[]
    };
    // AppKit copies the snapshot and the small JPEG synchronously.
    unsafe {
        fs_chat_accessories(
            view,
            token,
            ppp.into(),
            data.as_ptr(),
            data.len(),
            thumbnail.as_ptr(),
            thumbnail.len(),
            notify,
        )
    }
}

pub(super) struct Accessories {
    owner: u64,
    same: bool,
    commands: Vec<Command>,
    rows: Vec<(f32, Value)>,
    data: Value,
}

impl Accessories {
    pub(super) fn new(app: &mut App) -> Self {
        let owner = app.composer_owner_key();
        let (same, click) = STATE.with_borrow_mut(|s| {
            (
                s.displayed.as_ref().is_some_and(|(_, id, _)| *id == owner),
                s.click
                    .take()
                    .filter(|(id, _)| *id == owner && allowed(app)),
            )
        });
        if let Some((_, command)) = click {
            match command {
                Command::Actions(actions) => app.actions.extend(actions),
                Command::Pin(action, next) => {
                    STATE.with_borrow_mut(|s| s.pin = Some((owner, next)));
                    app.actions.push(action);
                }
                Command::Info => {
                    if let Some(chat) = app.current_chat().map(|chat| chat.id.clone()) {
                        app.actions.push(Action::OpenInfo(chat));
                    }
                }
                Command::Labels => {
                    if let Some(chat) = app.current_chat() {
                        if crate::ui::labels::native_menu_available(app) {
                            crate::ui::labels::open_native_menu(app, chat)
                        } else {
                            app.actions.push(Action::ShowDialog(Dialog::Labels))
                        }
                    }
                }
            }
        }
        Self {
            owner,
            same,
            commands: Vec::new(),
            rows: Vec::new(),
            data: json!({"accent":app.palette.accent.to_srgba_unmultiplied()}),
        }
    }
    pub(super) fn same_chat(&self) -> bool {
        self.same
    }
    pub(super) fn finish(self) {
        STATE.with_borrow_mut(|s| s.pending = Some(self));
    }
    fn register(&mut self, command: Command) -> usize {
        let i = self.commands.len();
        self.commands.push(command);
        i
    }
    fn control(
        &mut self,
        title: impl AsRef<str>,
        icon: &str,
        action: Action,
        enabled: bool,
    ) -> Value {
        let index = self.register(Command::Actions(if enabled {
            vec![action]
        } else {
            Vec::new()
        }));
        json!({"title":title.as_ref(),"icon":icon,"index":index,"enabled":enabled})
    }
    fn row(&mut self, title: &str, detail: &str, buttons: Vec<Value>) {
        self.rows.push((
            if detail.is_empty() { 42. } else { 52. },
            json!({"title":title,"detail":detail,"buttons":buttons}),
        ));
    }
    pub(super) fn empty(&mut self, rect: [f32; 4], app: &App) {
        let detail = if app.chats.is_empty() {
            gettext(app.locale, "Your chats appear on the left as they load.")
        } else {
            gettext(app.locale, "Select a chat on the left.")
        };
        let hint = app.settings.show_shortcut_hints.then(|| {
            crate::ui::keys::label(&gettext(
                app.locale,
                "Ctrl+K to search · ? for keyboard shortcuts",
            ))
        });
        self.data["empty"] = json!({"rect":rect,"title":"FS Whats","detail":detail,"hint":hint});
    }
    pub(super) fn pins(&mut self, app: &App, chat: &Chat, rect: [f32; 4]) -> f32 {
        let now = crate::util::now();
        let Some(pins) = app.chat_pins.get(&chat.id) else {
            return 0.;
        };
        let rows = live_pins(pins, now);
        let Some(expiry) = rows.iter().map(|p| p.expires_at).min() else {
            return 0.;
        };
        app.process_waker()
            .wake_after(Duration::from_secs((expiry - now).min(86400) as u64 + 1));
        let shown = STATE.with_borrow(|s| {
            shown_pin(
                &rows,
                s.pin
                    .as_ref()
                    .filter(|(id, _)| *id == self.owner)
                    .map(|(_, s)| s.as_str()),
            )
        });
        let row = &rows[shown];
        let index = self.register(Command::Pin(
            Action::OpenMessage {
                chat: chat.id.clone(),
                message: row.id.clone(),
            },
            rows[next_pin(rows.len(), shown)].id.clone(),
        ));
        let text = markup::plain(&app.resolve_mention_tokens(&row.text), &[]);
        self.data["pin"] = json!({"rect":rect,"title":text,"segments":pin_bar_segments(6.,rect[3]-12.,rows.len()),"width":PIN_BAR_WIDTH,"active":shown,"index":index});
        rect[3]
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn more(
        &mut self,
        app: &App,
        chat: &Chat,
        anchor: [f32; 4],
        notes: Option<Action>,
        media: Option<bool>,
        search: Option<Action>,
        calls: bool,
    ) {
        let l = |s| gettext(app.locale, s);
        let id = || chat.id.clone();
        let mut items = vec![self.control(l("Info"), "info.circle", Action::OpenInfo(id()), true)];
        if let Some(action) = notes {
            items.push(self.control(l("Private notes"), "note.text", action, true))
        }
        if let Some(active) = media {
            let actions = if active {
                vec![Action::CloseInfo]
            } else {
                vec![
                    Action::OpenInfo(id()),
                    Action::ShowInfo(crate::model::InfoView::Media(crate::model::MediaTab::Media)),
                ]
            };
            let index = self.register(Command::Actions(actions));
            items.push(json!({"title":l("Media, links and docs"),"icon":"photo","index":index}));
        }
        if let Some(action) = search {
            items.push(self.control(l("Search messages"), "magnifyingglass", action, true));
            if calls {
                items.push(self.control(l("Voice call"), "phone", Action::StartCall(id()), true));
                items.push(self.control(
                    l("Video call"),
                    "video",
                    Action::StartVideoCall(id()),
                    true,
                ));
            }
            if let Some(comm) = app.community_of_chat(chat) {
                items.push(self.control(
                    l("Community: {name}").replace("{name}", &comm.name),
                    "person.3",
                    Action::OpenCommunity(comm.id.clone()),
                    true,
                ))
            }
        }
        items.push(self.control(
            l("Select messages"),
            "checkmark.circle",
            Action::StartSelection,
            true,
        ));
        items.push(self.control(
            l(if chat.pinned { "Unpin" } else { "Pin to top" }),
            "pin",
            Action::SetPinned(id(), !chat.pinned),
            true,
        ));
        items.push(self.control(
            l(if chat.archived {
                "Unarchive"
            } else {
                "Archive"
            }),
            "archivebox",
            Action::SetArchived(id(), !chat.archived),
            true,
        ));
        items.push(self.control(
            l("Export chat"),
            "square.and.arrow.up",
            Action::ShowDialog(Dialog::ExportChat {
                chat: id(),
                include_media: false,
            }),
            !chat.locked && app.chat_export.is_none(),
        ));
        if let Some(c) = crate::ui::blocking::control(app, &chat.id) {
            items.push(self.control(c.text, "hand.raised", c.action, c.enabled))
        }
        items.push(self.control(
            l("Clear chat"),
            "eraser",
            Action::ShowDialog(Dialog::ConfirmClearChat(id())),
            app.is_connected(),
        ));
        if chat.can_leave(&app.our_ids()) {
            items.push(self.control(
                l("Leave group"),
                "rectangle.portrait.and.arrow.right",
                Action::ShowDialog(Dialog::ConfirmLeaveGroup(id())),
                app.is_connected(),
            ))
        }
        if let Some(phone) = chat.phone() {
            items.push(self.control(
                l("Copy phone number"),
                "doc.on.doc",
                Action::CopyText(format!("+{phone}")),
                true,
            ))
        }
        items.push(self.control(l("Close chat"), "xmark", Action::CloseChat, true));
        self.data["menu"] = json!({"rect":anchor,"items":items});
    }
    pub(super) fn tools(&mut self, app: &App, chat: &Chat, anchor: [f32; 4]) {
        let l = |s| gettext(app.locale, s);
        let items = [
            self.control(
                l("Photos, videos and files"),
                "photo",
                Action::Attach { documents: false },
                true,
            ),
            self.control(l("Take photo"), "camera", Action::OpenCamera, true),
            self.control(
                l("Send as document"),
                "doc",
                Action::Attach { documents: true },
                true,
            ),
            self.control(
                l("Send location"),
                "mappin",
                Action::ShowDialog(Dialog::SendLocation(chat.id.clone())),
                true,
            ),
            self.control(
                l("Send contact"),
                "person.crop.circle",
                Action::ShowDialog(Dialog::SendContacts(chat.id.clone())),
                true,
            ),
            self.control(
                l("Create poll"),
                "chart.bar",
                Action::ShowDialog(Dialog::CreatePoll(chat.id.clone())),
                true,
            ),
            self.control(
                l("Schedule message…"),
                "clock",
                Action::ShowDialog(Dialog::Schedule {
                    chat: chat.id.clone(),
                    id: None,
                }),
                true,
            ),
            self.control(
                l("Scheduled messages"),
                "calendar",
                Action::Open(crate::model::Page::Scheduled),
                true,
            ),
        ];
        self.data["menu"] = json!({"rect":anchor,"items":items,"above":true});
    }

    pub(super) fn selection(&mut self, app: &App, chat: &Chat, selected: &[String]) {
        let l = |s| gettext(app.locale, s);
        let populated = !selected.is_empty();
        let can_revoke = app
            .conversations
            .get(&chat.id)
            .is_some_and(|c| selection_can_revoke(&c.messages, selected, crate::util::now()));
        let mut choices = Vec::new();
        for (title, for_everyone, enabled) in [
            (l("Delete for everyone"), true, can_revoke),
            (l("Delete for me"), false, populated),
        ] {
            choices.push(self.control(
                title,
                "trash",
                Action::ShowDialog(Dialog::ConfirmDeleteSelection {
                    chat: chat.id.clone(),
                    messages: selected.to_vec(),
                    for_everyone,
                }),
                enabled,
            ));
        }
        let buttons = vec![
            self.control(l("Cancel"), "xmark", Action::CancelSelection, true),
            self.control(
                l("Forward"),
                "arrowshape.turn.up.right",
                Action::ShowDialog(Dialog::Forward {
                    chat: chat.id.clone(),
                    messages: selected.to_vec(),
                }),
                populated,
            ),
            json!({"title":l("Delete"),"icon":"trash","items":choices,"enabled":populated}),
        ];
        self.row(
            &l("{count} selected").replace("{count}", &selected.len().to_string()),
            "",
            buttons,
        );
    }

    pub(super) fn read_only(&mut self, app: &App, chat: &Chat, blocked: bool) {
        let l = |s| gettext(app.locale, s);
        let ours = app.our_ids();
        let mut buttons = Vec::new();
        let title = if blocked {
            if let Some(c) = crate::ui::blocking::control(app, &chat.id) {
                buttons.push(self.control(c.text, "", c.action, c.enabled))
            }
            l("You blocked this contact")
        } else if chat.is_channel() {
            l(if chat.left {
                "You left this channel"
            } else {
                "Channels are read-only in FS Whats"
            })
        } else if chat.left
            || (!ours.is_empty() && !chat.participants.is_empty() && !chat.lists_any(&ours))
        {
            l("You left this group")
        } else {
            l("Only {admins} can send messages")
                .replace("{admins}", &l("admins"))
                .into()
        };
        self.row(&title, "", buttons)
    }

    pub(super) fn recording(&mut self, app: &App) {
        let Some(recorder) = app.recording.as_ref() else {
            return;
        };
        let buttons = [
            self.control(
                gettext(app.locale, "Cancel"),
                "trash",
                Action::CancelRecording,
                true,
            ),
            self.control(
                gettext(app.locale, "Send"),
                "paperplane.fill",
                Action::SendRecording,
                true,
            ),
        ];
        self.rows.push((44.,json!({"title":crate::util::duration(recorder.elapsed().as_secs() as u32),"buttons":buttons,"levels":recorder.levels(),"listening":recorder.listening()})));
        app.process_waker().wake_after(Duration::from_millis(100));
    }

    pub(super) fn suggestions(&mut self, choices: Vec<(String, Action)>, selected: usize, _: &App) {
        let rows = choices
            .into_iter()
            .map(|(label, a)| self.control(label, "", a, true))
            .collect::<Vec<_>>();
        self.rows.push((
            rows.len().min(MENTION_ROWS) as f32 * 34. + 8.,
            json!({"choices":rows,"selected":selected}),
        ));
    }

    pub(super) fn draft(&mut self, app: &mut App, chat: &Chat, unsent: Option<usize>) {
        let locale = app.locale;
        let l = |s| gettext(locale, s).into_owned();
        if app.pending.is_empty()
            && app.recording.is_none()
            && let Some(shown) = app.shown_preview()
        {
            let (title, detail) = match &shown.state {
                LinkPreviewState::Dismissed => (String::new(), String::new()),
                LinkPreviewState::Loading => (l("Loading preview…"), String::new()),
                LinkPreviewState::Ready(c) => (
                    c.preview
                        .title
                        .clone()
                        .unwrap_or_else(|| c.preview.url.clone()),
                    c.preview
                        .description
                        .clone()
                        .unwrap_or_else(|| c.preview.url.clone()),
                ),
            };
            if !title.is_empty() {
                let cancel = self.control(
                    l("Remove link preview"),
                    "xmark",
                    Action::DismissLinkPreview,
                    true,
                );
                self.rows.push((
                    56.,
                    json!({"title":title,"detail":detail,"thumbnail":true,"buttons":[cancel]}),
                ));
            }
        }
        if app.editing.is_some() {
            let cancel = self.control(l("Cancel"), "xmark", Action::CancelEdit, true);
            self.row(&l("Edit message"), "", vec![cancel]);
        } else if let Some(reply) = app.reply_to.clone() {
            let cancel = self.control(l("Cancel"), "xmark", Action::CancelReply, true);
            if let Some(quoted) = app.reply_preview(&reply, &chat.id) {
                let who = if quoted.from_me {
                    l("You")
                } else {
                    app.display_name_or(&quoted.sender, quoted.sender_name.as_deref())
                };
                let summary = markup::plain(&quoted.summary_in(locale), &app.mention_list(quoted));
                self.row(&who, &summary, vec![cancel]);
            } else if reply.chat.is_some() {
                self.row(
                    &l("Reply"),
                    &l("Original group message unavailable"),
                    vec![cancel],
                );
            } else {
                app.reply_to = None;
            }
        }
        if let Some(samples) = unsent
            && app.recording.is_none()
            && app.editing.is_none()
        {
            let cancel = self.control(
                l("Discard voice message"),
                "trash",
                Action::DiscardUnsentVoice,
                true,
            );
            let seconds = (samples as f64 / f64::from(crate::voice::RATE))
                .round()
                .max(1.) as u32;
            self.row(
                &l("Voice message ({duration}) not sent")
                    .replace("{duration}", &crate::util::duration(seconds)),
                "",
                vec![cancel],
            );
        }
    }
    pub(super) fn uploads(&mut self, app: &App, chat: &str) {
        for upload in app.uploads.iter().filter(|u| u.chat == chat) {
            let name = if upload.name.is_empty() {
                gettext(app.locale, "Photo").into_owned()
            } else {
                upload.name.clone()
            };
            let title = gettext(app.locale, "Sending {name}").replace("{name}", &name);
            let mut amount = format!("{}%", upload.percent);
            if let Some(seconds) = upload.seconds_left {
                amount.push_str(" · ");
                amount.push_str(
                    &gettext(app.locale, "{time} left")
                        .replace("{time}", &crate::util::duration(seconds)),
                );
            }
            let cancel = self.control(
                gettext(app.locale, "Cancel"),
                "xmark",
                Action::CancelUpload(upload.id),
                true,
            );
            self.rows.push((
                44.,
                json!({"title":title,"detail":amount,"progress":upload.percent,"buttons":[cancel]}),
            ));
        }
    }

    pub(super) fn layout(&mut self, x: f32, top: f32, w: f32, mut y: f32) -> f32 {
        let mut rows = Vec::new();
        for (height, mut item) in self.rows.drain(..) {
            let h = height.min((y - top - STRIP_GAP).max(0.));
            if h < 30. {
                break;
            }
            y -= h + STRIP_GAP;
            item["rect"] = json!([x, y, w, h]);
            rows.push(item);
        }
        self.data["rows"] = Value::Array(rows);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_choices_expire_with_their_token_or_chat() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) =
            App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
        let chat = Chat::new("1@s.whatsapp.net".into(), "Test".into());
        app.open_chat = Some(chat.id.clone());
        app.chats.push(chat.clone());
        let mut bars = Accessories::new(&mut app);
        bars.tools(&app, &chat, [10., 20., 30., 30.]);
        let camera = bars.data["menu"]["items"][1]["index"].as_i64().unwrap() as i32;
        STATE.with_borrow_mut(|s| s.displayed = Some((12, bars.owner, bars.commands)));
        notify(11, camera);
        assert!(STATE.with_borrow(|s| s.click.is_none()));
        notify(12, camera);
        app.open_chat = None;
        Accessories::new(&mut app);
        assert!(!app.actions.contains(&Action::OpenCamera));
        STATE.with_borrow_mut(|s| *s = State::default());
    }
}
