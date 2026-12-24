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

/// Delete the app's own models from the cache shared with other programs,
/// which is outside the folder erased at the next start.
fn delete_models(app: &AppHandle) -> bool {
    if let Err(e) = app.state::<Arc<TranscriptionManager>>().unload_model() {
        log::warn!("The voice model in use could not be unloaded: {e}");
    }
    let manager = app.state::<Arc<ModelManager>>();
    // Looked up again at each step: deleting one may take another with it.
    let is_downloaded = |id: &str| {
        manager
            .get_model_info(id)
            .is_some_and(|model| model.is_downloaded)
    };
    let mut are_gone = true;
    for model in manager
        .get_available_models()
        .iter()
        .filter(|model| !belongs_to_another_program(model))
    {
        if !is_downloaded(&model.id) {
            continue;
        }
        if let Err(e) = manager.delete_model(&model.id) {
            log::warn!("A voice model could not be deleted: {e}");
            are_gone = false;
        }
    }
    are_gone
}

/// The app also lists the voice models it finds in the shared cache. Those it
/// does not offer itself were put there by another program.
fn belongs_to_another_program(model: &ModelInfo) -> bool {
    match &model.source {
        ModelSource::HuggingFace { repo_id, .. } => {
            crate::catalog::file_in_catalog(&model.filename, Some(repo_id)).is_none()
        }
        ModelSource::Url { .. } | ModelSource::Local => false,
    }
}

async fn forget_secrets(app: &AppHandle) -> bool {
    let providers = get_settings(app).post_process_providers;
    // CLI agents sign in through their own program: nothing of theirs is here.
    let are_provider_keys_gone = providers
        .iter()
        .filter(|provider| !cli_agent::is_cli_agent(&provider.id))
        .fold(true, |are_gone, provider| {
            is_forgotten(secrets::clear_provider_secret(app, &provider.id)) && are_gone
        });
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
        assert!(!belongs_to_another_program(&own));
        assert!(belongs_to_another_program(&from_another_program));
        assert!(!belongs_to_another_program(&imported));
    }
}
