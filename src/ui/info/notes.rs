//! Only one page and the current editor live in the window.
use super::*;
use crate::model::{NOTE_PAGE, Note, NoteOp};

#[derive(Default)]
pub(crate) struct Panel {
    query: String,
    requested: String,
    offset: usize,
    rows: Vec<Note>,
    draft: Option<Note>,
    focus: bool,
    confirm: Option<i64>,
    pending: bool,
    failed: bool,
}

impl Panel {
    pub(crate) fn edit(&mut self, note: Note) {
        self.draft = Some(note);
        self.focus = true;
        self.confirm = None;
    }
    pub(crate) fn start(&mut self, op: &NoteOp) {
        self.pending = true;
        self.failed = false;
        if let NoteOp::List(query, offset) = op {
            self.requested.clone_from(query);
            self.offset = *offset;
        } else {
            self.requested.clear();
            self.query.clear();
            self.offset = 0;
        }
        self.rows.clear();
        self.confirm = None;
    }
    pub(crate) fn receive(&mut self, result: Option<Vec<Note>>) {
        self.pending = false;
        self.failed = result.is_none();
        if let Some(rows) = result {
            self.rows = rows;
            self.draft = None;
        }
    }
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, chat: &str) {
    let locale = app.locale;
    header(
        app,
        ui,
        Icon::X,
        &crate::i18n::gettext(locale, "Close"),
        &crate::i18n::gettext(locale, "Private notes"),
        Action::CloseInfo,
        false,
    );
    let p = app.palette;
    let mut panel = std::mem::take(&mut app.notes);
    Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 9.0;
            if panel.failed {
                ui.label(crate::i18n::gettext(
                    locale,
                    "Could not load or save notes.",
                ));
            }
            if let Some(note) = &mut panel.draft {
                ui.strong(crate::i18n::gettext(locale, "Private note"));
                let editor = ui.add_enabled(
                    !panel.pending,
                    egui::TextEdit::multiline(&mut note.text)
                        .id(egui::Id::unique("private-note-editor").with((&app.id, chat, note.id)))
                        .hint_text(crate::i18n::gettext(locale, "Write a note…"))
                        .desired_width(f32::INFINITY)
                        .desired_rows(4),
                );
                if std::mem::take(&mut panel.focus) {
                    editor.request_focus();
                }
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!panel.pending && !note.text.trim().is_empty(), |ui| {
                        if theme::pill_button(ui, &p, &crate::i18n::gettext(locale, "Save"), true)
                            .clicked()
                        {
                            app.actions.push(Action::Notes(NoteOp::Save(note.clone())));
                        }
                    });
                    if !panel.pending
                        && theme::pill_button(
                            ui,
                            &p,
                            &crate::i18n::gettext(locale, "Cancel"),
                            false,
                        )
                        .clicked()
                    {
                        app.actions.push(Action::OpenNotes {
                            chat: chat.into(),
                            message: None,
                        });
                    }
                });
                ui.small(crate::i18n::gettext(
                    locale,
                    "Only on this Mac. The text stays even if the message is deleted.",
                ));
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("note-source")
                    .show(ui, |ui| source(ui, note, locale));
                return;
            }
            widgets::search_field(
                ui,
                locale,
                &p,
                egui::Id::unique("notes-search").with(chat),
                &mut panel.query,
                &crate::i18n::gettext(locale, "Search notes and messages"),
                ui.available_width(),
            )
            .tab_stop(Stop::InfoControl(1));
            if panel.query != panel.requested {
                app.actions
                    .push(Action::Notes(NoteOp::List(panel.query.clone(), 0)));
                return;
            }
            if panel.pending {
                ui.vertical_centered(|ui| theme::spinner(ui, 22.0, p.secondary));
                return;
            }
            if panel.failed {
                if theme::pill_button(ui, &p, &crate::i18n::gettext(locale, "Try again"), false)
                    .clicked()
                {
                    app.actions.push(Action::Notes(NoteOp::List(
                        panel.query.clone(),
                        panel.offset,
                    )));
                }
                return;
            }
            if panel.rows.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    Icon::StickyNote,
                    &crate::i18n::gettext(locale, "Private notes"),
                    &if panel.query.is_empty() {
                        crate::i18n::gettext(
                            locale,
                            "Right-click a message and choose Add private note.",
                        )
                    } else {
                        crate::i18n::gettext(locale, "No results")
                    },
                );
                return;
            }
            let mut edit = None;
            egui::ScrollArea::vertical()
                .id_salt(("notes", chat, panel.offset))
                .show(ui, |ui| {
                    for note in panel.rows.iter().take(NOTE_PAGE) {
                        let Some(id) = note.id else { continue };
                        ui.push_id(id, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(egui::RichText::new(&note.text).strong());
                            Frame::new()
                                .fill(p.tint(theme::TINT_FIELD))
                                .corner_radius(10)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    source(ui, note, locale);
                                });
                            ui.horizontal(|ui| {
                                if panel.confirm == Some(id) {
                                    if theme::pill_button(
                                        ui,
                                        &p,
                                        &crate::i18n::gettext(locale, "Delete note"),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        app.actions.push(Action::Notes(NoteOp::Delete(id)));
                                    }
                                    if theme::pill_button(
                                        ui,
                                        &p,
                                        &crate::i18n::gettext(locale, "Cancel"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        panel.confirm = None;
                                    }
                                } else {
                                    if theme::icon_button(
                                        ui,
                                        Icon::Pencil,
                                        16.0,
                                        p.secondary,
                                        p.text,
                                        &crate::i18n::gettext(locale, "Edit"),
                                    )
                                    .clicked()
                                    {
                                        edit = Some(note.clone());
                                    }
                                    if theme::icon_button(
                                        ui,
                                        Icon::Trash,
                                        16.0,
                                        p.secondary,
                                        p.text,
                                        &crate::i18n::gettext(locale, "Delete"),
                                    )
                                    .clicked()
                                    {
                                        panel.confirm = Some(id);
                                    }
                                }
                            });
                            ui.separator();
                        });
                    }
                    ui.horizontal(|ui| {
                        if panel.offset > 0
                            && theme::pill_button(
                                ui,
                                &p,
                                &crate::i18n::gettext(locale, "Previous"),
                                false,
                            )
                            .clicked()
                        {
                            app.actions.push(Action::Notes(NoteOp::List(
                                panel.query.clone(),
                                panel.offset.saturating_sub(NOTE_PAGE),
                            )));
                        }
                        if panel.rows.len() > NOTE_PAGE
                            && theme::pill_button(
                                ui,
                                &p,
                                &crate::i18n::gettext(locale, "Next"),
                                false,
                            )
                            .clicked()
                        {
                            app.actions.push(Action::Notes(NoteOp::List(
                                panel.query.clone(),
                                panel.offset + NOTE_PAGE,
                            )));
                        }
                    });
                });
            if let Some(note) = edit {
                panel.edit(note);
            }
        });
    app.notes = panel;
}

fn source(ui: &mut egui::Ui, note: &Note, locale: crate::i18n::Locale) {
    ui.small(format!(
        "{} · {}",
        note.sender,
        crate::util::moment_stamp(locale, note.sent)
    ));
    ui.label(&note.snapshot);
}
