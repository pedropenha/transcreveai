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
        action: None,
        meeting_id: None,
    }
}

/// Whether transcribing this history row again still owes the user a note:
/// the speech failed before, so nothing was saved (AC-002-09 for notes).
pub(crate) fn retry_creates_note(mode: &str, status: &str) -> bool {
    mode == HISTORY_MODE && status != SAVED_STATUS
}

/// Save a finished dictation as a note and tell the user how it went.
pub(crate) fn deliver(app: &AppHandle, text: &str) -> Result<()> {
    let saved = crate::meeting::session::open_session_db(app)
        .map_err(|e| anyhow!("{e}"))
        .and_then(|conn| create_note(&conn, text));
    match saved {
        Ok(note) => {
            let event = NotesChangedEvent {
                note_id: note.id.clone(),
            };
            if let Err(e) = app.emit(NOTES_CHANGED_EVENT, event) {
                log::warn!("Failed to emit {NOTES_CHANGED_EVENT}: {e}");
            }
            crate::toast::present_confirmation(app, saved_notice(&note));
            Ok(())
        }
        Err(e) => {
            crate::toast::present_notice(app, failed_notice());
            Err(e)
        }
    }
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
        assert!(notice.action.is_none());
    }
}
