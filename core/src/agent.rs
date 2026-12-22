//! Typed, receipt-free requests on the owning account's archive worker.
use crate::{
    archive::Archive,
    backend::Waker,
    model::{Content, Message, Note, NoteOp},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
};

pub enum Query {
    Messages {
        chats: Vec<String>,
        needle: String,
        before: Option<i64>,
        limit: usize,
    },
    /// One message by its id.
    Message(String),
    Notes(String, usize),
    Save(String, String),
    Label(String, bool),
    CreateLabel {
        name: String,
        color: String,
        assign: bool,
    },
    Media(String),
}

pub struct Row {
    pub chat: String,
    pub id: String,
    pub time: i64,
    pub own: bool,
    pub sender: String,
    pub sender_name: Option<String>,
    pub text: String,
    pub attachment: bool,
    pub audio: bool,
    /// Only for a message asked for by id.
    pub since: Option<Since>,
}
/// What the chat has seen after a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Since {
    /// Messages from others. With the unread count it tells whether this one
    /// was read.
    pub incoming: u32,
    /// Whether the owner wrote, from any device.
    pub wrote: bool,
}
impl From<Message> for Row {
    fn from(m: Message) -> Self {
        Self {
            chat: m.chat,
            id: m.id,
            time: m.timestamp,
            own: m.from_me,
            sender: m.sender,
            sender_name: m.sender_name,
            text: m.content.full_summary().chars().take(4096).collect(),
            attachment: m.content.media().is_some(),
            audio: matches!(m.content, Content::Audio { .. }),
            since: None,
        }
    }
}
pub enum Output {
    Messages(Vec<Row>),
    Notes(Vec<Note>),
    Saved,
    CreatedLabel(String),
    File(PathBuf, bool),
}
pub struct Job {
    pub chat: String,
    pub query: Query,
    pub cancelled: Arc<AtomicBool>,
    pub answer: SyncSender<Option<Output>>,
    pub wake: Waker,
}
impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AgentJob")
    }
}
impl Job {
    pub fn run(self, db: &Archive, ready: bool) -> Option<String> {
        let result = if ready && !self.cancelled.load(Ordering::Acquire) {
            self.execute(db)
        } else {
            None
        };
        let refresh =
            matches!(self.query, Query::Label(..) | Query::CreateLabel { .. }) && result.is_some();
        let _ = self.answer.try_send(result);
        self.wake.wake();
        refresh.then_some(self.chat)
    }
    fn execute(&self, db: &Archive) -> Option<Output> {
        let chat = &self.chat;
        if db.chat(chat).ok()??.locked {
            return None;
        }
        Some(match &self.query {
            Query::Messages {
                chats,
                needle,
                before,
                limit,
            } => Output::Messages(
                db.agent_messages(chats, needle, *before, *limit)
                    .ok()?
                    .into_iter()
                    .map(Row::from)
                    .collect(),
            ),
            Query::Message(id) => {
                let mut row = Row::from(db.message(chat, id).ok()??);
                row.since = Some(db.since(chat, row.time).ok()?);
                Output::Messages(vec![row])
            }
            Query::Notes(q, off) => {
                Output::Notes(db.notes(chat, NoteOp::List(q.clone(), *off)).ok()?)
            }
            Query::Save(id, text) => {
                let m = db.message(chat, id).ok()??;
                let mut note = Note::from_message(
                    &m,
                    m.sender_name.clone().unwrap_or_else(|| {
                        if m.from_me {
                            "You".into()
                        } else {
                            m.sender.clone()
                        }
                    }),
                );
                note.text = text.clone();
                if self.cancelled.load(Ordering::Acquire) {
                    return None;
                }
                db.notes(chat, NoteOp::Save(note)).ok()?;
                Output::Saved
            }
            Query::CreateLabel {
                name,
                color,
                assign,
            } => {
                if self.cancelled.load(Ordering::Acquire)
                    || db
                        .labels()
                        .ok()?
                        .iter()
                        .any(|l| l.name.to_lowercase() == name.to_lowercase())
                {
                    return None;
                }
                let label = db
                    .create_agent_label(name, color, assign.then_some(chat.as_str()))
                    .ok()??;
                Output::CreatedLabel(label.id)
            }
            Query::Label(id, set) => {
                let mut labels = db.chat_labels(chat).ok()?;
                if !db.labels().ok()?.iter().any(|l| l.id == *id) {
                    return None;
                }
                labels.retain(|i| i != id);
                if *set {
                    labels.push(id.clone())
                }
                if self.cancelled.load(Ordering::Acquire) {
                    return None;
                }
                db.set_chat_labels(chat, &labels).ok()?;
                Output::Saved
            }
            Query::Media(id) => {
                let m = db.message(chat, id).ok()??;
                // PhoneOnly (including view-once) has no Media. A file extension
                // indicates encoding, never whether the message is restricted.
                let path = m.content.media()?.path.clone()?;
                Output::File(path, matches!(m.content, Content::Audio { .. }))
            }
        })
    }
}
