//! Private snapshots live in the account archive, independent of messages and media cache.
use super::{Archive, Result};
use crate::model::{NOTE_PAGE, Note, NoteOp};
use rusqlite::params;

impl Archive {
    pub(crate) fn notes(&self, chat: &str, op: NoteOp) -> Result<Vec<Note>> {
        let (query, offset) = match op {
            NoteOp::List(query, offset) => (crate::util::search_key(query.trim()), offset),
            NoteOp::Save(note) => {
                if note.text.trim().is_empty() {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                if let Some(id) = note.id {
                    if self.connection.execute(
                        "UPDATE local_notes SET body=?1 WHERE chat=?2 AND id=?3",
                        params![note.text.trim(), chat, id],
                    )? == 0
                    {
                        return Err(rusqlite::Error::QueryReturnedNoRows);
                    }
                } else {
                    self.connection.execute("INSERT INTO local_notes(chat,sender,sent,snapshot,body) VALUES(?1,?2,?3,?4,?5)",
                        params![chat,note.sender,note.sent,note.snapshot,note.text.trim()])?;
                }
                (String::new(), 0)
            }
            NoteOp::Delete(id) => {
                self.connection.execute(
                    "DELETE FROM local_notes WHERE chat=?1 AND id=?2",
                    params![chat, id],
                )?;
                (String::new(), 0)
            }
        };
        self.connection.prepare_cached("SELECT id,sender,sent,snapshot,body FROM local_notes
            WHERE chat=?1 AND (?2='' OR instr(search_key(body),?2)>0 OR instr(search_key(snapshot),?2)>0 OR instr(search_key(sender),?2)>0)
            ORDER BY id DESC LIMIT ?3 OFFSET ?4")?.query_map(params![chat,query,(NOTE_PAGE+1) as i64,offset as i64],|row| Ok(Note {
                id: Some(row.get(0)?), sender:row.get(1)?, sent:row.get(2)?, snapshot:row.get(3)?, text:row.get(4)?
            }))?.collect()
    }
}

#[test]
fn local_notes_survive_deletion_and_preserve_the_original() {
    let db = Archive::in_memory().unwrap();
    let mut message = super::tests::message("chat", "a", 42, false);
    message.content = crate::model::Content::text("Línea 1\nSegunda línea");
    db.insert_message(&message, None).unwrap();
    let mut note = Note::from_message(&message, "Ana".into());
    note.text = "Revisar mañana".into();
    let mut saved = db.notes("chat", NoteOp::Save(note)).unwrap().remove(0);
    assert!(db.delete_message("chat", "a").unwrap());
    let find = |chat: &str, q: &str| db.notes(chat, NoteOp::List(q.into(), 0)).unwrap();
    assert!(find("other", "").is_empty());
    assert_eq!(find("chat", "MANANA"), vec![saved.clone()]);
    saved.text = "Listo".into();
    saved.snapshot.clear();
    db.notes("chat", NoteOp::Save(saved.clone())).unwrap();
    let found = find("chat", "segunda linea");
    assert_eq!(found[0].snapshot, "Línea 1\nSegunda línea");
    assert_eq!(found[0].text, "Listo");
    let id = saved.id.unwrap();
    db.notes("other", NoteOp::Delete(id)).unwrap();
    assert_eq!(find("chat", "ana").len(), 1);
    assert!(db.notes("chat", NoteOp::Delete(id)).unwrap().is_empty());
}

#[test]
fn local_notes_follow_the_contact_and_page_within_one_account() {
    let db = Archive::in_memory().unwrap();
    let message = super::tests::message("1@lid", "a", 42, false);
    for i in 0..NOTE_PAGE + 3 {
        let mut note = Note::from_message(&message, "Ada".into());
        note.text = format!("Note {i}");
        db.notes("1@lid", NoteOp::Save(note)).unwrap();
    }
    db.put_lid("1", "2").unwrap();
    let page = |db: &Archive, offset| {
        db.notes("2@s.whatsapp.net", NoteOp::List(String::new(), offset))
            .unwrap()
    };
    assert_eq!(page(&db, 0).len(), NOTE_PAGE + 1);
    assert_eq!(page(&db, NOTE_PAGE).len(), 3);
    assert!(page(&Archive::in_memory().unwrap(), 0).is_empty());
    db.clear().unwrap();
    assert!(page(&db, 0).is_empty());
}
