//! Privacy settings (F011): offline mode and erasing everything.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use super::{CommandError, CommandErrorCode, CommandResult};
use crate::data_erasure::{self, DataErasure, Request};
use crate::llm::cli_agent;
use crate::managers::model::{ModelInfo, ModelManager, ModelSource};
use crate::managers::transcription::TranscriptionManager;
use crate::settings::{get_settings, write_settings, AppSettings};
use crate::{connector_mcp, connectors, secrets, TranscriptionCoordinator};

/// Offline mode from the tray or from the settings screen (FR-011-08).
pub(crate) fn set_offline_mode(app: &AppHandle, is_offline: bool) {
    let settings = AppSettings {
        offline_mode: is_offline,
        ..get_settings(app)
    };
    write_settings(app, settings);
    let payload = serde_json::json!({ "setting": "offline_mode", "value": is_offline });
    if let Err(e) = app.emit("settings-changed", payload) {
        log::warn!("Failed to emit settings-changed: {e}");
    }
    crate::tray::update_tray_menu(app);
}

#[tauri::command]
#[specta::specta]
pub fn change_offline_mode_setting(app: AppHandle, enabled: bool) -> CommandResult<()> {
    set_offline_mode(&app, enabled);
    Ok(())
}

/// Erase everything the app keeps (FR-011-13) and restart: the keys and the
/// connections go now, the files when the app starts again.
#[tauri::command]
#[specta::specta]
pub async fn data_erase_request(
    app: AppHandle,
    window: WebviewWindow,
    include_models: bool,
) -> CommandResult<()> {
    if window.label() != crate::window_labels::HUB {
        return Err(CommandError::new(
            CommandErrorCode::PermissionDenied,
            "Only the main window can erase the data",
        ));
    }
    if is_recording(&app) {
        return Err(CommandError::new(
            CommandErrorCode::Busy,
            "A dictation or a meeting is being recorded",
        ));
    }
    let data_dir = crate::portable::app_data_dir(&app).map_err(not_scheduled)?;
    let request = Request {
        include_models,
        leftover: None,
    };
    // First, because it is the only step that can still refuse: when it fails,
    // nothing was erased.
    data_erasure::schedule(&data_dir, request).map_err(not_scheduled)?;

    let leftover = erase_outside_the_data_folder(&app, include_models).await;
    if leftover.is_some() {
        let request = Request {
            leftover,
            ..request
        };
        if let Err(e) = data_erasure::schedule(&data_dir, request) {
            log::warn!("What could not be erased will not be reported: {e}");
        }
    }
    if let Err(e) = window.clear_all_browsing_data() {
        log::warn!("Clearing the data of the web view failed: {e}");
    }
    app.request_restart();
    Ok(())
}

/// What the next start cannot reach. One failure does not spare the rest: a
/// broken key vault must not keep the dictations from being erased.
async fn erase_outside_the_data_folder(
    app: &AppHandle,
    include_models: bool,
) -> Option<DataErasure> {
    let are_models_gone = !include_models || delete_models(app);
    let are_keys_gone = forget_secrets(app).await;
    match (are_models_gone, are_keys_gone) {
        (true, true) => None,
        (true, false) => Some(DataErasure::KeysLeft),
        (false, _) => Some(DataErasure::Incomplete),
    }
}

/// How the erasure asked before this start ended; `null` when there was none
/// or it was already shown.
#[tauri::command]
#[specta::specta]
pub fn data_erase_take_outcome() -> CommandResult<Option<DataErasure>> {
    Ok(data_erasure::take_outcome())
}

fn is_recording(app: &AppHandle) -> bool {
    let is_dictating = app
        .try_state::<TranscriptionCoordinator>()
        .is_some_and(|coordinator| coordinator.active_session().is_some());
    is_dictating || crate::meeting::session::meeting_recording_active()
}

/// Delete the app's own models from the cache shared with other programs. The
/// ones in the data folder go with it at the next start.
fn delete_models(app: &AppHandle) -> bool {
    if let Err(e) = app.state::<Arc<TranscriptionManager>>().unload_model() {
        log::warn!("The voice model in use could not be unloaded: {e}");
    }
    app.state::<Arc<ModelManager>>()
        .get_available_models()
        .iter()
        .fold(true, |are_gone, model| {
            let is_gone = shared_copy(model).is_none_or(|(repo_id, revision)| {
                ModelManager::delete_shared_copy(repo_id, revision, &model.filename)
            });
            if !is_gone {
                log::warn!("The voice model {} could not be deleted", model.id);
            }
            is_gone && are_gone
        })
}

/// Repo and revision of a model in the shared cache, when it is one the app
/// offers. The app also lists what other programs put there.
fn shared_copy(model: &ModelInfo) -> Option<(&str, &str)> {
    let ModelSource::HuggingFace { repo_id, revision } = &model.source else {
        return None;
    };
    crate::catalog::file_in_catalog(&model.filename, Some(repo_id))
        .map(|_| (repo_id.as_str(), revision.as_str()))
}

async fn forget_secrets(app: &AppHandle) -> bool {
    let providers = get_settings(app).post_process_providers;
    // CLI agents sign in through their own program: nothing of theirs is here.
    let mut are_provider_keys_gone = true;
    for provider in providers
        .iter()
        .filter(|provider| !cli_agent::is_cli_agent(&provider.id))
    {
        // Every key is tried: `all` would stop at the first one that fails.
        are_provider_keys_gone &= is_forgotten(secrets::clear_provider_secret(app, &provider.id));
    }
    let are_connections_gone = is_forgotten(connectors::delete_all(app).await);
    let are_pairings_gone = is_forgotten(connector_mcp::revoke_all(app).await);
    are_provider_keys_gone && are_connections_gone && are_pairings_gone
}

fn is_forgotten(result: Result<(), impl std::fmt::Debug>) -> bool {
    if let Err(e) = &result {
        log::warn!("Erasing the stored keys failed: {e:?}");
    }
    result.is_ok()
}

fn not_scheduled(error: impl std::fmt::Debug) -> CommandError {
    log::error!("Scheduling the erasure failed: {error:?}");
    CommandError::new(
        CommandErrorCode::Internal,
        "The data could not be prepared for erasing",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managers::model::DiskStatus;

    #[test]
    fn only_the_models_the_app_offers_are_erased_from_the_shared_cache() {
        let own = crate::catalog::CATALOG
            .iter()
            .map(|descriptor| descriptor.to_model_info(&DiskStatus::default()))
            .find(|model| matches!(model.source, ModelSource::HuggingFace { .. }))
            .expect("a model of the catalog");
        let from_another_program = ModelInfo {
            source: ModelSource::HuggingFace {
                repo_id: "someone/their-models".to_string(),
                revision: "main".to_string(),
            },
            ..own.clone()
        };
        let imported = ModelInfo {
            source: ModelSource::Local,
            ..own.clone()
        };
        assert!(shared_copy(&own).is_some());
        assert_eq!(shared_copy(&from_another_program), None);
        assert_eq!(shared_copy(&imported), None);
    }
}
