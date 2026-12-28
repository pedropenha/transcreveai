//! Repository for `notes` (`data-model.md` §2): scratchpad, voice and meeting
//! notes. `meeting_id` cascades on meeting deletion.
//!
//! "App notes" are the ones the Notes page shows (F007): everything but the
//! notes typed inside a meeting, which stay on the meeting page (F009).

use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use super::fts_match_query;

/// Longest title kept in the `title` column; the full first line stays in the
/// body.
const TITLE_CHARS: usize = 200;
/// Length of the grey excerpt under a note's title in the list.
const PREVIEW_CHARS: usize = 160;
/// How much of the body the list query reads: enough for the excerpt without
/// loading long notes.
const PREVIEW_SOURCE_CHARS: i64 = 2_000;
/// Words around the match in a search excerpt.
const EXCERPT_TOKENS: i64 = 24;
/// Marks where an excerpt was cut out of a longer text.
const ELLIPSIS: char = '…';
/// Control character FTS5 puts before each match; it never leaves this file.
const MATCH_MARK: char = '\u{2}';
/// Words shown before the match in a search excerpt.
const WORDS_BEFORE_MATCH: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// uuid
    pub id: String,
    pub title: String,
    /// Markdown body.
    pub body_md: String,
    /// 'scratchpad' | 'voice' | 'meeting'
    pub source: String,
    pub meeting_id: Option<String>,
    pub pinned: bool,
    /// Unix epoch seconds.
    pub created_at: i64,
    pub updated_at: i64,
    pub exported_path: Option<String>,
}

impl Note {
    /// `source`: 'scratchpad' | 'voice' | 'meeting' ('meeting' notes should
    /// also pass `meeting_id`).
    pub fn new(source: &str) -> Self {
        let now = Utc::now().timestamp();
        Self {
            id: Uuid::new_v4().to_string(),
            title: String::new(),
            body_md: String::new(),
            source: source.to_string(),
            meeting_id: None,
            pinned: false,
            created_at: now,
            updated_at: now,
            exported_path: None,
        }
    }

    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            title: row.get("title")?,
            body_md: row.get("body_md")?,
            source: row.get("source")?,
            meeting_id: row.get("meeting_id")?,
            pinned: row.get("pinned")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            exported_path: row.get("exported_path")?,
        })
    }
}

/// A row of the notes list (FR-007-13).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct NoteSummary {
    pub id: String,
    /// First line with text (FR-007-05); empty for a blank note.
    pub title: String,
    /// Start of the text after the title or, in a search, the excerpt around
    /// the match.
    pub preview: String,
    pub pinned: bool,
    /// Unix epoch seconds.
    pub created_at: i64,
    pub updated_at: i64,
}

/// A note as the editor opens it. Deleting one returns it too, so "undo" can
/// bring back its text, dates and pin (AC-007-06).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct NoteDetail {
    pub id: String,
    pub body: String,
    /// 'scratchpad' (typed) | 'voice'
    pub source: String,
    pub pinned: bool,
    /// Unix epoch seconds.
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Note> for NoteDetail {
    fn from(note: Note) -> Self {
        Self {
            id: note.id,
            body: note.body_md,
            source: note.source,
            pinned: note.pinned,
            created_at: note.created_at,
            updated_at: note.updated_at,
        }
    }
}

impl From<&Note> for NoteSummary {
    fn from(note: &Note) -> Self {
        Self {
            id: note.id.clone(),
            title: note.title.clone(),
            preview: preview_from_body(&note.body_md),
            pinned: note.pinned,
            created_at: note.created_at,
            updated_at: note.updated_at,
        }
    }
}

/// Runs of whitespace become one space, cut at `max` characters.
fn squeeze(text: &str, max: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(max).collect()
}

/// The note's title: its first line with text (FR-007-05).
pub fn title_from_body(body: &str) -> String {
    body.lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| squeeze(line, TITLE_CHARS))
        .unwrap_or_default()
}

/// The text after the title line, on one line (FR-007-13).
pub fn preview_from_body(body: &str) -> String {
    let after_title = body
        .trim_start()
        .split_once('\n')
        .map(|(_, rest)| rest)
        .unwrap_or_default();
    squeeze(after_title, PREVIEW_CHARS)
}

