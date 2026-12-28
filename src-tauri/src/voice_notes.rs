//! Voice notes (F007): a dictation that becomes a note instead of being
//! typed.
//!
//! The capture and the pipeline are the ones every dictation uses
//! (`actions.rs`); this module owns what is different: the binding id, saving
//! the text as a new note and telling the user it was saved without taking
//! the focus away from the window they are working in (FR-007-04).

use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter};

use crate::db::notes::{title_from_body, Note, NoteRepository, SqliteNoteRepository};
use crate::toast::ToastNotice;

/// Shortcut id of "Nota por voz" (FR-007-01).
pub(crate) const VOICE_NOTE_BINDING: &str = "voice_note";
/// A note was created outside the Notes page: the page reloads its list.
pub(crate) const NOTES_CHANGED_EVENT: &str = "notes://changed";
/// Error code of a note that could not be saved (dictation history and toast).
pub(crate) const SAVE_FAILED: &str = "note_save_failed";

/// Dictation history: mode of a voice note and status once it was saved.
pub(crate) const HISTORY_MODE: &str = "note";
pub(crate) const SAVED_STATUS: &str = "saved_note";

const SAVED_NOTICE: &str = "note_saved";
/// `toast://show` action of the confirmation (`toastView.ts`).
const OPEN_NOTES_ACTION: &str = "open_notes";
/// `toast://show` action of the failure: tries to save again.
const RETRY_ACTION: &str = "retry_note_save";

/// Notes the database refused, oldest first. Nothing was typed anywhere, so
/// the text waits here for the next chance: the notice's button, the next
/// voice note or the Notes page being opened.
static UNSAVED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn unsaved() -> MutexGuard<'static, Vec<String>> {
    UNSAVED.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, Serialize)]
struct NotesChangedEvent {
    note_id: String,
}

/// Store `text` as a new voice note. The title is its first line (FR-007-05).
fn create_note(conn: &Connection, text: &str) -> Result<Note> {
    let body = text.trim();
    let title = title_from_body(body);
    if title.is_empty() {
        return Err(anyhow!("a voice note needs text"));
    }
    let note = Note {
        title,
        body_md: body.to_string(),
        ..Note::new("voice")
    };
    SqliteNoteRepository::new(conn).create(&note)?;
    Ok(note)
}

/// Save the waiting notes in order. Each one leaves the queue as it is saved,
/// so a failure in the middle neither loses nor repeats any. Returns the last.
fn save_waiting(conn: &Connection, waiting: &mut Vec<String>) -> Result<Option<Note>> {
    let mut last = None;
    while let Some(text) = waiting.first() {
        last = Some(create_note(conn, text)?);
        waiting.remove(0);
    }
    Ok(last)
}

/// The frontend writes the sentences; `message` is the note's title.
fn saved_notice(note: &Note) -> ToastNotice {
    ToastNotice {
        kind: SAVED_NOTICE.to_string(),
        message: note.title.clone(),
        action: Some(OPEN_NOTES_ACTION.into()),
        meeting_id: None,
    }
}

fn failed_notice() -> ToastNotice {
    ToastNotice {
        kind: SAVE_FAILED.to_string(),
        message: SAVE_FAILED.to_string(),
        action: Some(RETRY_ACTION.into()),
        meeting_id: None,
    }
}

/// Whether transcribing this history row again still owes the user a note:
/// the speech failed before, so nothing was saved (AC-002-09 for notes).
pub(crate) fn retry_creates_note(mode: &str, status: &str) -> bool {
    mode == HISTORY_MODE && status != SAVED_STATUS
}

/// Tell the Notes page that a note it did not write is in the list.
pub(crate) fn announce_change(app: &AppHandle, note_id: &str) {
    let event = NotesChangedEvent {
        note_id: note_id.to_string(),
    };
    if let Err(e) = app.emit(NOTES_CHANGED_EVENT, event) {
        log::warn!("Failed to emit {NOTES_CHANGED_EVENT}: {e}");
    }
}

