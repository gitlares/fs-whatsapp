//! Account-scoped data and edits for the label manager and chat menu.
//! Translation, focus and dialog state stay in the window host.
use crate::{
    archive::LABEL_LIMIT,
    backend::Command,
    domain::AccountCore,
    model::{AccountId, Chat, ChatId, Label},
};

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Row<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub color_hex: &'a str,
    pub chats: usize,
}

/// Borrow the strings only for the duration of a refresh. No chat data crosses
/// the UI boundary, only the counts in the account's label order.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Snapshot<'a> {
    pub account: &'a AccountId,
    pub rows: Vec<Row<'a>>,
    pub full: bool,
}

pub fn snapshot(core: &AccountCore) -> Snapshot<'_> {
    Snapshot {
        account: &core.id,
        rows: rows(&core.labels, &core.chats),
        full: core.labels.len() >= LABEL_LIMIT,
    }
}

/// Counts for the sidebar chips. A manual unread dot without new messages
/// does not increment these counters. The manager still counts all chats.
pub fn unread_rows(core: &AccountCore) -> Vec<Row<'_>> {
    rows(
        &core.labels,
        core.chats
            .iter()
            .filter(|chat| !chat.archived && !chat.locked && chat.unread > 0),
    )
}

fn rows<'a, 'b>(labels: &'a [Label], chats: impl IntoIterator<Item = &'b Chat>) -> Vec<Row<'a>> {
    let mut rows: Vec<_> = labels
        .iter()
        .map(|label| Row {
            id: &label.id,
            name: &label.name,
            color_hex: &label.color_hex,
            chats: 0,
        })
        .collect();
    // Most chats have no label. Count each chat once even if a stale fixture
    // contains duplicate assignments. The manager includes archived chats too.
    if !rows.is_empty() {
        for chat in chats {
            for (index, id) in chat.labels.iter().enumerate() {
                if !chat.labels[..index].contains(id)
                    && let Some(row) = rows.iter_mut().find(|row| row.id == id)
                {
                    row.chats += 1;
                }
            }
        }
    }
    rows
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Assign {
        chat: ChatId,
        labels: Vec<String>,
    },
    Create {
        name: String,
        color_hex: String,
    },
    Update {
        id: String,
        name: String,
        color_hex: String,
    },
    Delete(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    ChangedAccount,
    Empty,
    Full,
    Taken(String),
}

fn checked_name(labels: &[Label], name: &str, except: Option<&str>) -> Result<String, Refusal> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Refusal::Empty);
    }
    if except.is_none() && labels.len() >= LABEL_LIMIT {
        return Err(Refusal::Full);
    }
    let key = name.to_lowercase();
    if labels
        .iter()
        .any(|label| Some(label.id.as_str()) != except && label.name.to_lowercase() == key)
    {
        return Err(Refusal::Taken(name.to_owned()));
    }
    Ok(name.to_owned())
}

/// Queue a local change on the same worker as the archive. The resulting
/// Labels or ChatUpdated event remains the source of truth for the next snapshot.
pub fn dispatch(core: &AccountCore, account: &AccountId, action: Action) -> Result<(), Refusal> {
    if account != &core.id {
        return Err(Refusal::ChangedAccount);
    }
    let command = match action {
        Action::Assign { chat, labels } => Command::SetChatLabels { chat, labels },
        Action::Create { name, color_hex } => Command::CreateLabel {
            name: checked_name(&core.labels, &name, None)?,
            color_hex,
        },
        Action::Update {
            id,
            name,
            color_hex,
        } => Command::UpdateLabel {
            name: checked_name(&core.labels, &name, Some(&id))?,
            id,
            color_hex,
        },
        Action::Delete(id) => Command::DeleteLabel(id),
    };
    core.backend.send(command);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manager_counts_chats_once_in_label_order() {
        let labels = ["b", "a", "unused"].map(|id| Label {
            id: id.into(),
            ..Label::default()
        });
        let mut first = Chat::new("1".into(), "First".into());
        first.labels = ["a", "b", "a", "gone"].map(String::from).into();
        let mut second = Chat::new("2".into(), "Second".into());
        second.archived = true;
        second.labels = vec!["a".into()];
        let rows = rows(&labels, &[first, second]);
        assert_eq!(
            rows.iter().map(|r| (r.id, r.chats)).collect::<Vec<_>>(),
            [("b", 1), ("a", 2), ("unused", 0)]
        );
    }

    #[test]
    fn names_are_trimmed_and_editing_at_capacity_is_allowed() {
        let labels: Vec<_> = (0..LABEL_LIMIT)
            .map(|i| Label {
                id: i.to_string(),
                name: format!("Task {i}"),
                ..Label::default()
            })
            .collect();
        assert_eq!(checked_name(&labels, " ", None), Err(Refusal::Empty));
        assert_eq!(checked_name(&labels, "New", None), Err(Refusal::Full));
        assert_eq!(
            checked_name(&labels, " TASK 0 ", Some("0")),
            Ok("TASK 0".into())
        );
        assert_eq!(
            checked_name(&labels, " task 1 ", Some("0")),
            Err(Refusal::Taken("task 1".into()))
        );
    }
}
