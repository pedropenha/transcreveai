//! Notes page commands (F007). Notes typed inside a meeting belong to the
//! meeting page: every command here treats them as missing.
//!
//! The commands are `async` so a search over thousands of notes never runs on
//! the main thread.

use chrono::Utc;
use rusqlite::Connection;
use serde::Serialize;
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use super::{CommandError, CommandErrorCode, CommandResult};
use crate::db::notes::{
    title_from_body, Note, NoteDetail, NoteRepository, NoteSummary, SqliteNoteRepository,
};
use crate::managers::audio::AudioRecordingManager;
use crate::meeting::session::open_session_db;
use crate::voice_notes::VOICE_NOTE_BINDING;

/// Longest text a note accepts, in bytes. Far above any typed or dictated
/// note; it stops a runaway paste from freezing the list and the search.
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

fn not_found() -> CommandError {
    CommandError::new(CommandErrorCode::NotFound, "Note not found")
}

fn load_error(e: anyhow::Error) -> CommandError {
    CommandError::logged(CommandErrorCode::Internal, "Failed to load the notes", e)
}

fn save_error(e: anyhow::Error) -> CommandError {
    CommandError::logged(CommandErrorCode::Internal, "Failed to save the note", e)
}

fn validate_body(body: &str) -> CommandResult<()> {
    if body.len() > MAX_BODY_BYTES {
        return Err(CommandError::new(
            CommandErrorCode::InvalidInput,
            "The note is too long",
        ));
    }
    Ok(())
}

fn load(conn: &Connection, id: &str) -> CommandResult<Note> {
    SqliteNoteRepository::new(conn)
        .get_app_note(id)
        .map_err(load_error)?
        .ok_or_else(not_found)
}

fn list(conn: &Connection, query: &str) -> CommandResult<Vec<NoteSummary>> {
    SqliteNoteRepository::new(conn)
        .search_app_notes(query)
        .map_err(load_error)
}

/// A note only exists once it has text: the page keeps a blank one to itself.
fn create(conn: &Connection, body: String) -> CommandResult<NoteSummary> {
    validate_body(&body)?;
    let title = title_from_body(&body);
    if title.is_empty() {
        return Err(CommandError::new(
            CommandErrorCode::InvalidInput,
            "The note is empty",
        ));
    }
    let note = Note {
        title,
        body_md: body,
        ..Note::new("scratchpad")
    };
    SqliteNoteRepository::new(conn)
        .create(&note)
        .map_err(save_error)?;
    Ok(NoteSummary::from(&note))
}

fn save(conn: &Connection, id: &str, body: &str) -> CommandResult<NoteSummary> {
    validate_body(body)?;
    let note = load(conn, id)?;
    // Leaving a note without changing it is not an edition.
    if note.body_md != body {
        SqliteNoteRepository::new(conn)
            .save_body(id, body)
            .map_err(save_error)?;
    }
    Ok(NoteSummary::from(&load(conn, id)?))
}

fn set_pinned(conn: &Connection, id: &str, pinned: bool) -> CommandResult<NoteSummary> {
    load(conn, id)?;
    SqliteNoteRepository::new(conn)
        .set_pinned(id, pinned)
        .map_err(save_error)?;
    Ok(NoteSummary::from(&load(conn, id)?))
}

fn delete(conn: &Connection, id: &str) -> CommandResult<NoteDetail> {
    let note = load(conn, id)?;
    SqliteNoteRepository::new(conn).delete(id).map_err(|e| {
        CommandError::logged(CommandErrorCode::Internal, "Failed to delete the note", e)
    })?;
    Ok(NoteDetail::from(note))
}

fn restore(conn: &Connection, note: NoteDetail) -> CommandResult<NoteSummary> {
    validate_body(&note.body)?;
    let now = Utc::now().timestamp();
    let is_valid = Uuid::parse_str(&note.id).is_ok()
        && matches!(note.source.as_str(), "scratchpad" | "voice")
        && (0..=now).contains(&note.created_at)
        && (note.created_at..=now).contains(&note.updated_at);
    if !is_valid {
        return Err(CommandError::new(
            CommandErrorCode::InvalidInput,
            "The deleted note can't be restored",
        ));
    }
    let restored = Note {
        id: note.id,
        title: title_from_body(&note.body),
        body_md: note.body,
        source: note.source,
        meeting_id: None,
        pinned: note.pinned,
        created_at: note.created_at,
        updated_at: note.updated_at,
        exported_path: None,
    };
    SqliteNoteRepository::new(conn)
        .create(&restored)
        .map_err(save_error)?;
    Ok(NoteSummary::from(&restored))
}

