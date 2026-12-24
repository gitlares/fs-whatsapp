//! Sends the owner's scheduled messages at their time. It runs on the
//! worker's tick and needs the connection the account already has.
use super::Worker;
use crate::backend::Event;
use crate::model::{Scheduled, ScheduledOp, ScheduledState};

/// How late one may go out. After that its words may no longer fit the moment,
/// so it stays unsent and the owner decides.
pub(super) const GRACE: i64 = 10 * 60;

impl Worker {
    pub(super) fn scheduled(&mut self, op: ScheduledOp) {
        if !self.privacy_ready {
            return;
        }
        let result = match op {
            ScheduledOp::List => Ok(true),
            ScheduledOp::Save(mut item) => {
                item.chat = self.canonical_str(&item.chat);
                self.archive.save_scheduled(&item)
            }
            ScheduledOp::Delete(id) => self.archive.delete_scheduled(id).map(|()| true),
        };
        match result {
            Ok(true) => {}
            Ok(false) => self.emit(Event::Error(
                crate::i18n::gettext(self.locale, "That message was already sent").into_owned(),
            )),
            Err(error) => self.emit(Event::Error(error.to_string())),
        }
        self.emit_scheduled(Vec::new());
        self.pump_scheduled();
    }

    fn emit_scheduled(&self, unsent: Vec<String>) {
        match self.archive.scheduled() {
            Ok(items) => self.emit(Event::Scheduled { items, unsent }),
            Err(error) => log::warn!("scheduled messages not read: {error}"),
        }
    }

    pub(super) fn pump_scheduled(&mut self) {
        let online = self.connected_client().is_some();
        let (due, unsent) = self.take_scheduled(crate::util::now(), online);
        if due.is_empty() && unsent.is_empty() {
            return;
        }
        for item in due {
            let id = item.id.unwrap_or_default();
            let sent = self.send_text(item.chat, item.text, None, item.mentions, None);
            if let Some(message) = sent
                && let Err(error) = self.archive.link_scheduled(id, &message)
            {
                log::warn!("scheduled message not linked: {error}");
            }
        }
        self.emit_scheduled(unsent);
    }

    /// Claims what must go out now, and the chats of what will not. Offline,
    /// one within its grace keeps waiting.
    fn take_scheduled(&mut self, now: i64, online: bool) -> (Vec<Scheduled>, Vec<String>) {
        let (mut due, mut unsent) = (Vec::new(), Vec::new());
        if !self.privacy_ready {
            return (due, unsent);
        }
        while let Ok(Some(item)) = self.archive.next_scheduled(now) {
            let state = if now - item.due > GRACE {
                ScheduledState::Missed
            } else if !online {
                break;
            } else if !self.destination_writable(&item.chat) {
                ScheduledState::Refused
            } else {
                ScheduledState::Sent(None)
            };
            match self
                .archive
                .finish_scheduled(item.id.unwrap_or_default(), &state)
            {
                Ok(true) if matches!(state, ScheduledState::Sent(_)) => due.push(item),
                Ok(true) => unsent.push(item.chat),
                // Without the claim on disk nothing may go out.
                Ok(false) | Err(_) => break,
            }
        }
        (due, unsent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(chat: &str, due: i64) -> Scheduled {
        Scheduled {
            id: None,
            chat: chat.into(),
            text: "Hello".into(),
            mentions: Vec::new(),
            due,
            state: ScheduledState::Waiting,
            message: None,
        }
    }

    #[test]
    fn due_messages_are_claimed_once_wait_offline_and_never_go_out_late() {
        let (mut worker, _events, _inbox, _wa) = super::super::receipt_tests::worker();
        worker.privacy_ready = true;
        let ana = "15550100001@s.whatsapp.net";
        let now = 1_000_000;
        worker.archive.save_scheduled(&item(ana, now)).unwrap();
        worker.archive.save_scheduled(&item(ana, now + 60)).unwrap();
        assert_eq!(worker.take_scheduled(now - 1, true), (vec![], vec![]));
        assert_eq!(worker.take_scheduled(now + 30, false), (vec![], vec![]));
        let (due, unsent) = worker.take_scheduled(now + 30, true);
        assert_eq!((due.len(), unsent.len()), (1, 0));
        assert_eq!(worker.take_scheduled(now + 31, true), (vec![], vec![]));
        // The Mac slept through the second one.
        let (due, unsent) = worker.take_scheduled(now + 61 + GRACE, true);
        assert!(due.is_empty());
        assert_eq!(unsent, [ana]);
        // A list cannot be written to.
        worker
            .archive
            .save_scheduled(&item("1@broadcast", now))
            .unwrap();
        let (due, unsent) = worker.take_scheduled(now, true);
        assert!(due.is_empty());
        assert_eq!(unsent, ["1@broadcast"]);
        let states: Vec<_> = worker.archive.scheduled().unwrap();
        assert!(states.iter().any(|i| i.state == ScheduledState::Refused));
        assert!(states.iter().any(|i| i.state == ScheduledState::Missed));
    }
}
