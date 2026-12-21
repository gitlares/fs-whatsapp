//! Only one page and the current editor live in the window.
use super::native::Built;
use crate::app::App;
use crate::i18n::{Locale, gettext};
use crate::model::{Action, InfoView, NOTE_PAGE, Note, NoteOp};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

/// Scope native editing callbacks to one opening of the list or editor.
/// Closing a panel, including on account changes, discards its generation.
fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default)]
pub(crate) struct Panel {
    query: String,
    generation: u64,
    offset: usize,
    rows: Vec<Note>,
    draft: Option<Note>,
    confirm: Option<i64>,
    pending: bool,
    failed: bool,
}

impl Panel {
    pub(crate) fn edit(&mut self, note: Note) {
        self.draft = Some(note);
        self.generation = generation();
        self.confirm = None;
    }
    pub(crate) fn start(&mut self, op: &NoteOp) {
        self.pending = true;
        self.failed = false;
        if let NoteOp::List(query, offset) = op {
            if self.generation == 0 {
                self.generation = generation();
            }
            self.query.clone_from(query);
            self.offset = *offset;
        } else {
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
            if self.draft.take().is_some() {
                self.generation = generation();
            }
        }
    }
}

fn source(note: &Note, locale: Locale) -> Value {
    json!({
        "t": "source",
        "sender": format!("{} · {}", note.sender, crate::util::moment_stamp(locale, note.sent)),
        "text": note.snapshot,
    })
}

pub(super) fn build(panel: &Panel, locale: Locale) -> Built {
    let mut items = Vec::new();
    let key = format!("notes:{}:", panel.generation);
    let button = |id: &str, title: &str| {
        json!({
            "id": format!("{key}{id}"), "title": title, "enabled": !panel.pending
        })
    };
    if let Some(note) = &panel.draft {
        items.push(json!({
            "t": "editor", "id": format!("{key}text:"), "text": note.text,
            "title": gettext(locale, "Private note"), "hint": gettext(locale, "Write a note…"),
            "enabled": !panel.pending,
        }));
        let mut save = button("save", &gettext(locale, "Save"));
        save["enabled"] = json!(!panel.pending && !note.text.trim().is_empty());
        items.push(
            json!({"t":"actions", "buttons":[save,button("cancel",&gettext(locale,"Cancel"))]}),
        );
    } else {
        items.push(json!({
            "t": "search", "id": format!("{key}query:"), "text": panel.query,
            "hint": gettext(locale, "Search notes and messages"),
        }));
    }
    if panel.failed {
        items.push(json!({"t":"line", "text":gettext(locale,"Could not load or save notes.")}));
    }
    if let Some(note) = &panel.draft {
        items.push(json!({"t":"line","size":12,"text":gettext(locale,"Only on this Mac. The text stays even if the message is deleted.")}));
        items.push(source(note, locale));
    } else if panel.pending {
        items.push(json!({"t":"loading"}));
    } else if panel.failed {
        let mut retry = button("retry", &gettext(locale, "Try again"));
        retry["t"] = json!("button");
        items.push(retry);
    } else if panel.rows.is_empty() {
        let text = if panel.query.is_empty() {
            gettext(locale, "Right-click a message and choose Add private note.")
        } else {
            gettext(locale, "No results")
        };
        items.push(json!({"t":"line", "text": text, "space":12}));
    } else {
        for note in panel.rows.iter().take(NOTE_PAGE) {
            let Some(id) = note.id else { continue };
            items.push(json!({"t":"annotation","text":note.text,"space":10}));
            items.push(source(note, locale));
            let buttons = if panel.confirm == Some(id) {
                [
                    button(&format!("delete:{id}"), &gettext(locale, "Delete note")),
                    button("keep", &gettext(locale, "Cancel")),
                ]
            } else {
                let mut edit = button(&format!("edit:{id}"), &gettext(locale, "Edit"));
                let mut delete = button(&format!("confirm:{id}"), &gettext(locale, "Delete"));
                edit["symbol"] = json!("pencil");
                delete["symbol"] = json!("trash");
                [edit, delete]
            };
            items.push(json!({"t":"actions","buttons":buttons}));
        }
        let mut buttons = Vec::new();
        if panel.offset > 0 {
            buttons.push(button("prev", &gettext(locale, "Previous")));
        }
        if panel.rows.len() > NOTE_PAGE {
            buttons.push(button("next", &gettext(locale, "Next")));
        }
        if !buttons.is_empty() {
            items.push(json!({"t":"actions","buttons":buttons}));
        }
    }
    Built {
        page: json!({"key":format!("{key}{}",panel.offset),"items":items,"title":gettext(locale,"Private notes")}),
        replies: Default::default(),
        images: Vec::new(),
    }
}