/// Whether the page's microphone may press the voice note shortcut: never
/// over another capture, whose text would then change destination.
fn can_toggle_voice_note(active_binding: Option<&str>) -> bool {
    active_binding.is_none_or(|binding| binding == VOICE_NOTE_BINDING)
}

/// What the page's microphone shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NoteDictationStatus {
    Idle,
    Recording,
    Processing,
}

fn dictation_status(active_binding: Option<&str>, is_recording: bool) -> NoteDictationStatus {
    match (active_binding, is_recording) {
        (Some(VOICE_NOTE_BINDING), true) => NoteDictationStatus::Recording,
        (Some(VOICE_NOTE_BINDING), false) => NoteDictationStatus::Processing,
        _ => NoteDictationStatus::Idle,
    }
}

fn active_binding(app: &AppHandle) -> Option<String> {
    app.try_state::<crate::TranscriptionCoordinator>()
        .and_then(|coordinator| coordinator.active_session())
        .map(|session| session.binding_id)
}

/// Notes by creation date, newest first; `query` filters by title and text.
#[tauri::command]
#[specta::specta]
pub async fn notes_list(app: AppHandle, query: String) -> CommandResult<Vec<NoteSummary>> {
    // A voice note the database refused gets another chance before the list.
    if let Err(e) = crate::voice_notes::save_unsaved(&app) {
        log::warn!("Voice notes still waiting to be saved: {e}");
    }
    list(&open_session_db(&app)?, &query)
}

#[tauri::command]
#[specta::specta]
pub async fn note_get(app: AppHandle, id: String) -> CommandResult<NoteDetail> {
    load(&open_session_db(&app)?, &id).map(NoteDetail::from)
}

/// First text of a typed note.
#[tauri::command]
#[specta::specta]
pub async fn note_create(app: AppHandle, body: String) -> CommandResult<NoteSummary> {
    create(&open_session_db(&app)?, body)
}

/// Autosave (FR-007-07).
#[tauri::command]
#[specta::specta]
pub async fn note_save(app: AppHandle, id: String, body: String) -> CommandResult<NoteSummary> {
    save(&open_session_db(&app)?, &id, &body)
}

#[tauri::command]
#[specta::specta]
pub async fn note_set_pinned(
    app: AppHandle,
    id: String,
    pinned: bool,
) -> CommandResult<NoteSummary> {
    set_pinned(&open_session_db(&app)?, &id, pinned)
}

/// Deletes the note and returns it, so the page can offer "undo".
#[tauri::command]
#[specta::specta]
pub async fn note_delete(app: AppHandle, id: String) -> CommandResult<NoteDetail> {
    delete(&open_session_db(&app)?, &id)
}

/// "Undo" of a deletion: same text, dates and pin (AC-007-06).
#[tauri::command]
#[specta::specta]
pub async fn note_restore(app: AppHandle, note: NoteDetail) -> CommandResult<NoteSummary> {
    let restored = restore(&open_session_db(&app)?, note)?;
    crate::voice_notes::announce_change(&app, &restored.id);
    Ok(restored)
}

/// The page's microphone button (FR-007-12): same edge as the "voice note"
/// shortcut, so the first click starts and the second one saves.
#[tauri::command]
#[specta::specta]
pub fn note_toggle_dictation(app: AppHandle) -> CommandResult<()> {
    if !can_toggle_voice_note(active_binding(&app).as_deref()) {
        return Err(CommandError::new(
            CommandErrorCode::Busy,
            "Another dictation is in progress",
        ));
    }
    crate::signal_handle::send_transcription_input(&app, VOICE_NOTE_BINDING, "NotesPage");
    Ok(())
}

/// State of the page's microphone when the page opens in the middle of a voice
/// note; later changes arrive as `session://state`.
#[tauri::command]
#[specta::specta]
pub fn note_dictation_status(app: AppHandle) -> CommandResult<NoteDictationStatus> {
    let is_recording = app
        .try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|audio| audio.is_recording());
    Ok(dictation_status(
        active_binding(&app).as_deref(),
        is_recording,
    ))
}