/// Preview of a search hit: the passage around the first match after the
/// title, starting close to it because the list shows only a few words.
/// `excerpt` comes from FTS5 with [`MATCH_MARK`] before each match, and with an
/// ellipsis when it starts in the middle of the text.
fn preview_from_excerpt(body_head: &str, excerpt: &str) -> String {
    let (text, starts_midway) = match excerpt.strip_prefix(ELLIPSIS) {
        Some(rest) => (rest, true),
        None => (
            excerpt.trim_start().split_once('\n').map_or("", |(_, r)| r),
            false,
        ),
    };
    let text = squeeze(text, usize::MAX);
    let Some(match_at) = text.find(MATCH_MARK) else {
        return preview_from_body(body_head);
    };
    let start = text[..match_at]
        .rmatch_indices(' ')
        .nth(WORDS_BEFORE_MATCH)
        .map_or(0, |(space, _)| space + 1);
    let passage = squeeze(&text[start..].replace(MATCH_MARK, ""), PREVIEW_CHARS);
    if starts_midway || start > 0 {
        format!("{ELLIPSIS}{passage}")
    } else {
        passage
    }
}

pub trait NoteRepository {
    fn create(&self, note: &Note) -> Result<()>;
    fn get(&self, id: &str) -> Result<Option<Note>>;
    /// Newest first; pinned notes come first.
    fn list(&self) -> Result<Vec<Note>>;
    fn list_by_meeting(&self, meeting_id: &str) -> Result<Vec<Note>>;
    /// Update editable fields; bumps `updated_at`.
    fn update(&self, note: &Note) -> Result<()>;
    fn delete(&self, id: &str) -> Result<()>;

    /// The note, unless it belongs to a meeting.
    fn get_app_note(&self, id: &str) -> Result<Option<Note>>;
    /// App notes by creation date, newest first: editing a note never moves
    /// it (FR-007-06).
    fn list_app_notes(&self) -> Result<Vec<NoteSummary>>;
    /// App notes matching every word of `query` in the title or the text,
    /// ignoring case and accents (FR-007-14). Same order as the list; a query
    /// without letters or digits lists everything.
    fn search_app_notes(&self, query: &str) -> Result<Vec<NoteSummary>>;
    /// Replace the text (the title follows its first line) and stamp the
    /// edition.
    fn save_body(&self, id: &str, body: &str) -> Result<()>;
    /// Pin or unpin. Not an edition: `updated_at` stays.
    fn set_pinned(&self, id: &str, pinned: bool) -> Result<()>;
}

pub struct SqliteNoteRepository<'a> {
    conn: &'a Connection,
}

impl<'a> SqliteNoteRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }
}

impl NoteRepository for SqliteNoteRepository<'_> {
    fn create(&self, note: &Note) -> Result<()> {
        self.conn.execute(
            "INSERT INTO notes (
                id, title, body_md, source, meeting_id, pinned,
                created_at, updated_at, exported_path
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                note.id,
                note.title,
                note.body_md,
                note.source,
                note.meeting_id,
                note.pinned,
                note.created_at,
                note.updated_at,
                note.exported_path,
            ],
        )?;
        Ok(())
    }

    fn get(&self, id: &str) -> Result<Option<Note>> {
        let mut stmt = self.conn.prepare("SELECT * FROM notes WHERE id = ?1")?;
        let note = stmt.query_row(params![id], Note::from_row).optional()?;
        Ok(note)
    }

    fn list(&self) -> Result<Vec<Note>> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM notes ORDER BY pinned DESC, updated_at DESC")?;
        let rows = stmt.query_map([], Note::from_row)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    fn list_by_meeting(&self, meeting_id: &str) -> Result<Vec<Note>> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM notes WHERE meeting_id = ?1 ORDER BY created_at ASC")?;
        let rows = stmt.query_map(params![meeting_id], Note::from_row)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    fn update(&self, note: &Note) -> Result<()> {
        self.conn.execute(
            "UPDATE notes
             SET title = ?1, body_md = ?2, pinned = ?3,
                 updated_at = ?4, exported_path = ?5
             WHERE id = ?6",
            params![
                note.title,
                note.body_md,
                note.pinned,
                Utc::now().timestamp(),
                note.exported_path,
                note.id,
            ],
        )?;
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])?;
        Ok(())
    }

    fn get_app_note(&self, id: &str) -> Result<Option<Note>> {
        Ok(self.get(id)?.filter(|note| note.source != "meeting"))
    }

    fn list_app_notes(&self) -> Result<Vec<NoteSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, substr(body_md, 1, ?1) AS head, pinned, created_at, updated_at
             FROM notes
             WHERE source <> 'meeting'
             ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![PREVIEW_SOURCE_CHARS], |row| {
            let head: String = row.get("head")?;
            summary_from_row(row, preview_from_body(&head))
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    fn search_app_notes(&self, query: &str) -> Result<Vec<NoteSummary>> {
        let Some(expression) = fts_match_query(query) else {
            return self.list_app_notes();
        };
        let mut stmt = self.conn.prepare(
            "SELECT notes.id AS id, notes.title AS title,
                    substr(notes.body_md, 1, ?2) AS head, notes.pinned AS pinned,
                    notes.created_at AS created_at, notes.updated_at AS updated_at,
                    snippet(notes_fts, 1, ?5, '', ?3, ?4) AS excerpt
             FROM notes_fts JOIN notes ON notes.rowid = notes_fts.rowid
             WHERE notes_fts MATCH ?1 AND notes.source <> 'meeting'
             ORDER BY notes.created_at DESC, notes.rowid DESC",
        )?;
        let rows = stmt.query_map(
            params![
                expression,
                PREVIEW_SOURCE_CHARS,
                ELLIPSIS.to_string(),
                EXCERPT_TOKENS,
                MATCH_MARK.to_string()
            ],
            |row| {
                let head: String = row.get("head")?;
                let excerpt: String = row.get("excerpt")?;
                summary_from_row(row, preview_from_excerpt(&head, &excerpt))
            },
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    fn save_body(&self, id: &str, body: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET title = ?1, body_md = ?2, updated_at = ?3 WHERE id = ?4",
            params![title_from_body(body), body, Utc::now().timestamp(), id],
        )?;
        Ok(())
    }

    fn set_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET pinned = ?1 WHERE id = ?2",
            params![pinned, id],
        )?;
        Ok(())
    }
}