pub(super) fn apply(app: &mut App, event: &str) {
    let Some(info) = app.info.as_ref() else {
        return;
    };
    if info.view != InfoView::Notes
        || app.open_chat.as_ref() != Some(&info.chat)
        || !app.info_visible()
        || !app.info_media_allowed()
        || app.app_lock.is_locked()
    {
        return;
    }
    if let Some(action) = app.notes.event(&info.chat, event) {
        app.actions.push(action);
    }
}

impl Panel {
    fn event(&mut self, chat: &str, event: &str) -> Option<Action> {
        let (revision, command) = event.split_once(':')?;
        if self.generation == 0 || revision.parse::<u64>().ok()? != self.generation {
            return None;
        }
        if let Some(draft) = self.draft.as_mut() {
            if self.pending {
                return None;
            }
            if let Some(text) = command.strip_prefix("text:") {
                draft.text = text.to_owned();
            } else if command == "save" && !draft.text.trim().is_empty() {
                return Some(Action::Notes(NoteOp::Save(draft.clone())));
            } else if command == "cancel" {
                return Some(Action::OpenNotes {
                    chat: chat.into(),
                    message: None,
                });
            }
            return None;
        }
        if let Some(query) = command.strip_prefix("query:") {
            if query != self.query {
                self.query = query.to_owned();
                self.confirm = None;
                return Some(Action::Notes(NoteOp::List(self.query.clone(), 0)));
            }
            return None;
        }
        if self.pending {
            return None;
        }
        let offset = match command {
            "prev" if self.offset > 0 => self.offset.saturating_sub(NOTE_PAGE),
            "next" if self.rows.len() > NOTE_PAGE => self.offset + NOTE_PAGE,
            "retry" if self.failed => self.offset,
            "keep" => {
                self.confirm = None;
                return None;
            }
            _ => {
                let (kind, id) = command.split_once(':')?;
                let id = id.parse::<i64>().ok()?;
                let note = self
                    .rows
                    .iter()
                    .take(NOTE_PAGE)
                    .find(|row| row.id == Some(id))?;
                match kind {
                    "edit" => self.edit(note.clone()),
                    "confirm" => self.confirm = Some(id),
                    "delete" if self.confirm == Some(id) => {
                        self.confirm = None;
                        return Some(Action::Notes(NoteOp::Delete(id)));
                    }
                    _ => {}
                }
                return None;
            }
        };
        Some(Action::Notes(NoteOp::List(self.query.clone(), offset)))
    }
}

#[cfg(test)]
pub(crate) fn test_model(app: &App) -> Value {
    build(&app.notes, app.locale).page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> Note {
        Note {
            id: Some(42),
            sender: "Ada".into(),
            sent: 1,
            snapshot: "Synthetic snapshot".into(),
            text: "Draft".into(),
        }
    }

    #[test]
    fn search_pages_and_deletions_stay_bound_to_the_visible_list() {
        let mut panel = Panel::default();
        panel.start(&NoteOp::List("".into(), 0));
        let revision = panel.generation;
        assert_eq!(
            panel.event("a", &format!("{revision}:query:one:two")),
            Some(Action::Notes(NoteOp::List("one:two".into(), 0)))
        );
        panel.receive(Some(vec![note(); NOTE_PAGE + 1]));
        assert_eq!(
            panel.event("a", &format!("{revision}:next")),
            Some(Action::Notes(NoteOp::List("one:two".into(), NOTE_PAGE)))
        );
        assert!(panel.event("a", &format!("{revision}:delete:42")).is_none());
        panel.event("a", &format!("{revision}:confirm:42"));
        assert!(panel.event("a", &format!("{revision}:delete:99")).is_none());
        assert_eq!(
            panel.event("a", &format!("{revision}:delete:42")),
            Some(Action::Notes(NoteOp::Delete(42)))
        );
        assert!(panel.event("a", &format!("{revision}:delete:42")).is_none());
    }

    #[test]
    fn late_editor_events_cannot_save_another_notes_contents() {
        let mut panel = Panel::default();
        panel.edit(note());
        let stale = panel.generation;
        panel.edit(note());
        panel.event("a", &format!("{stale}:text:wrong"));
        assert!(panel.event("a", &format!("{stale}:save")).is_none());
        assert_eq!(panel.draft.as_ref(), Some(&note()));
        let current = panel.generation;
        panel.event("a", &format!("{current}:text: \n "));
        assert!(panel.event("a", &format!("{current}:save")).is_none());
        panel.event("a", &format!("{current}:text:line 1\nline:2"));
        let mut edited = note();
        edited.text = "line 1\nline:2".into();
        assert_eq!(
            panel.event("a", &format!("{current}:save")),
            Some(Action::Notes(NoteOp::Save(edited.clone())))
        );
        panel.start(&NoteOp::Save(edited));
        assert!(panel.event("a", &format!("{current}:save")).is_none());
    }
}
