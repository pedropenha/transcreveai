//! "Apagar todos os dados" (FR-011-13). The database, the recordings and the
//! settings are open while the app runs, so the request only leaves a marker;
//! the next start erases them before anything opens them.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

const MARKER: &str = "erase-all-data.json";
const LOGS_DIR: &str = "logs";
/// Files of the web view in a portable install, cleared before the restart.
const WEBVIEW_DIR: &str = "webview";
/// Voice models hold nothing about the user and take long to download again.
const MODEL_DIRS: [&str; 2] = ["models", "huggingface"];

/// The process that asked may still be closing its files.
const ATTEMPTS: u32 = 40;
const WAIT_BETWEEN_ATTEMPTS: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Request {
    pub include_models: bool,
    /// What is already known to stay, from what was erased before the restart.
    pub leftover: Option<DataErasure>,
}

/// How the erasure asked before this start ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DataErasure {
    Done,
    /// Files that were in use: asking again erases them.
    Incomplete,
    /// The files are gone, but the key vault of the system did not answer.
    KeysLeft,
}

static OUTCOME: Mutex<Option<DataErasure>> = Mutex::new(None);

/// Erase everything the next time the app starts.
pub(crate) fn schedule(data_dir: &Path, request: Request) -> io::Result<()> {
    fs::write(data_dir.join(MARKER), serde_json::to_vec(&request)?)
}

/// Carry out what `schedule` left for this start. Must run before the
/// settings, the database or the models are opened.
pub(crate) fn run_pending(app: &AppHandle) {
    let data_dir = match crate::portable::app_data_dir(app) {
        Ok(dir) => dir,
        Err(e) => {
            log::error!("No app data folder to look for a pending erasure: {e}");
            return;
        }
    };
    let log_dir = crate::portable::app_log_dir(app).ok();
    let Some(outcome) = run(&data_dir, log_dir.as_deref(), ATTEMPTS) else {
        return;
    };
    log::info!("Erased all the data of the app: {outcome:?}");
    *OUTCOME.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
}

/// The outcome to show the user, once.
pub(crate) fn take_outcome() -> Option<DataErasure> {
    OUTCOME
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

fn run(data_dir: &Path, log_dir: Option<&Path>, attempts: u32) -> Option<DataErasure> {
    let request = fs::read(data_dir.join(MARKER))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Request>(&bytes).ok())?;

    let mut is_clean = erase(data_dir, request);
    for _ in 1..attempts {
        if is_clean {
            break;
        }
        std::thread::sleep(WAIT_BETWEEN_ATTEMPTS);
        is_clean = erase(data_dir, request);
    }
    let are_logs_empty = log_dir.is_none_or(empty_logs);
    retire_marker(data_dir);

    Some(if is_clean && are_logs_empty {
        request.leftover.unwrap_or(DataErasure::Done)
    } else {
        DataErasure::Incomplete
    })
}

fn is_kept(name: &str, request: Request) -> bool {
    // The logs are emptied in place: this process already writes to them.
    [MARKER, LOGS_DIR, WEBVIEW_DIR].contains(&name)
        || (!request.include_models && MODEL_DIRS.contains(&name))
}

/// False when something that should go is still there.
fn erase(data_dir: &Path, request: Request) -> bool {
    let entries = match fs::read_dir(data_dir) {
        Ok(entries) => entries,
        Err(e) => {
            log::warn!("Could not list the app data folder: {e}");
            return false;
        }
    };
    entries.fold(true, |is_clean, entry| {
        let is_gone = entry.and_then(|entry| {
            if is_kept(&entry.file_name().to_string_lossy(), request) {
                return Ok(());
            }
            remove(&entry.path())
        });
        if let Err(e) = &is_gone {
            log::warn!("Something could not be erased yet: {e}");
        }
        is_clean && is_gone.is_ok()
    })
}

/// A link is removed itself; what it points to is not the app's to erase.
fn remove(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        return fs::remove_dir_all(path);
    }
    match fs::remove_file(path) {
        // Windows removes a link to a folder as a folder.
        Err(_) if kind.is_symlink() => fs::remove_dir(path),
        result => result,
    }
}