fn summary_from_row(row: &Row<'_>, preview: String) -> rusqlite::Result<NoteSummary> {
    Ok(NoteSummary {
        id: row.get("id")?,
        title: row.get("title")?,
        preview,
        pinned: row.get("pinned")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::meetings::{Meeting, MeetingRepository, SqliteMeetingRepository};
    use crate::db::run_migrations;

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        crate::db::configure_connection(&conn).expect("configure");
        run_migrations(&mut conn).expect("run migrations");
        conn
    }

    #[test]
    fn crud_roundtrip() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);

        let mut n = Note::new("scratchpad");
        n.title = "Ideias".to_string();
        n.body_md = "- item".to_string();
        notes.create(&n).expect("create");

        let fetched = notes.get(&n.id).expect("get").expect("exists");
        assert_eq!(fetched.title, "Ideias");
        assert!(!fetched.pinned);

        let mut edited = fetched;
        edited.pinned = true;
        edited.body_md = "- item\n- outro".to_string();
        notes.update(&edited).expect("update");
        let fetched = notes.get(&n.id).expect("get").expect("exists");
        assert!(fetched.pinned);
        assert!(fetched.updated_at >= fetched.created_at);

        notes.delete(&n.id).expect("delete");
        assert!(notes.get(&n.id).expect("get").is_none());
    }

    #[test]
    fn meeting_notes_cascade_with_meeting() {
        let conn = setup();
        let meetings = SqliteMeetingRepository::new(&conn);
        let notes = SqliteNoteRepository::new(&conn);

        let m = Meeting::new("Planning", "manual");
        meetings.create(&m).expect("create meeting");

        let mut n = Note::new("meeting");
        n.meeting_id = Some(m.id.clone());
        n.body_md = "minhas notas".to_string();
        notes.create(&n).expect("create note");

        assert_eq!(notes.list_by_meeting(&m.id).expect("list").len(), 1);

        meetings.delete(&m.id).expect("delete meeting");
        assert!(notes.list_by_meeting(&m.id).expect("list").is_empty());
    }

    fn app_note(body: &str, created_at: i64) -> Note {
        let mut note = Note::new("voice");
        note.title = title_from_body(body);
        note.body_md = body.to_string();
        note.created_at = created_at;
        note.updated_at = created_at;
        note
    }

    fn titles(rows: &[NoteSummary]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn title_is_the_first_line_with_text() {
        assert_eq!(title_from_body("Comprar café.\nleite"), "Comprar café.");
        assert_eq!(
            title_from_body("\n  \n  Lista   de compras  \nleite"),
            "Lista de compras"
        );
        assert_eq!(title_from_body(" \n\t"), "");
        assert_eq!(
            title_from_body(&"á".repeat(500)).chars().count(),
            TITLE_CHARS
        );
    }

    #[test]
    fn preview_is_the_text_after_the_title_on_one_line() {
        assert_eq!(preview_from_body("Mercado\n\ncafé\n  leite"), "café leite");
        assert_eq!(preview_from_body("\nMercado\ncafé"), "café");
        assert_eq!(preview_from_body("Só o título"), "");
        assert_eq!(
            preview_from_body(&format!("t\n{}", "é".repeat(500)))
                .chars()
                .count(),
            PREVIEW_CHARS
        );
    }

    #[test]
    fn list_follows_creation_date_and_editing_does_not_move_a_note() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);
        let old = app_note("Ontem", 1_000);
        let new = app_note("Hoje", 2_000);
        notes.create(&old).expect("create old");
        notes.create(&new).expect("create new");

        notes
            .save_body(&old.id, "Ontem editada\nmais")
            .expect("save");

        let rows = notes.list_app_notes().expect("list");
        assert_eq!(titles(&rows), ["Hoje", "Ontem editada"]);
        assert_eq!(rows[1].preview, "mais");
        assert_eq!(rows[1].created_at, 1_000);
        assert!(rows[1].updated_at > 1_000);
    }

    #[test]
    fn pinning_is_not_an_edition() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);
        let note = app_note("Fixar", 1_000);
        notes.create(&note).expect("create");

        notes.set_pinned(&note.id, true).expect("pin");

        let saved = notes.get(&note.id).expect("get").expect("exists");
        assert!(saved.pinned);
        assert_eq!(saved.updated_at, 1_000);
    }

    #[test]
    fn meeting_notes_never_reach_the_notes_page() {
        let conn = setup();
        let meeting = Meeting::new("Planning", "manual");
        SqliteMeetingRepository::new(&conn)
            .create(&meeting)
            .expect("create meeting");
        let notes = SqliteNoteRepository::new(&conn);
        let mut note = Note::new("meeting");
        note.meeting_id = Some(meeting.id);
        note.title = "Pauta".to_string();
        note.body_md = "Pauta secreta".to_string();
        notes.create(&note).expect("create note");

        assert!(notes.list_app_notes().expect("list").is_empty());
        assert!(notes.search_app_notes("pauta").expect("search").is_empty());
        assert!(notes.get_app_note(&note.id).expect("get").is_none());
    }

    #[test]
    fn search_ignores_case_and_accents_in_title_and_text() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);
        notes.create(&app_note("Comprar café.", 3_000)).expect("a");
        notes
            .create(&app_note("Mercado\nCAFÉ em grãos", 2_000))
            .expect("b");
        notes.create(&app_note("Outra coisa", 1_000)).expect("c");

        let hits = notes.search_app_notes("cafe").expect("search");
        assert_eq!(titles(&hits), ["Comprar café.", "Mercado"]);
        assert_eq!(hits[1].preview, "CAFÉ em grãos");
        // Every word must match; the last one may still be half typed.
        let both = notes.search_app_notes("graos caf").expect("search");
        assert_eq!(titles(&both), ["Mercado"]);
        // Nothing searchable typed yet: the whole list.
        assert_eq!(notes.search_app_notes(" \"-").expect("search").len(), 3);
    }

    #[test]
    fn search_shows_the_passage_of_a_match_deep_in_the_text() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);
        let filler = "palavra ".repeat(400);
        notes
            .create(&app_note(
                &format!("Longa\n{filler} jabuticaba madura"),
                1_000,
            ))
            .expect("create");

        let hits = notes.search_app_notes("jabuticaba").expect("search");
        assert_eq!(
            hits[0].preview,
            "…palavra palavra palavra jabuticaba madura"
        );
    }

    #[test]
    fn excerpt_starts_near_the_match_and_leaves_the_title_out() {
        let near = |excerpt: &str| preview_from_excerpt("Título\ncomeço do texto", excerpt);
        assert_eq!(near("Título\n\u{2}café novo"), "café novo");
        assert_eq!(
            near("Título\num dois três quatro (\u{2}café) e \u{2}cafeteira"),
            "…dois três quatro (café) e cafeteira"
        );
        assert_eq!(near("…um \u{2}café"), "…um café");
        // Only the title matched: the regular preview.
        assert_eq!(near("\u{2}Título\ncomeço"), "começo do texto");
        assert_eq!(near("\u{2}Título"), "começo do texto");
    }

    /// AC-007-02 asks for 100 ms with 10,000 notes. The bound here is loose on
    /// purpose: test builds run SQLite unoptimized on shared machines.
    #[test]
    fn search_stays_fast_with_ten_thousand_notes() {
        let mut conn = setup();
        let tx = conn.transaction().expect("transaction");
        {
            let notes = SqliteNoteRepository::new(&tx);
            for index in 0..10_000 {
                let body = format!("Nota {index}\nreunião sobre o projeto número {index}");
                notes.create(&app_note(&body, index)).expect("create");
            }
            notes
                .create(&app_note("Comprar café.", 20_000))
                .expect("create");
        }
        tx.commit().expect("commit");

        let started = std::time::Instant::now();
        let hits = SqliteNoteRepository::new(&conn)
            .search_app_notes("cafe")
            .expect("search");
        assert_eq!(titles(&hits), ["Comprar café."]);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn invalid_source_is_rejected_by_check() {
        let conn = setup();
        let notes = SqliteNoteRepository::new(&conn);
        assert!(notes.create(&Note::new("bogus")).is_err());
    }
}
