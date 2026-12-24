//! Messages the owner wrote for later. They stay in the encrypted archive and
//! are claimed before they go out, so an interrupted send is never repeated.
use super::{Archive, Result};
use crate::model::{Scheduled, ScheduledState};
use rusqlite::{OptionalExtension, params};

const WAITING: i64 = 0;
const SENT: i64 = 1;
const MISSED: i64 = 2;
const REFUSED: i64 = 3;
/// How many finished ones the list keeps.
const FINISHED: i64 = 50;

impl Archive {
    /// What is waiting, the soonest first, then what is over, the latest first.
    pub fn scheduled(&self) -> Result<Vec<Scheduled>> {
        self.connection
            .prepare_cached(
                "SELECT s.id, s.chat, s.body, s.mentions, s.due, s.state, s.message,
                    (SELECT m.status FROM messages m WHERE m.id = s.message AND m.from_me LIMIT 1)
                 FROM scheduled s
                 ORDER BY s.state != 0, CASE WHEN s.state = 0 THEN s.due ELSE -s.due END, s.id",
            )?
            .query_map([], |row| {
                let message: Option<String> = row.get(6)?;
                Ok(Scheduled {
                    id: Some(row.get(0)?),
                    chat: row.get(1)?,
                    text: row.get(2)?,
                    mentions: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(),
                    due: row.get(4)?,
                    state: match row.get::<_, i64>(5)? {
                        WAITING => ScheduledState::Waiting,
                        SENT => ScheduledState::Sent(
                            row.get::<_, Option<i64>>(7)?.map(super::status_from_rank),
                        ),
                        MISSED => ScheduledState::Missed,
                        _ => ScheduledState::Refused,
                    },
                    message,
                })
            })?
            .collect()
    }

    /// Adds one, or changes one that has not gone out. Returns whether it did.
    pub fn save_scheduled(&self, item: &Scheduled) -> Result<bool> {
        let mentions = serde_json::to_string(&item.mentions).unwrap_or_default();
        let changed = match item.id {
            None => self.connection.execute(
                "INSERT INTO scheduled (chat, body, mentions, due) VALUES (?1, ?2, ?3, ?4)",
                params![item.chat, item.text, mentions, item.due],
            )?,
            Some(id) => self.connection.execute(
                "UPDATE scheduled SET body = ?2, mentions = ?3, due = ?4, state = 0
                 WHERE id = ?1 AND state != 1",
                params![id, item.text, mentions, item.due],
            )?,
        };
        Ok(changed > 0)
    }

    pub fn delete_scheduled(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM scheduled WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The next one due, if any.
    pub fn next_scheduled(&self, now: i64) -> Result<Option<Scheduled>> {
        self.connection
            .prepare_cached(
                "SELECT id, chat, body, mentions, due FROM scheduled
                 WHERE state = 0 AND due <= ?1 ORDER BY due, id LIMIT 1",
            )?
            .query_row([now], |row| {
                Ok(Scheduled {
                    id: Some(row.get(0)?),
                    chat: row.get(1)?,
                    text: row.get(2)?,
                    mentions: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(),
                    due: row.get(4)?,
                    state: ScheduledState::Waiting,
                    message: None,
                })
            })
            .optional()
    }

    /// Takes one out of the waiting ones. Only the caller that gets `true` may
    /// act on it.
    pub fn finish_scheduled(&self, id: i64, state: &ScheduledState) -> Result<bool> {
        let state = match state {
            ScheduledState::Waiting => WAITING,
            ScheduledState::Sent(_) => SENT,
            ScheduledState::Missed => MISSED,
            ScheduledState::Refused => REFUSED,
        };
        let taken = self.connection.execute(
            "UPDATE scheduled SET state = ?2 WHERE id = ?1 AND state = 0",
            params![id, state],
        )? > 0;
        self.connection.execute(
            "DELETE FROM scheduled WHERE state != 0 AND id NOT IN
                (SELECT id FROM scheduled WHERE state != 0 ORDER BY due DESC, id DESC LIMIT ?1)",
            [FINISHED],
        )?;
        Ok(taken)
    }

    /// Ties one that went out to the message in its chat.
    pub fn link_scheduled(&self, id: i64, message: &str) -> Result<()> {
        self.connection.execute(
            "UPDATE scheduled SET message = ?2 WHERE id = ?1",
            params![id, message],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Delivery;

    fn item(chat: &str, text: &str, due: i64) -> Scheduled {
        Scheduled {
            id: None,
            chat: chat.into(),
            text: text.into(),
            mentions: Vec::new(),
            due,
            state: ScheduledState::Waiting,
            message: None,
        }
    }

    #[test]
    fn a_scheduled_message_is_taken_once_and_then_cannot_change() {
        let db = Archive::in_memory().unwrap();
        db.save_scheduled(&item("a", "Later", 200)).unwrap();
        db.save_scheduled(&item("a", "Sooner", 100)).unwrap();
        assert!(db.next_scheduled(99).unwrap().is_none());
        let mut next = db.next_scheduled(300).unwrap().unwrap();
        assert_eq!(next.text, "Sooner");
        next.text = "Changed".into();
        next.due = 150;
        assert!(db.save_scheduled(&next).unwrap());
        let id = next.id.unwrap();
        assert!(
            db.finish_scheduled(id, &ScheduledState::Sent(None))
                .unwrap()
        );
        assert!(
            !db.finish_scheduled(id, &ScheduledState::Sent(None))
                .unwrap()
        );
        assert!(!db.save_scheduled(&next).unwrap(), "it already went out");
        assert_eq!(db.next_scheduled(300).unwrap().unwrap().text, "Later");

        let mut sent = super::super::tests::message("a", "m1", 150, true);
        sent.status = Delivery::Read;
        db.insert_message(&sent, None).unwrap();
        db.link_scheduled(id, "m1").unwrap();
        let all = db.scheduled().unwrap();
        assert_eq!(all[0].text, "Later");
        assert_eq!(all[1].text, "Changed");
        assert_eq!(all[1].state, ScheduledState::Sent(Some(Delivery::Read)));
        db.delete_scheduled(id).unwrap();
        assert_eq!(db.scheduled().unwrap().len(), 1);
        db.clear().unwrap();
        assert!(db.scheduled().unwrap().is_empty());
    }

    #[test]
    fn a_missed_one_can_be_given_another_time_and_follows_its_contact() {
        let db = Archive::in_memory().unwrap();
        db.save_scheduled(&item("1@lid", "Hi", 10)).unwrap();
        let mut missed = db.next_scheduled(20).unwrap().unwrap();
        db.finish_scheduled(missed.id.unwrap(), &ScheduledState::Missed)
            .unwrap();
        assert_eq!(db.scheduled().unwrap()[0].state, ScheduledState::Missed);
        missed.due = 50;
        assert!(db.save_scheduled(&missed).unwrap());
        db.put_lid("1", "2").unwrap();
        assert_eq!(
            db.next_scheduled(50).unwrap().unwrap().chat,
            "2@s.whatsapp.net"
        );
    }
}