fn empty_logs(log_dir: &Path) -> bool {
    let entries = match fs::read_dir(log_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return true,
        Err(e) => {
            log::warn!("Could not list the logs: {e}");
            return false;
        }
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .fold(true, |is_clean, entry| {
            let is_empty = OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(entry.path())
                .is_ok();
            is_clean && is_empty
        })
}

/// A marker left behind would erase what the user makes from here on.
fn retire_marker(data_dir: &Path) {
    let marker = data_dir.join(MARKER);
    let Err(e) = fs::remove_file(&marker) else {
        return;
    };
    log::error!("Could not remove the erasure marker: {e}");
    if let Err(e) = fs::write(&marker, b"") {
        log::error!("Could not clear the erasure marker: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// An app data folder with one of everything the app keeps.
    fn data_folder() -> TempDir {
        let dir = tempfile::tempdir().expect("temp dir");
        for folder in ["audio/dictations", "recordings", "models", "logs"] {
            fs::create_dir_all(dir.path().join(folder)).expect("folder");
        }
        for file in [
            "settings_store.json",
            "connector_store.json",
            "transcreve-ai.db",
            "transcreve-ai.db-wal",
            "audio/dictations/one.wav",
            "recordings/two.wav",
            "models/voice.gguf",
            "logs/app.log",
        ] {
            fs::write(dir.path().join(file), b"content").expect("file");
        }
        dir
    }

    fn request(include_models: bool) -> Request {
        Request {
            include_models,
            leftover: None,
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("folder")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn erases_everything_but_the_voice_models() {
        let dir = data_folder();
        schedule(dir.path(), request(false)).expect("scheduled");

        let outcome = run(dir.path(), Some(&dir.path().join("logs")), 1);

        assert_eq!(outcome, Some(DataErasure::Done));
        assert_eq!(names(dir.path()), ["logs", "models"]);
        assert!(dir.path().join("models/voice.gguf").exists());
        let log = fs::read(dir.path().join("logs/app.log")).expect("log");
        assert!(log.is_empty());
    }

    #[test]
    fn erases_the_voice_models_when_asked() {
        let dir = data_folder();
        schedule(dir.path(), request(true)).expect("scheduled");
        assert_eq!(run(dir.path(), None, 1), Some(DataErasure::Done));
        assert_eq!(names(dir.path()), ["logs"]);
    }

    #[test]
    fn what_stayed_before_the_restart_is_reported_after_it() {
        let dir = data_folder();
        let request = Request {
            leftover: Some(DataErasure::KeysLeft),
            ..request(false)
        };
        schedule(dir.path(), request).expect("scheduled");
        assert_eq!(run(dir.path(), None, 1), Some(DataErasure::KeysLeft));
        assert_eq!(names(dir.path()), ["logs", "models"]);
    }

    #[test]
    fn a_start_without_a_request_erases_nothing() {
        let dir = data_folder();
        let before = names(dir.path());
        assert_eq!(run(dir.path(), None, 1), None);
        assert_eq!(names(dir.path()), before);
    }

    #[test]
    fn a_request_is_carried_out_only_once() {
        let dir = data_folder();
        schedule(dir.path(), request(false)).expect("scheduled");
        assert!(run(dir.path(), None, 1).is_some());

        fs::write(dir.path().join("transcreve-ai.db"), b"new").expect("new data");
        assert_eq!(run(dir.path(), None, 1), None);
        assert!(dir.path().join("transcreve-ai.db").exists());
    }

    #[test]
    fn an_unreadable_request_erases_nothing() {
        let dir = data_folder();
        fs::write(dir.path().join(MARKER), b"").expect("marker");
        assert_eq!(run(dir.path(), None, 1), None);
        assert!(dir.path().join("transcreve-ai.db").exists());
    }

    #[test]
    fn a_missing_log_folder_is_already_empty() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(empty_logs(&dir.path().join("logs")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_goes_but_what_it_points_to_stays() {
        let outside = tempfile::tempdir().expect("temp dir");
        fs::write(outside.path().join("mine.txt"), b"mine").expect("file");
        let dir = data_folder();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).expect("link");
        schedule(dir.path(), request(false)).expect("scheduled");

        assert_eq!(run(dir.path(), None, 1), Some(DataErasure::Done));
        assert!(!dir.path().join("linked").exists());
        assert!(outside.path().join("mine.txt").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_file_still_open_is_reported_and_the_request_does_not_linger() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = data_folder();
        schedule(dir.path(), request(false)).expect("scheduled");
        let _open = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.path().join("transcreve-ai.db"))
            .expect("open");

        assert_eq!(run(dir.path(), None, 2), Some(DataErasure::Incomplete));
        assert!(!dir.path().join("settings_store.json").exists());
        assert!(!dir.path().join(MARKER).exists());
    }

    #[test]
    fn the_outcome_is_shown_once() {
        *OUTCOME.lock().unwrap_or_else(PoisonError::into_inner) = Some(DataErasure::Done);
        assert_eq!(take_outcome(), Some(DataErasure::Done));
        assert_eq!(take_outcome(), None);
    }
}