/// Save a finished dictation as a note and tell the user how it went.
pub(crate) fn deliver(app: &AppHandle, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(anyhow!("a voice note needs text"));
    }
    unsaved().push(text.to_string());
    match save_unsaved(app) {
        Ok(Some(note)) => {
            crate::toast::present_confirmation(app, saved_notice(&note));
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(e) => {
            crate::toast::present_notice(app, failed_notice());
            Err(e)
        }
    }
}

/// Save the notes that are still waiting, if any.
pub(crate) fn save_unsaved(app: &AppHandle) -> Result<Option<Note>> {
    let mut waiting = unsaved();
    if waiting.is_empty() {
        return Ok(None);
    }
    let conn = crate::meeting::session::open_session_db(app).map_err(|e| anyhow!("{e}"))?;
    let last = save_waiting(&conn, &mut waiting)?;
    drop(waiting);
    if let Some(note) = &last {
        announce_change(app, &note.id);
    }
    Ok(last)
}

/// "Tentar de novo" in the failure notice. The answer takes the notice's
/// place, whatever else would hold a confirmation back.
pub(crate) fn retry_unsaved(app: &AppHandle) -> Result<()> {
    if let Some(note) = save_unsaved(app)? {
        crate::toast::present_notice(app, saved_notice(&note));
    }
    Ok(())
}

/// The speech of this note is being transcribed again, so its old text must
/// not become a second note.
pub(crate) fn forget_unsaved(text: &str) {
    unsaved().retain(|waiting| waiting != text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        crate::db::configure_connection(&conn).expect("configure");
        crate::db::run_migrations(&mut conn).expect("run migrations");
        conn
    }

    #[test]
    fn dictation_becomes_a_voice_note_titled_by_its_first_line() {
        let conn = setup();
        let note = create_note(&conn, " Comprar café.\nE leite. ").expect("create");

        let saved = SqliteNoteRepository::new(&conn)
            .get(&note.id)
            .expect("get")
            .expect("exists");
        assert_eq!(saved.source, "voice");
        assert_eq!(saved.title, "Comprar café.");
        assert_eq!(saved.body_md, "Comprar café.\nE leite.");
        assert!(!saved.pinned);
    }

    #[test]
    fn speech_without_content_creates_no_note() {
        let conn = setup();
        assert!(create_note(&conn, " \n ").is_err());
        let notes = SqliteNoteRepository::new(&conn);
        assert!(notes.list_app_notes().expect("list").is_empty());
    }

    #[test]
    fn waiting_notes_are_saved_in_order_and_only_once() {
        let conn = setup();
        let mut waiting = vec!["Primeira".to_string(), "Segunda".to_string()];
        let last = save_waiting(&conn, &mut waiting).expect("save");
        assert_eq!(last.expect("a note").title, "Segunda");
        assert!(waiting.is_empty());
        assert!(save_waiting(&conn, &mut waiting).expect("save").is_none());

        let notes = SqliteNoteRepository::new(&conn);
        assert_eq!(notes.list_app_notes().expect("list").len(), 2);
    }

    #[test]
    fn a_refused_note_keeps_waiting() {
        let broken = Connection::open_in_memory().expect("open in-memory db");
        let mut waiting = vec!["Não pode sumir".to_string()];
        assert!(save_waiting(&broken, &mut waiting).is_err());
        assert_eq!(waiting, ["Não pode sumir"]);
    }

    #[test]
    fn retrying_failed_speech_saves_the_note_only_once() {
        assert!(retry_creates_note("note", "failed"));
        assert!(!retry_creates_note("note", "saved_note"));
        assert!(!retry_creates_note("dictation", "failed"));
    }

    #[test]
    fn confirmation_carries_the_title_and_opens_the_notes_page() {
        let note = Note {
            title: "Comprar café.".to_string(),
            ..Note::new("voice")
        };
        let notice = saved_notice(&note);
        assert_eq!(notice.kind, "note_saved");
        assert_eq!(notice.message, "Comprar café.");
        assert_eq!(notice.action, Some("open_notes".into()));
    }

    #[test]
    fn failure_notice_has_a_known_code_and_no_detail() {
        let notice = failed_notice();
        assert_eq!(notice.kind, "note_save_failed");
        assert_eq!(notice.message, "note_save_failed");
        assert_eq!(notice.action, Some("retry_note_save".into()));
    }
}