/// "Tentar de novo" in the notice of a voice note that was not saved.
#[tauri::command]
#[specta::specta]
pub async fn note_retry_unsaved(app: AppHandle) -> CommandResult<()> {
    crate::voice_notes::retry_unsaved(&app).map_err(save_error)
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

    fn code<T: std::fmt::Debug>(result: CommandResult<T>) -> CommandErrorCode {
        result.expect_err("must fail").code
    }

    #[test]
    fn create_save_and_reopen_a_note() {
        let conn = setup();
        let created = create(&conn, "Ideias\numa".to_string()).expect("create");
        assert_eq!(created.title, "Ideias");
        assert_eq!(created.preview, "uma");

        let saved = save(&conn, &created.id, "Planos\nduas").expect("save");
        assert_eq!(saved.title, "Planos");
        assert_eq!(saved.created_at, created.created_at);

        let opened = NoteDetail::from(load(&conn, &created.id).expect("load"));
        assert_eq!(opened.body, "Planos\nduas");
        assert_eq!(opened.source, "scratchpad");
    }

    #[test]
    fn blank_or_oversized_text_is_refused() {
        let conn = setup();
        assert_eq!(
            code(create(&conn, " \n ".to_string())),
            CommandErrorCode::InvalidInput
        );
        let huge = "a".repeat(MAX_BODY_BYTES + 1);
        assert_eq!(code(create(&conn, huge)), CommandErrorCode::InvalidInput);
        assert!(list(&conn, "").expect("list").is_empty());
    }

    #[test]
    fn saving_the_same_text_is_not_an_edition() {
        let conn = setup();
        let note = Note {
            title: "Antiga".to_string(),
            body_md: "Antiga".to_string(),
            created_at: 1_000,
            updated_at: 1_000,
            ..Note::new("voice")
        };
        SqliteNoteRepository::new(&conn)
            .create(&note)
            .expect("create");

        assert_eq!(
            save(&conn, &note.id, "Antiga").expect("save").updated_at,
            1_000
        );
        assert!(
            save(&conn, &note.id, "Antiga e nova")
                .expect("save")
                .updated_at
                > 1_000
        );
    }

    #[test]
    fn undo_brings_back_text_dates_and_pin() {
        let conn = setup();
        let note = Note {
            title: "Fixada".to_string(),
            body_md: "Fixada\ntexto".to_string(),
            pinned: true,
            created_at: 1_000,
            updated_at: 2_000,
            ..Note::new("voice")
        };
        SqliteNoteRepository::new(&conn)
            .create(&note)
            .expect("create");

        let deleted = delete(&conn, &note.id).expect("delete");
        assert!(list(&conn, "").expect("list").is_empty());

        restore(&conn, deleted.clone()).expect("restore");
        let back = NoteDetail::from(load(&conn, &note.id).expect("load"));
        assert_eq!(back, deleted);
        assert!(back.pinned);
        assert_eq!((back.created_at, back.updated_at), (1_000, 2_000));
    }

    #[test]
    fn restore_refuses_what_a_deletion_never_returns() {
        let conn = setup();
        let valid = NoteDetail {
            id: Uuid::new_v4().to_string(),
            body: "texto".to_string(),
            source: "voice".to_string(),
            pinned: false,
            created_at: 1_000,
            updated_at: 1_000,
        };
        let invalid = [
            NoteDetail {
                id: "../x".to_string(),
                ..valid.clone()
            },
            NoteDetail {
                source: "meeting".to_string(),
                ..valid.clone()
            },
            NoteDetail {
                updated_at: 999,
                ..valid.clone()
            },
            NoteDetail {
                updated_at: i64::MAX,
                ..valid.clone()
            },
        ];
        for note in invalid {
            assert_eq!(code(restore(&conn, note)), CommandErrorCode::InvalidInput);
        }
        restore(&conn, valid).expect("a real deletion restores");
    }

    #[test]
    fn missing_notes_report_not_found() {
        let conn = setup();
        assert_eq!(code(load(&conn, "nope")), CommandErrorCode::NotFound);
        assert_eq!(code(save(&conn, "nope", "x")), CommandErrorCode::NotFound);
        assert_eq!(
            code(set_pinned(&conn, "nope", true)),
            CommandErrorCode::NotFound
        );
        assert_eq!(code(delete(&conn, "nope")), CommandErrorCode::NotFound);
    }

    #[test]
    fn pin_moves_no_date() {
        let conn = setup();
        let created = create(&conn, "Fixar".to_string()).expect("create");
        let pinned = set_pinned(&conn, &created.id, true).expect("pin");
        assert!(pinned.pinned);
        assert_eq!(pinned.updated_at, created.updated_at);
    }

    #[test]
    fn microphone_shows_only_voice_notes() {
        use NoteDictationStatus::{Idle, Processing, Recording};
        assert_eq!(dictation_status(Some("voice_note"), true), Recording);
        assert_eq!(dictation_status(Some("voice_note"), false), Processing);
        assert_eq!(dictation_status(Some("transcribe"), true), Idle);
        assert_eq!(dictation_status(None, false), Idle);
    }

    #[test]
    fn microphone_never_takes_over_another_capture() {
        assert!(can_toggle_voice_note(None));
        assert!(can_toggle_voice_note(Some("voice_note")));
        assert!(!can_toggle_voice_note(Some("transcribe")));
        assert!(!can_toggle_voice_note(Some("assistant")));
    }
}
