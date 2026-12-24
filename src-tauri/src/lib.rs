mod actions;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod apple_intelligence;
mod assistant;
mod audio_feedback;
pub mod audio_toolkit;
mod autostart;
mod catalog;
pub mod cli;
mod connector_mcp;
mod connectors;
pub use connector_mcp::run_stdio as run_connectors_mcp;
mod clipboard;
mod commands;
pub mod db;
mod dictation_origin;
mod helpers;
mod input;
mod insertion;
mod insertion_spacing;
mod llm;
mod llm_client;
mod managers;
/// Meeting notetaker domain (F009). `pub` so the capture plumbing T-063 ships
/// stays reachable from the crate boundary until the session layer (T-064)
/// consumes it.
pub mod meeting;
mod meeting_window;
mod memory;
mod mic_test;
mod overlay;
mod paste_tx;
pub mod pipeline;
pub mod portable;
mod quit;
mod secrets;
mod secure_input;
mod settings;
mod shortcut;
mod signal_handle;
mod stt;
mod toast;
mod transcription_coordinator;
mod tray;
mod tray_i18n;
mod updater_policy;
mod utils;
mod voice_notes;
mod window_labels;

pub use cli::CliArgs;
#[cfg(any(debug_assertions, test))]
use specta_typescript::{BigIntExportBehavior, Typescript};
use tauri_specta::{collect_commands, collect_events, Builder};
pub use utils::env_flag_enabled;

use env_filter::Builder as EnvFilterBuilder;
use managers::audio::AudioRecordingManager;
use managers::history::HistoryManager;
use managers::model::ModelManager;
use managers::transcription::TranscriptionManager;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use tauri::image::Image;
pub use transcription_coordinator::TranscriptionCoordinator;

use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_log::{Builder as LogBuilder, RotationStrategy, Target, TargetKind};

use crate::settings::get_settings;

// Global atomic to store the file log level filter
// We use u8 to store the log::LevelFilter as a number
pub static FILE_LOG_LEVEL: AtomicU8 = AtomicU8::new(log::LevelFilter::Debug as u8);

/// When `true`, log records are also forwarded to the webview via the
/// `log://log` event for the debug panel's live log viewer. Gated on debug
/// mode — the live log viewer is its only consumer and only exists in debug
/// mode — so normal runs never broadcast log records (which can include file
/// paths or transcribed text) onto the frontend event bus. Synced at startup
/// and whenever debug mode is toggled (see `shortcut::change_debug_mode_setting`).
pub static WEBVIEW_LOG_STREAMING: AtomicBool = AtomicBool::new(false);

fn level_filter_from_u8(value: u8) -> log::LevelFilter {
    match value {
        0 => log::LevelFilter::Off,
        1 => log::LevelFilter::Error,
        2 => log::LevelFilter::Warn,
        3 => log::LevelFilter::Info,
        4 => log::LevelFilter::Debug,
        5 => log::LevelFilter::Trace,
        _ => log::LevelFilter::Trace,
    }
}

fn build_console_filter() -> env_filter::Filter {
    let mut builder = EnvFilterBuilder::new();

    match std::env::var("RUST_LOG") {
        Ok(spec) if !spec.trim().is_empty() => {
            if let Err(err) = builder.try_parse(&spec) {
                log::warn!(
                    "Ignoring invalid RUST_LOG value '{}': {}. Falling back to info-level console logging",
                    spec,
                    err
                );
                builder.filter_level(log::LevelFilter::Info);
            }
        }
        _ => {
            // Per-environment default (T-003): dev builds are noisy on purpose,
            // release builds stay at info unless RUST_LOG says otherwise.
            builder.filter_level(if cfg!(debug_assertions) {
                log::LevelFilter::Debug
            } else {
                log::LevelFilter::Info
            });
        }
    }

    builder.build()
}

fn show_main_window(app: &AppHandle) {
    if let Some(main_window) = app.get_webview_window(window_labels::HUB) {
        if let Err(e) = main_window.unminimize() {
            log::error!("Failed to unminimize webview window: {}", e);
        }
        if let Err(e) = main_window.show() {
            log::error!("Failed to show webview window: {}", e);
        }
        if let Err(e) = main_window.set_focus() {
            log::error!("Failed to focus webview window: {}", e);
        }
        #[cfg(target_os = "macos")]
        {
            if let Err(e) = app.set_activation_policy(tauri::ActivationPolicy::Regular) {
                log::error!("Failed to set activation policy to Regular: {}", e);
            }
        }
        return;
    }

    let webview_labels = app.webview_windows().keys().cloned().collect::<Vec<_>>();
    log::error!(
        "Main window not found. Webview labels: {:?}",
        webview_labels
    );
}

/// Choose the macOS activation policy the process *launches* with.
///
/// Must run between `build()` and `run()`: that is the only point where
/// `App::set_activation_policy` sets tao's initial policy, which
/// `applicationDidFinishLaunching` then applies directly. Calling the
/// `AppHandle` variant from `setup` (which Tauri runs on `RunEvent::Ready`,
/// i.e. after launch) is instead a runtime Regular → Accessory demotion of an
/// already-activated foreground app — the transition Apple documents as
/// unreliable, and what left a Dock icon behind for start-hidden and
/// login-item launches on macOS 26+ (#1787). Launching as Accessory avoids the
/// transition entirely; showing the window later promotes to Regular, which is
/// the supported direction.
///
/// Mirrors the show-window decision in `setup`: the app launches without a
/// Dock icon only when it will start hidden (setting or `--start-hidden`) AND a
/// tray icon is available (setting and not `--no-tray`). With no tray the Dock
/// icon stays as the only way back into the app (#903). Headless one-shot
/// runs are left alone.
#[cfg(target_os = "macos")]
fn apply_startup_activation_policy(app: &mut tauri::App, headless_mode: bool) {
    if headless_mode {
        return;
    }

    let cli_args = app.state::<CliArgs>().inner().clone();
    let settings = settings::get_settings(app.handle());

    let should_hide = settings.start_hidden || cli_args.start_hidden;
    let tray_available = settings.show_tray_icon && !cli_args.no_tray;

    if should_hide && tray_available {
        log::info!("Starting hidden with tray available: launching as Accessory (no Dock icon)");
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}

#[allow(unused_variables)]
fn should_force_show_permissions_window(app: &AppHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        let model_manager = app.state::<Arc<ModelManager>>();
        let has_downloaded_models = model_manager
            .get_available_models()
            .iter()
            .any(|model| model.is_downloaded);

        if !has_downloaded_models {
            return false;
        }

        if let Ok(status) = commands::audio::get_windows_microphone_permission_status() {
            if status.supported
                && status.overall_access == commands::audio::PermissionAccess::Denied
            {
                log::info!(
                    "Windows microphone permissions are denied; forcing main window visible for onboarding"
                );
                return true;
            }
        }
    }

    false
}

fn initialize_core_logic(app_handle: &AppHandle) {
    // Note: Enigo (keyboard/mouse simulation) is NOT initialized here.
    // The frontend is responsible for calling the `initialize_enigo` command
    // after onboarding completes. This avoids triggering permission dialogs
    // on macOS before the user is ready.

    // Initialize the managers. The audio recorder receives the streaming router
    // explicitly, so always-on microphone startup can wire live-preview frames
    // even before Tauri state is populated.
    let model_manager =
        Arc::new(ModelManager::new(app_handle).expect("Failed to initialize model manager"));
    let transcription_manager = Arc::new(
        TranscriptionManager::new(app_handle, model_manager.clone())
            .expect("Failed to initialize transcription manager"),
    );
    let recording_manager = Arc::new(
        AudioRecordingManager::new(app_handle, transcription_manager.stream_router())
            .expect("Failed to initialize recording manager"),
    );
    let history_manager =
        Arc::new(HistoryManager::new(app_handle).expect("Failed to initialize history manager"));

    // FR-009-05 / AC-009-04 (T-063): a meeting still `recording`/`paused` when
    // the previous process died is orphaned — the app is single-instance, so
    // no live capture can still own it. Mark it `recovered` so the session
    // layer offers it for processing; its sealed blocks are read back from
    // `audio/meetings/<id>/`.
    match crate::portable::app_data_dir(app_handle)
        .map_err(|e| anyhow::anyhow!("{e}"))
        .and_then(|dir| crate::meeting::recovery::recover_interrupted_meetings_at(&dir))
    {
        Ok(recovered) if !recovered.is_empty() => {
            log::warn!("Recovered {} interrupted meeting(s)", recovered.len());
        }
        Ok(_) => {}
        Err(error) => {
            log::warn!("Meeting recovery scan failed: {error}");
        }
    }

    // Initialize the transcribe-cpp native backend (logging + backend module
    // registration) once, before any whisper model is loaded.
    managers::transcription::init_transcribe_backend();

    // Apply accelerator preferences before any model loads
    managers::transcription::apply_accelerator_settings(app_handle);

    // Add managers to Tauri's managed state
    app_handle.manage(recording_manager.clone());
    app_handle.manage(model_manager.clone());
    app_handle.manage(transcription_manager.clone());
    app_handle.manage(history_manager.clone());
    app_handle.manage(tray::TrayState::new());

    // Note: Shortcuts are NOT initialized here.
    // The frontend is responsible for calling the `initialize_shortcuts` command
    // after permissions are confirmed (on macOS) or after onboarding completes.
    // This matches the pattern used for Enigo initialization.

    // Set up signal handlers for toggling transcription. On Linux, SIGUSR1 is
    // deliberately not handled — it belongs to WebKitGTK's garbage collector
    // (#1660) — see signal_handle.rs.
    #[cfg(unix)]
    signal_handle::setup_signal_handler(app_handle.clone());

    // The macOS activation policy for a start-hidden launch is applied before
    // the event loop runs (see `apply_startup_activation_policy`), not here:
    // by the time `setup` runs the app has already launched as a Regular
    // (Dock) app, and demoting it at runtime is unreliable (#1787).

    // Get the current theme to set the appropriate initial icon
    let initial_theme = tray::get_current_theme(app_handle);

    // Choose the appropriate initial icon based on theme
    let initial_icon_path = tray::get_icon_path(initial_theme, tray::TrayIconState::Idle, false);

    let mut tray_builder = TrayIconBuilder::new()
        .icon(
            Image::from_path(
                app_handle
                    .path()
                    .resolve(initial_icon_path, tauri::path::BaseDirectory::Resource)
                    .unwrap(),
            )
            .unwrap(),
        )
        .tooltip(tray::tray_tooltip())
        .icon_as_template(true);

    // Windows notification-area convention: left click opens the app, right click
    // shows the menu. Elsewhere (macOS menu bar, Linux) the menu stays on left click.
    #[cfg(target_os = "windows")]
    {
        tray_builder = tray_builder
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
                let opens_window = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if opens_window {
                    show_main_window(tray.app_handle());
                }
            });
    }
    #[cfg(not(target_os = "windows"))]
    {
        tray_builder = tray_builder.show_menu_on_left_click(true);
    }

    let tray = tray_builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open_hub" => {
                show_main_window(app);
            }
            "secure_input_warning" => {
                // Full explanation lives in the Hub's warning banner
                show_main_window(app);
            }
            "toggle_dictation" => {
                // FR-010-14 "Iniciar/Parar ditado": the same toggle edge the
                // --toggle-transcription CLI flag produces — a press while
                // recording stops it, a press while idle starts it.
                signal_handle::send_transcription_input(app, "transcribe", "Tray");
            }
            "toggle_meeting" => {
                // FR-010-14 "Iniciar/Parar reunião": same funnel as the Flow
                // Bar ◉ and detector toast — the session gate serializes
                // concurrent start requests.
                toggle_meeting_from_surface(app);
            }
            "open_meeting" => {
                // FR-009-14: the tray reopens the meeting window (the close
                // button only hides it). `None` resolves to the active
                // session, then the most recent meeting.
                if let Err(e) = meeting_window::open(app, None) {
                    log::warn!("Tray 'open meeting' refused ({:?}): {}", e.code, e.message);
                }
            }
            "toggle_flowbar" => {
                // "Ocultar até reiniciar o app" (FR-001-07): runtime-only,
                // never persisted.
                let hidden = !crate::overlay::is_flowbar_user_hidden();
                crate::overlay::set_flowbar_user_hidden(app, hidden);
                tray::update_tray_menu(app);
            }
            "pause_meeting_detection" => {
                let mut settings = settings::get_settings(app);
                let now = tray::now_unix_ms();
                let paused_until = if tray::meeting_detection_is_paused(
                    settings.meeting_detection_paused_until_ms,
                    now,
                ) {
                    None
                } else {
                    Some(now + tray::MEETING_DETECTION_PAUSE_MS)
                };
                settings.meeting_detection_paused_until_ms = paused_until;
                settings::write_settings(app, settings);
                let _ = app.emit(
                    "settings-changed",
                    serde_json::json!({
                        "setting": "meeting_detection_paused_until_ms",
                        "value": paused_until
                    }),
                );
                tray::update_tray_menu(app);
            }
            "offline_mode" => {
                let mut settings = settings::get_settings(app);
                settings.offline_mode = !settings.offline_mode;
                let enabled = settings.offline_mode;
                settings::write_settings(app, settings);
                let _ = app.emit(
                    "settings-changed",
                    serde_json::json!({
                        "setting": "offline_mode",
                        "value": enabled
                    }),
                );
                tray::update_tray_menu(app);
            }
            "check_updates" => {
                let settings = settings::get_settings(app);
                if settings::update_checks_effectively_enabled(&settings) {
                    show_main_window(app);
                    let _ = app.emit("check-for-updates", ());
                }
            }
            "cancel" => {
                use crate::utils::cancel_current_operation;

                // Use centralized cancellation that handles all operations
                cancel_current_operation(app);
            }
            "quit" => {
                // FR-010-15 / AC-010-06: a recording in progress would be lost
                // — confirm before exiting.
                if tray::quit_needs_confirmation(app) {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
                    let strings = crate::tray_i18n::get_tray_translations(Some(
                        settings::get_settings(app).app_language.clone(),
                    ));
                    let confirmed = app
                        .dialog()
                        .message(strings.quit_recording_message.clone())
                        .title(strings.quit_recording_title.clone())
                        .kind(MessageDialogKind::Warning)
                        .buttons(MessageDialogButtons::OkCancelCustom(
                            strings.quit_recording_confirm.clone(),
                            strings.cancel.clone(),
                        ))
                        .blocking_show();
                    if !confirmed {
                        return;
                    }
                }
                quit::quit_after_saving(app);
            }
            _ => {}
        })
        .build(app_handle)
        .unwrap();
    app_handle.manage(tray);

    // Initialize tray menu with idle state
    tray::update_tray_menu(app_handle);

    // Apply show_tray_icon setting
    let settings = settings::get_settings(app_handle);
    if !settings.show_tray_icon {
        tray::set_tray_visibility(app_handle, false);
    }

    // Refresh tray menu when model state changes
    let app_handle_for_listener = app_handle.clone();
    app_handle.listen("model-state-changed", move |_| {
        tray::update_tray_menu(&app_handle_for_listener);
    });

    // Apply the autostart preference (SMAppService login item on macOS 13+,
    // tauri-plugin-autostart elsewhere)
    autostart::apply_autostart(app_handle, settings.autostart_enabled);

    // Create the recording overlay window (hidden by default)
    utils::create_recording_overlay(app_handle);

    // FR-001-10: with the default `flowbar_visibility == Always` the bar is
    // already present as the idle slit, before any session.
    overlay::apply_flowbar_presence(app_handle);

    // F008/T-060/T-119: watch mic capture sessions + window titles and log
    // meeting-app detections. T-061 builds the detector state machine
    // (debounce, title memory, `detector://meeting` events) on top of it.
    meeting::start(app_handle);

    // F009/T-064: the meeting session — one active meeting at a time,
    // reached from the `meeting_*` commands, the tray toggle, the Flow Bar ◉
    // button and the detector toast.
    app_handle.manage(meeting::session::MeetingSessionManager::new(
        app_handle.clone(),
    ));
    {
        let app = app_handle.clone();
        app_handle.listen(
            meeting::session::DETECTOR_START_REQUESTED_EVENT,
            move |event| {
                // `{ detection_id, app_label, exe, mic_only, auto }`
                // (T-061/T-069 contract): `auto` marks FR-008-13 auto-starts
                // vs. toast-clicked `auto_prompt`s; `detection_id` links the
                // meeting to its detection so a `meeting_ended` event can
                // auto-stop it (FR-008-14).
                #[derive(serde::Deserialize)]
                struct DetectorStartPayload {
                    detection_id: Option<String>,
                    app_label: Option<String>,
                    exe: Option<String>,
                    exe_path: Option<String>,
                    mic_only: Option<bool>,
                    auto: Option<bool>,
                }
                match serde_json::from_str::<DetectorStartPayload>(event.payload()) {
                    Ok(payload) => start_meeting_from_surface(
                        &app,
                        meeting::session::StartRequest {
                            detection: if payload.auto.unwrap_or(false) {
                                "auto_start".to_string()
                            } else {
                                "auto_prompt".to_string()
                            },
                            app_label: payload.app_label,
                            app_exe: payload.exe,
                            app_exe_path: payload.exe_path,
                            mic_only: payload.mic_only.unwrap_or(false),
                            detection_id: payload.detection_id,
                        },
                    ),
                    Err(e) => log::warn!(
                        "Ignoring malformed {} payload: {e}",
                        meeting::session::DETECTOR_START_REQUESTED_EVENT
                    ),
                }
            },
        );
        let app = app_handle.clone();
        app_handle.listen(
            commands::flowbar::NOTETAKER_START_REQUESTED_EVENT,
            move |_| {
                start_meeting_from_surface(&app, meeting::session::StartRequest::manual());
            },
        );
        // F008/T-069 (FR-008-14): a *real* meeting end (`meeting_ended`,
        // FR-008-04) arms the session's 15 s auto-stop when it is linked to
        // the active meeting. Lifecycle ends (detector reset on
        // pause/offline, user dismissal) carry `meeting_ended: false` and
        // never stop a recording.
        let app = app_handle.clone();
        app_handle.listen(meeting::DETECTOR_MEETING_EVENT, move |event| {
            #[derive(serde::Deserialize)]
            struct DetectorEndPayload {
                detection_id: Option<String>,
                #[serde(default)]
                ended: bool,
                meeting_ended: Option<bool>,
            }
            let Ok(parsed) = serde_json::from_str::<DetectorEndPayload>(event.payload()) else {
                log::warn!(
                    "Ignoring malformed {} payload",
                    meeting::DETECTOR_MEETING_EVENT
                );
                return;
            };
            if !(parsed.ended && parsed.meeting_ended == Some(true)) {
                return;
            }
            let Some(detection_id) = parsed.detection_id.filter(|id| !id.is_empty()) else {
                return;
            };
            if let Some(manager) = app.try_state::<meeting::session::MeetingSessionManager>() {
                manager.detection_ended(detection_id);
            }
        });
    }

    // F009/T-067: post-processing — a worker thread listens for the session's
    // `meeting://process-requested`, transcribes pending blocks, summarizes
    // (map-reduce past the context budget) and suggests a title.
    meeting::postprocess::init(app_handle);

    // The app keeps the Claude Code sign-in usable for summaries by itself:
    // checks at start-up / meeting start / periodically, and reconnects it
    // from the toast's "Reconectar" button (no terminal).
    llm::claude_session::init(app_handle);

    // F008/T-062: the non-activatable meeting toast — hidden window created
    // up front (WebView2 cold start is too slow to launch per detection),
    // driven by `detector://meeting` / `toast://show` events.
    toast::init(app_handle);

    // F012/T-091: the voice-assistant overlay — hidden window created up
    // front for the same cold-start reason, driven by the `assistant`
    // dictation binding (shortcut-only) and the `assistant_*` commands.
    assistant::init(app_handle);
}

/// Meeting starts that arrive outside the `meeting_start` command — the
/// Flow Bar ◉ (`notetaker://start-requested`) and the detector toast
/// (`detector://start-requested`). There is no caller to return a
/// `CommandError` to, so refusals (consent gate, busy, no audio source)
/// surface as `toast://show`.
fn start_meeting_from_surface(app: &AppHandle, req: meeting::session::StartRequest) {
    use crate::commands::CommandErrorCode;
    use crate::meeting::session::{MeetingSessionManager, ToastPayload, TOAST_SHOW_EVENT};

    let Some(manager) = app.try_state::<MeetingSessionManager>() else {
        log::warn!("Meeting start requested before the session manager is up");
        return;
    };
    // A machine-initiated start (FR-008-13) that loses to an already-active
    // meeting has nobody to report to — warn and drop it instead of flashing
    // a "busy" error toast while the user is in a call (T-069).
    let machine_initiated = req.detection == "auto_start";
    // A successful user-initiated start opens the notes window inside the
    // worker (`handle_start`), so every surface — ◉, tray, Alt+M, the Hub,
    // the detector toast — gets the same behavior; `auto_start` stays
    // discreet with no focus steal mid-call.
    match manager.request_start(req) {
        Ok(_) => {}
        Err(e) => {
            log::warn!("Meeting start refused ({:?}): {}", e.code, e.message);
            if e.code == CommandErrorCode::Busy && machine_initiated {
                return;
            }
            let (kind, action) = if e.code == CommandErrorCode::ConsentRequired {
                ("meeting_consent", Some("open_consent"))
            } else {
                ("meeting_error", None)
            };
            let _ = app.emit(
                TOAST_SHOW_EVENT,
                ToastPayload {
                    kind: kind.to_string(),
                    message: e.message,
                    action: action.map(str::to_string),
                    meeting_id: None,
                },
            );
        }
    }
}

/// FR-010-14 tray "Iniciar/Parar reunião": toggle — stop when a meeting is
/// active, start a manual call-mode meeting otherwise. Failures get the same
/// `toast://show` treatment as the other surfaces. Also the `meeting_toggle`
/// shortcut action's target (T-115), hence `pub(crate)`.
pub(crate) fn toggle_meeting_from_surface(app: &AppHandle) {
    use crate::commands::CommandErrorCode;
    use crate::meeting::session::{
        MeetingSessionManager, StartRequest, ToastPayload, TOAST_SHOW_EVENT,
    };

    let Some(manager) = app.try_state::<MeetingSessionManager>() else {
        return;
    };
    let result = if manager.is_active() {
        manager.request_stop()
    } else {
        manager.request_start(StartRequest::manual()).map(|_| ())
    };
    if let Err(e) = result {
        log::warn!("Tray meeting toggle refused ({:?}): {}", e.code, e.message);
        let (kind, action) = if e.code == CommandErrorCode::ConsentRequired {
            ("meeting_consent", Some("open_consent"))
        } else {
            ("meeting_error", None)
        };
        let _ = app.emit(
            TOAST_SHOW_EVENT,
            ToastPayload {
                kind: kind.to_string(),
                message: e.message,
                action: action.map(str::to_string),
                meeting_id: None,
            },
        );
    }
}

#[tauri::command]
#[specta::specta]
fn trigger_update_check(app: AppHandle) -> commands::CommandResult<()> {
    let settings = settings::get_settings(&app);
    if !settings::update_checks_effectively_enabled(&settings) {
        return Ok(());
    }
    app.emit("check-for-updates", ()).map_err(|e| {
        commands::CommandError::logged(
            commands::CommandErrorCode::Internal,
            "Failed to trigger update check",
            e,
        )
    })?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
fn show_main_window_command(app: AppHandle) -> commands::CommandResult<()> {
    show_main_window(&app);
    Ok(())
}

/// Convert an unexpected panic on the headless worker into a normal CLI
/// failure. Without this guard the Tauri event loop remains alive after the
/// worker exits, leaving `--transcribe-file` hung indefinitely.
fn run_headless_guarded<F>(operation: F) -> i32
where
    F: FnOnce() -> i32,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)) {
        Ok(code) => code,
        Err(payload) => {
            let message = if let Some(message) = payload.downcast_ref::<&str>() {
                (*message).to_string()
            } else if let Some(message) = payload.downcast_ref::<String>() {
                message.clone()
            } else {
                "unknown panic".to_string()
            };
            eprintln!("error: headless transcription panicked: {message}");
            1
        }
    }
}

#[allow(clippy::items_after_test_module)]
#[cfg(test)]
mod headless_guard_tests {
    use super::run_headless_guarded;

    #[test]
    fn preserves_normal_exit_codes() {
        assert_eq!(run_headless_guarded(|| 2), 2);
    }

    #[test]
    fn converts_worker_panics_to_runtime_failures() {
        assert_eq!(run_headless_guarded(|| panic!("simulated failure")), 1);
    }
}

/// Headless one-shot transcription for the `--transcribe-file` / `--list-devices`
/// path. Drives the same `TranscriptionManager::transcribe` the app uses; no
/// mic, no VAD, no download. Returns a process exit code (0 ok, 1 runtime
/// failure, 2 bad input/usage).
fn run_headless_transcription(app: &AppHandle, args: &CliArgs) -> i32 {
    use std::time::Instant;

    // --list-devices: print registered compute devices (with indices) and exit.
    // Useful on multi-GPU machines to discover the index for --device-index.
    if args.list_devices {
        let devices = crate::managers::transcription::describe_compute_devices();
        if devices.is_empty() {
            println!("No transcribe-cpp compute devices registered.");
        } else {
            println!("transcribe-cpp compute devices:");
            for d in &devices {
                println!("  {}", d);
            }
        }
        if args.transcribe_file.is_none() {
            return 0;
        }
    }

    // --list-models: print the model registry (catalog + on-disk + custom) with
    // their ids — the same ids `--model` accepts — then exit. `--json` emits the
    // full ModelInfo array for scripting.
    if args.list_models {
        let model_manager = app.state::<Arc<ModelManager>>();
        let models = model_manager.get_available_models();
        if args.json {
            match serde_json::to_string_pretty(&models) {
                Ok(s) => println!("{}", s),
                Err(e) => {
                    eprintln!("error: failed to serialize models: {}", e);
                    return 1;
                }
            }
        } else if models.is_empty() {
            println!("No models available.");
        } else {
            println!("Available models (✓ = installed):");
            let width = models.iter().map(|m| m.id.len()).max().unwrap_or(0);
            for m in &models {
                let mark = if m.is_downloaded { "✓" } else { " " };
                let rec = if m.is_recommended {
                    "  [recommended]"
                } else {
                    ""
                };
                println!(
                    "  {}  {:<width$}  {}{}",
                    mark,
                    m.id,
                    m.name,
                    rec,
                    width = width
                );
            }
        }
        if args.transcribe_file.is_none() {
            return 0;
        }
    }

    let Some(wav) = args.transcribe_file.clone() else {
        return 0;
    };

    // read_wav_samples reads 16-bit int samples and does no validation; the app
    // only ever saves 16 kHz mono 16-bit PCM, so reject anything else rather than
    // transcribe garbage / mis-time / mis-decode.
    match hound::WavReader::open(&wav) {
        Ok(reader) => {
            let spec = reader.spec();
            if spec.sample_rate != 16_000
                || spec.channels != 1
                || spec.bits_per_sample != 16
                || spec.sample_format != hound::SampleFormat::Int
            {
                eprintln!(
                    "error: expected 16 kHz mono 16-bit PCM WAV, got {} Hz / {} ch / {}-bit {:?}",
                    spec.sample_rate, spec.channels, spec.bits_per_sample, spec.sample_format
                );
                return 2;
            }
        }
        Err(e) => {
            eprintln!("error: cannot open {}: {}", wav.display(), e);
            return 2;
        }
    }

    let samples = match crate::audio_toolkit::read_wav_samples(&wav) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read {}: {}", wav.display(), e);
            return 2;
        }
    };
    let audio_secs = samples.len() as f64 / 16_000.0;

    let tm = app.state::<Arc<TranscriptionManager>>();

    let model_id = args
        .model
        .clone()
        .unwrap_or_else(|| get_settings(app).selected_model);
    if model_id.is_empty() {
        eprintln!("error: no model selected (pass --model or pick one in the app)");
        return 2;
    }

    // --device-index hard-selects a compute device by its --list-devices registry
    // index (transcribe-cpp / whisper-family models only; not persisted). Omit it
    // to use the persisted accelerator setting.
    let device_index = args.device_index;
    let requested_device = match device_index {
        Some(idx) => format!("index {}", idx),
        None => "settings".to_string(),
    };

    // Cold load (timed).
    let load_start = Instant::now();
    if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
        eprintln!("error: load_model('{}') failed: {}", model_id, e);
        return 1;
    }
    let load_ms = load_start.elapsed().as_millis() as u64;
    let bound_backend = tm.current_backend();

    let runs = args.repeat.unwrap_or(1).max(1);
    let mut times_ms: Vec<u64> = Vec::new();
    let mut text = String::new();
    for i in 0..runs {
        // If the model's unload-timeout is "Immediately", transcribe() unloads
        // the engine after each run; reload (untimed) so repeats keep working
        // and the inference timing below stays clean.
        if !tm.is_model_loaded() {
            if let Err(e) = tm.load_model_with_device(&model_id, device_index) {
                eprintln!("error: reload before run {} failed: {}", i + 1, e);
                return 1;
            }
        }
        let t = Instant::now();
        let run = match args.language.as_deref() {
            Some(language) => tm.transcribe_in_language(samples.clone(), language),
            None => tm.transcribe(samples.clone()),
        };
        match run {
            Ok(out) => text = out,
            Err(e) => {
                eprintln!("error: transcribe failed: {}", e);
                return 1;
            }
        }
        times_ms.push(t.elapsed().as_millis() as u64);
    }
    let best_ms = times_ms.iter().copied().min().unwrap_or(0);
    let rtf = if best_ms > 0 {
        audio_secs / (best_ms as f64 / 1000.0)
    } else {
        0.0
    };

    if args.json {
        println!(
            "{}",
            serde_json::json!({
                "model": model_id,
                "requested_device": requested_device,
                "bound_backend": bound_backend,
                "audio_secs": audio_secs,
                "load_ms": load_ms,
                "transcribe_ms": times_ms,
                "best_ms": best_ms,
                "rtf": rtf,
                "language": args.language,
                // Text-based language ID (strict confidence gate; `null` when
                // unsure) — lets comparisons count output in the wrong language.
                "output_language": crate::audio_toolkit::detect_output_language(&text, &[]),
                "text": text,
            })
        );
    } else {
        println!(
            "model={} device={} backend={} audio={:.2}s load={}ms best={}ms rtf={:.2}x",
            model_id,
            requested_device,
            bound_backend.as_deref().unwrap_or("?"),
            audio_secs,
            load_ms,
            best_ms,
            rtf,
        );
        println!("text: {}", text);
    }
    0
}

/// tauri-specta builder shared by `run()` and the bindings-export test.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            shortcut::change_binding,
            shortcut::reset_binding,
            shortcut::change_shortcut_activation_setting,
            shortcut::change_hold_threshold_ms_setting,
            shortcut::change_double_tap_enabled_setting,
            shortcut::change_audio_feedback_setting,
            shortcut::change_audio_feedback_volume_setting,
            shortcut::change_sound_theme_setting,
            shortcut::change_theme_setting,
            shortcut::change_start_hidden_setting,
            shortcut::change_autostart_setting,
            shortcut::change_translate_to_english_setting,
            shortcut::change_selected_language_setting,
            shortcut::change_overlay_position_setting,
            shortcut::change_overlay_style_setting,
            shortcut::change_flowbar_visibility_setting,
            shortcut::change_flowbar_follow_setting,
            shortcut::change_flowbar_edge_setting,
            shortcut::change_flowbar_show_notetaker_setting,
            shortcut::change_flowbar_show_notes_setting,
            shortcut::change_debug_mode_setting,
            shortcut::change_word_correction_threshold_setting,
            shortcut::change_extra_recording_buffer_setting,
            shortcut::change_max_dictation_minutes_setting,
            shortcut::change_session_queue_size_setting,
            shortcut::change_paste_delay_ms_setting,
            shortcut::change_paste_delay_after_ms_setting,
            shortcut::change_reliable_paste_setting,
            shortcut::change_paste_method_setting,
            shortcut::change_insertion_method_setting,
            shortcut::change_newline_mode_setting,
            shortcut::change_type_char_delay_ms_setting,
            shortcut::change_clipboard_only_on_window_change_setting,
            shortcut::get_available_typing_tools,
            shortcut::change_typing_tool_setting,
            shortcut::change_external_script_path_setting,
            shortcut::change_clipboard_handling_setting,
            shortcut::change_auto_submit_setting,
            shortcut::change_auto_submit_key_setting,
            shortcut::change_post_process_enabled_setting,
            shortcut::change_experimental_enabled_setting,
            shortcut::change_post_process_base_url_setting,
            commands::secrets::secret_set,
            commands::secrets::secret_clear,
            commands::secrets::secret_hint,
            commands::llm::test_llm_connection,
            commands::llm::llm_summary_status,
            commands::llm::cli_agents_status,
            commands::llm::cli_agent_update_config,
            commands::llm::cli_agent_reconnect_claude,
            shortcut::change_post_process_model_setting,
            shortcut::set_post_process_provider,
            shortcut::fetch_post_process_models,
            shortcut::add_post_process_prompt,
            shortcut::update_post_process_prompt,
            shortcut::delete_post_process_prompt,
            shortcut::set_post_process_selected_prompt,
            shortcut::update_custom_words,
            shortcut::suspend_all_bindings,
            shortcut::resume_all_bindings,
            shortcut::change_mute_while_recording_setting,
            shortcut::change_insertion_spacing_setting,
            shortcut::change_lazy_stream_close_setting,
            shortcut::change_vad_enabled_setting,
            shortcut::change_vad_backend_setting,
            shortcut::change_filler_word_removal_enabled_setting,
            shortcut::change_app_language_setting,
            shortcut::change_update_checks_setting,
            shortcut::change_dismissed_ui_setting,
            shortcut::change_show_whats_new_on_update_setting,
            shortcut::change_whats_new_last_seen_version_setting,
            shortcut::change_keyboard_implementation_setting,
            shortcut::get_keyboard_implementation,
            shortcut::change_show_tray_icon_setting,
            shortcut::change_transcribe_accelerator_setting,
            shortcut::change_ort_accelerator_setting,
            shortcut::change_transcribe_gpu_device,
            shortcut::get_available_accelerators,
            shortcut::handy_keys::start_handy_keys_recording,
            shortcut::handy_keys::stop_handy_keys_recording,
            secure_input::get_secure_input_status,
            secure_input::run_keyboard_diagnostic,
            trigger_update_check,
            show_main_window_command,
            commands::cancel_operation,
            commands::is_portable,
            commands::is_update_checks_locked,
            commands::get_app_dir_path,
            commands::get_app_settings,
            commands::get_default_settings,
            commands::get_log_dir_path,
            commands::set_log_level,
            commands::open_recordings_folder,
            commands::open_log_dir,
            commands::open_app_data_dir,
            commands::check_apple_intelligence_available,
            commands::initialize_enigo,
            commands::initialize_shortcuts,
            commands::models::get_available_models,
            commands::models::get_model_info,
            commands::models::download_model,
            commands::models::delete_model,
            commands::models::cancel_download,
            commands::models::set_active_model,
            commands::models::set_stt_provider,
            commands::models::get_effective_stt_models,
            commands::models::get_current_model,
            commands::models::get_transcription_model_status,
            commands::models::is_model_loading,
            commands::models::rescan_local_models,
            commands::models::import_model,
            commands::models::get_model_recommendations,
            commands::models::get_model_sha256,
            commands::audio::update_microphone_mode,
            commands::audio::get_microphone_mode,
            commands::audio::get_windows_microphone_permission_status,
            commands::audio::open_microphone_privacy_settings,
            commands::audio::get_available_microphones,
            commands::audio::set_selected_microphone,
            commands::audio::get_selected_microphone,
            commands::audio::get_available_output_devices,
            commands::audio::set_selected_output_device,
            commands::audio::get_selected_output_device,
            commands::audio::play_test_sound,
            commands::audio::start_microphone_test,
            commands::audio::stop_microphone_test,
            commands::audio::check_custom_sounds,
            commands::audio::set_clamshell_microphone,
            commands::audio::get_clamshell_microphone,
            commands::audio::is_recording,
            commands::audio::get_microphone_channels,
            commands::audio::set_selected_channel,
            commands::transcription::set_model_unload_timeout,
            commands::transcription::change_translation_model_setting,
            commands::transcription::get_model_load_status,
            commands::transcription::unload_model_manually,
            commands::history::get_history_entries,
            commands::history::search_history_entries,
            commands::history::get_history_statistics,
            commands::history::get_history_filter_options,
            commands::history::history_app_icon,
            commands::history::reinsert_history_entry,
            commands::history::toggle_history_entry_saved,
            commands::history::get_audio_file_path,
            commands::history::delete_history_entry,
            commands::history::delete_history_entries,
            commands::history::retry_history_entry_transcription,
            commands::history::update_history_limit,
            commands::history::update_recording_retention_period,
            commands::text_pipeline::get_filler_words,
            commands::text_pipeline::set_filler_words,
            commands::text_pipeline::reset_filler_words,
            commands::text_pipeline::change_cleanup_level_setting,
            commands::text_pipeline::change_spoken_punctuation_setting,
            commands::flowbar::flowbar_set_hover,
            commands::flowbar::flowbar_toggle_dictation,
            commands::flowbar::flowbar_start_notetaker,
            commands::flowbar::flowbar_retry_last_failed,
            commands::assistant::assistant_get_state,
            commands::assistant::assistant_toggle_dictation,
            commands::assistant::assistant_send,
            commands::assistant::assistant_retry,
            commands::assistant::assistant_cancel,
            commands::assistant::assistant_dismiss,
            commands::assistant::assistant_close,
            commands::assistant::assistant_new_conversation,
            commands::assistant::assistant_focus,
            commands::assistant::assistant_move_panel,
            commands::assistant::assistant_save_panel_position,
            commands::assistant::assistant_set_panel_pinned,
            commands::assistant::set_assistant_provider,
            commands::meeting::meeting_start,
            commands::meeting::meeting_pause,
            commands::meeting::meeting_resume,
            commands::meeting::meeting_stop,
            commands::meeting::meeting_extend_30,
            commands::meeting::meeting_checkin_respond,
            commands::meeting::meeting_continue_recording,
            commands::meeting::meeting_current,
            commands::meeting::meeting_get,
            commands::meeting::meeting_rename,
            commands::meeting::meeting_notes_update,
            commands::meeting::meeting_summary_update,
            commands::meeting::meeting_window_open,
            commands::meeting::meeting_list,
            commands::meeting::meeting_segments,
            commands::meeting::meeting_search,
            commands::meeting::meeting_source_icon,
            commands::meeting::meeting_export_markdown,
            commands::meeting::meeting_delete,
            commands::meeting::meeting_delete_audio,
            commands::meeting::meeting_consent_accept,
            commands::meeting::meeting_consent_copy,
            commands::meeting::meeting_regenerate_summary,
            commands::meeting::meeting_retry_processing,
            commands::meeting::meeting_summary_templates,
            commands::meeting::meeting_set_summary_template,
            commands::detector::detector_respond,
            commands::meeting_rules::meeting_rules_list,
            commands::meeting_rules::meeting_rule_add,
            commands::meeting_rules::meeting_rule_set_action,
            commands::meeting_rules::meeting_rule_delete,
            commands::meeting_settings::meeting_settings_update,
            commands::notes::notes_list,
            commands::notes::note_get,
            commands::notes::note_create,
            commands::notes::note_save,
            commands::notes::note_set_pinned,
            commands::notes::note_delete,
            commands::notes::note_restore,
            commands::notes::note_toggle_dictation,
            commands::notes::note_dictation_status,
            commands::notes::note_retry_unsaved,
            commands::toast::toast_set_collapsed,
            commands::toast::toast_reopen,
            commands::toast::toast_dismiss,
            commands::toast::toast_pending_detection,
            commands::toast::toast_set_content_height,
            commands::connectors::connector_list_connections,
            commands::connectors::connector_save_connection,
            commands::connectors::connector_begin_oauth,
            commands::connectors::connector_cancel_oauth,
            commands::connectors::connector_disconnect,
            commands::connectors::connector_delete_connection,
            commands::connectors::connector_test_connection,
            commands::connectors::connector_azure_catalog,
            commands::connectors::connector_save_defaults,
            commands::connectors::connector_read,
            commands::connectors::connector_query,
            commands::connectors::connector_prepare_azure_item,
            commands::connectors::connector_execute_action,
            commands::connectors::connector_suggest_azure_items,
            commands::connectors::connector_list_meeting_operations,
            commands::connector_mcp::mcp_status,
            commands::connector_mcp::mcp_pair,
            commands::connector_mcp::mcp_revoke,
            commands::connector_mcp::mcp_config,
            helpers::clamshell::is_laptop,
        ])
        .events(collect_events![
            managers::history::HistoryUpdatePayload,
            managers::transcription::StreamTextEvent,
            managers::transcription::StreamPhaseEvent,
        ])
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run(cli_args: CliArgs) {
    // Avoid ggml-metal residency-set teardown assertions when a native engine
    // outlives the Tauri shutdown sequence (#1902). This must happen before
    // transcribe-cpp initializes its Metal device. Advanced users can restore
    // upstream residency behavior with TRANSCREVE_METAL_RESIDENCY=1.
    #[cfg(target_os = "macos")]
    if std::env::var("TRANSCREVE_METAL_RESIDENCY").as_deref() == Ok("1") {
        // ggml treats GGML_METAL_NO_RESIDENCY as presence-based, so remove an
        // inherited value as well when explicitly opting back in.
        std::env::remove_var("GGML_METAL_NO_RESIDENCY");
    } else {
        std::env::set_var("GGML_METAL_NO_RESIDENCY", "1");
    }

    // Pin glibc's dynamic mmap threshold before the first large allocation,
    // so per-dictation transient buffers are returned to the OS on free
    // instead of accumulating in malloc arenas (#1792). No-op off Linux/glibc.
    memory::init_allocator();

    // Detect portable mode before anything else
    portable::init();

    // Parse console logging directives from RUST_LOG, falling back to info-level logging
    // when the variable is unset
    let console_filter = build_console_filter();

    let specta_builder = specta_builder();

    #[cfg(debug_assertions)] // <- Only export on non-release builds
    specta_builder
        .export(
            Typescript::default().bigint(BigIntExportBehavior::Number),
            "../src/bindings.ts",
        )
        .expect("Failed to export typescript bindings");

    let invoke_handler = specta_builder.invoke_handler();

    // The headless path must run as its own instance (see the single-instance
    // note below), not forward to an already-running app.
    let headless_mode =
        cli_args.transcribe_file.is_some() || cli_args.list_devices || cli_args.list_models;

    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default()
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            LogBuilder::new()
                .level(log::LevelFilter::Trace) // Set to most verbose level globally
                // Formatting runs once on the root dispatch, so every target —
                // stdout, the log file and the webview `log://log` event —
                // receives the same line. Redacting here is therefore the
                // single choke point that keeps API keys and auth headers out
                // of all log outputs (FR-011-03).
                .format(|out, message, record| {
                    let timestamp = chrono::Utc::now().format("[%Y-%m-%d][%H:%M:%S]");
                    let message = crate::secrets::redact_sensitive(&message.to_string());
                    out.finish(format_args!(
                        "{}[{}][{}] {}",
                        timestamp,
                        record.target(),
                        record.level(),
                        message
                    ))
                })
                .max_file_size(500_000)
                .rotation_strategy(RotationStrategy::KeepOne)
                .clear_targets()
                .targets([
                    // Console output respects RUST_LOG environment variable. In
                    // headless mode (--transcribe-file/--list-devices/--list-models)
                    // stdout carries only the result (JSON or plain), so send console
                    // logs to stderr instead to keep stdout clean for CI parsing.
                    Target::new(if headless_mode {
                        TargetKind::Stderr
                    } else {
                        TargetKind::Stdout
                    })
                    .filter({
                        let console_filter = console_filter.clone();
                        move |metadata| console_filter.enabled(metadata)
                    }),
                    // File logs respect the user's settings (stored in FILE_LOG_LEVEL atomic)
                    // LogDir resolves to the Tauri app_log_dir — on Windows
                    // %LOCALAPPDATA%\br.com.creator4all.transcreve.ai\logs (the
                    // identifier in tauri.conf.json); portable mode redirects it
                    // to <exe>/Data/logs. Rotation keeps one previous file at
                    // 500 KB each (KeepOne + max_file_size above).
                    Target::new(if let Some(data_dir) = portable::data_dir() {
                        TargetKind::Folder {
                            path: data_dir.join("logs"),
                            file_name: Some("transcreve-ai".into()),
                        }
                    } else {
                        TargetKind::LogDir {
                            file_name: Some("transcreve-ai".into()),
                        }
                    })
                    .filter(|metadata| {
                        let file_level = FILE_LOG_LEVEL.load(Ordering::Relaxed);
                        metadata.level() <= level_filter_from_u8(file_level)
                            // enigo logs `location()` at DEBUG on every Flow Bar
                            // hit-test poll (~12 lines/s while visible) — at the
                            // 500 KB rotation cap that erases the session logs
                            // within minutes. Keep enigo warnings/errors only.
                            && (!metadata.target().starts_with("enigo")
                                || metadata.level() <= log::Level::Warn)
                    }),
                    // Stream logs to the webview (via the `log://log` event) so the
                    // debug panel's live log viewer can show them in real time. Only
                    // active while debug mode is on (its sole consumer), and shares the
                    // file log level so the "Log Level" setting controls verbosity.
                    Target::new(TargetKind::Webview).filter(|metadata| {
                        WEBVIEW_LOG_STREAMING.load(Ordering::Relaxed)
                            && metadata.level()
                                <= level_filter_from_u8(FILE_LOG_LEVEL.load(Ordering::Relaxed))
                            && (!metadata.target().starts_with("enigo")
                                || metadata.level() <= log::Level::Warn)
                    }),
                ])
                .build(),
        );

    #[cfg(target_os = "macos")]
    {
        builder = builder.plugin(tauri_nspanel::init());
    }

    // Single-instance forwards CLI args to an already-running instance and exits.
    // That would make the headless path
    // (--transcribe-file/--list-devices/--list-models) a silent no-op whenever the
    // app is already open, so skip it in headless mode and run a standalone
    // instance instead.
    if !headless_mode {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--toggle-transcription") {
                signal_handle::send_transcription_input(app, "transcribe", "CLI");
            } else if args.iter().any(|a| a == "--toggle-post-process") {
                signal_handle::send_transcription_input(app, "transcribe_with_post_process", "CLI");
            } else if args.iter().any(|a| a == "--cancel") {
                crate::utils::cancel_current_operation(app);
            } else if args.iter().any(|a| a == "--start-hidden") {
                // Launched again with --start-hidden (e.g. a login relaunch):
                // the request is "be running, but don't open anything", so the
                // Hub stays hidden.
            } else {
                // A second process was launched without remote-control flags
                // (e.g. the binary run from a shell). On macOS, relaunching the
                // bundle from Spotlight/Finder/Dock does not start a process —
                // it arrives as RunEvent::Reopen below — but treat this the
                // same way: raise the window and recreate a possibly vanished
                // tray icon (#1948).
                #[cfg(target_os = "macos")]
                tray::recreate_tray_icon(app);
                show_main_window(app);
            }
        }));
    }

    #[allow(unused_mut)]
    let mut app = builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .manage(connector_mcp::ConnectorMcpState::default())
        .manage(cli_args.clone())
        .setup(move |app| {
            #[cfg(target_os = "windows")]
            log::info!(
                "Vulkan layer policy: VK_LOADER_LAYERS_DISABLE={:?}, TRANSCREVE_KEEP_VULKAN_IMPLICIT_LAYERS={}",
                std::env::var_os("VK_LOADER_LAYERS_DISABLE"),
                utils::env_flag_enabled("TRANSCREVE_KEEP_VULKAN_IMPLICIT_LAYERS"),
            );

            specta_builder.mount_events(app);

            // Headless one-shot path (`--transcribe-file` / `--list-devices` /
            // `--list-models`): initialize only what transcription needs — the
            // store/paths plugins, the model + transcription managers, and the
            // transcribe-cpp backend + accelerator settings — then run on a worker
            // thread and exit. Deliberately skips the window, tray, overlay, audio
            // recorder (so it never opens the mic, even with always_on_microphone),
            // signal handlers, and autostart that initialize_core_logic sets up.
            if headless_mode {
                let app_handle = app.handle().clone();
                let model_manager = Arc::new(
                    ModelManager::new(&app_handle).expect("Failed to initialize model manager"),
                );
                let transcription_manager = Arc::new(
                    TranscriptionManager::new(&app_handle, model_manager.clone())
                        .expect("Failed to initialize transcription manager"),
                );
                app_handle.manage(model_manager);
                app_handle.manage(transcription_manager);
                managers::transcription::init_transcribe_backend();
                managers::transcription::report_compute_devices();
                managers::transcription::apply_accelerator_settings(&app_handle);

                let handle = app_handle.clone();
                let args = cli_args.clone();
                std::thread::spawn(move || {
                    let code = run_headless_guarded(|| run_headless_transcription(&handle, &args));
                    // Drop the loaded engine before teardown: ggml-metal's global
                    // device free asserts (SIGABRT) if a model's Metal resources
                    // are still alive at C++ static-destructor time.
                    if let Some(tm) = handle.try_state::<Arc<TranscriptionManager>>() {
                        let _ = tm.unload_model();
                    }
                    // process::exit (not app.exit, which exits 0 regardless) so the
                    // exit code propagates to the shell for CI gating. Flush first
                    // since process::exit runs no destructors / buffer flushes.
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    let _ = std::io::stderr().flush();
                    std::process::exit(code);
                });
                return Ok(());
            }

            // Create main window programmatically so we can set data_directory
            // for portable mode (redirects WebView2 cache to portable Data dir)
            let mut win_builder =
                tauri::WebviewWindowBuilder::new(app, window_labels::HUB, tauri::WebviewUrl::App("/".into()))
                    .title("Transcreve.ai")
                    .inner_size(680.0, 570.0)
                    .min_inner_size(680.0, 570.0)
                    .resizable(true)
                    .maximizable(true)
                    .visible(false);

            if let Some(data_dir) = portable::data_dir() {
                win_builder = win_builder.data_directory(data_dir.join("webview"));
            }

            // Only used on Windows, to disable WebView2 browser accelerators.
            #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
            let main_window = win_builder.build()?;

            // Disable WebView2 browser accelerators (F5, F6, Ctrl+F, F12, ...).
            // A settings window has no use for them, and pressing F6 while
            // recording a shortcut was reported to turn the whole window white
            // (cjpais/Handy#1940), likely by triggering WebView2 focus cycling.
            // DevTools stays enabled; only the F12 accelerator is lost.
            #[cfg(target_os = "windows")]
            utils::disable_webview2_accelerators(&main_window);

            let mut settings = get_settings(app.handle());

            // Apply the persisted appearance theme to the native title bar before
            // the window is shown, so it matches the in-app palette without a flash
            // of the wrong theme. See `apply_window_theme` for what this does per
            // platform.
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            shortcut::apply_window_theme(app.handle(), settings.theme);

            // CLI --debug flag overrides debug_mode and log level (runtime-only, not persisted)
            if cli_args.debug {
                settings.debug_mode = true;
                settings.log_level = settings::LogLevel::Trace;
            }

            let tauri_log_level: tauri_plugin_log::LogLevel = settings.log_level.into();
            let file_log_level: log::Level = tauri_log_level.into();
            // Store the file log level in the atomic for the filter to use
            FILE_LOG_LEVEL.store(file_log_level.to_level_filter() as u8, Ordering::Relaxed);
            // Only forward logs to the webview while debug mode is on (the live log
            // viewer is the sole consumer and only exists in debug mode). This also
            // honors the runtime `--debug` override applied to `settings` above.
            WEBVIEW_LOG_STREAMING.store(settings.debug_mode, Ordering::Relaxed);
            // Gate content-level diagnostics (transcribed text) on the same
            // runtime flag — see utils::redact_text.
            utils::set_debug_mode_enabled(settings.debug_mode);
            let app_handle = app.handle().clone();
            app.manage(TranscriptionCoordinator::new(app_handle.clone()));

            initialize_core_logic(&app_handle);

            // Restore connector state interrupted by shutdown (pending OAuth
            // logins) and restart the local MCP bridge only when live grants
            // exist. Neither performs network or browser access.
            if let Err(error) = connectors::restore(&app_handle) {
                log::warn!("connector state restore failed: {error}");
            }
            let mcp_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = connector_mcp::restore(&mcp_handle).await {
                    log::warn!("connector MCP bridge restore failed: {error}");
                }
            });

            // Secure Input monitor (macOS): detects stuck secure input that
            // silently blocks keyed shortcuts, warns the user, and activates
            // the Carbon fallback. See secure_input.rs and issue #1578.
            secure_input::init(&app_handle);

            // Populate the overlay-enabled cache from initial settings so the
            // audio path (overlay::emit_levels, called ~24 Hz during recording)
            // can do a single atomic load instead of reading the Tauri store.
            // Kept in sync by shortcut::change_overlay_style_setting.
            overlay::update_overlay_enabled_cache(
                settings.overlay_style != settings::OverlayStyle::None,
            );

            // Pre-warm GPU/accelerator enumeration on a background thread. The first
            // device listing opens the GPU, which on macOS loads ggml's Metal library
            // and compiles it when the system shader cache does not have it yet, so it
            // stays off the startup path. get_available_accelerators then enumerates
            // ORT execution providers and transcribe-cpp compute devices; without this
            // the cost is paid synchronously when the user first opens Advanced
            // settings, freezing the UI. Result is cached in a OnceLock.
            std::thread::spawn(|| {
                crate::managers::transcription::report_compute_devices();
                let _ = crate::managers::transcription::get_available_accelerators();
            });

            // Pre-warm the capture path (VAD + resolved-microphone cache) so the
            // first dictation press opens the mic without Silero init or device
            // enumeration on the critical path (T-114). No stream is opened.
            {
                let app_handle = app_handle.clone();
                std::thread::spawn(move || {
                    app_handle
                        .state::<Arc<AudioRecordingManager>>()
                        .warmup_capture_path();
                });
            }

            // Hide tray icon if --no-tray was passed
            if cli_args.no_tray {
                tray::set_tray_visibility(&app_handle, false);
            }

            // Show main window only if not starting hidden.
            // CLI --start-hidden flag overrides the setting.
            // But if permission onboarding is required, always show the window.
            let should_hide = settings.start_hidden || cli_args.start_hidden;
            let should_force_show = should_force_show_permissions_window(&app_handle);

            // If start_hidden but tray is disabled, we must show the window
            // anyway. Without a tray icon, the dock is the only way back in.
            // Keep in sync with `apply_startup_activation_policy` (macOS).
            let tray_available = settings.show_tray_icon && !cli_args.no_tray;
            if should_force_show || !should_hide || !tray_available {
                show_main_window(&app_handle);
            }

            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                // FR-010-15: closing the Hub minimizes to the tray — but only
                // when there is a tray to minimize to. With the tray off
                // (`--no-tray` or the setting), hiding would leave the app
                // running with no way back in, so closing quits instead.
                // macOS is exempt: the Dock icon remains the way back.
                #[cfg(not(target_os = "macos"))]
                {
                    let settings = get_settings(window.app_handle());
                    let no_tray = window.app_handle().state::<CliArgs>().no_tray;
                    if window.label() == window_labels::HUB
                        && (no_tray || !settings.show_tray_icon)
                    {
                        api.prevent_close();
                        let _res = window.hide();
                        quit::quit_after_saving(window.app_handle());
                        return;
                    }
                }

                api.prevent_close();
                let _res = window.hide();

                // F012: the assistant panel tracks its own `open` flag for
                // the hotkey's open-vs-send decision — an OS close (Alt+F4)
                // must flip it too.
                if window.label() == window_labels::ASSISTANT {
                    assistant::note_panel_hidden(window.app_handle());
                }

                #[cfg(target_os = "macos")]
                {
                    let settings = get_settings(window.app_handle());
                    let tray_visible =
                        settings.show_tray_icon && !window.app_handle().state::<CliArgs>().no_tray;
                    if tray_visible {
                        // Tray is available: hide the dock icon, app lives in the tray
                        let res = window
                            .app_handle()
                            .set_activation_policy(tauri::ActivationPolicy::Accessory);
                        if let Err(e) = res {
                            log::error!("Failed to set activation policy: {}", e);
                        }
                    }
                    // No tray: keep the dock icon visible so the user can reopen
                }
            }
            tauri::WindowEvent::ThemeChanged(theme) => {
                log::info!("Theme changed to: {:?}", theme);
                // Re-apply the current tray state with the new theme's icon set
                utils::refresh_tray_icon(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(invoke_handler)
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // Must sit between build() and run(): see the doc comment.
    #[cfg(target_os = "macos")]
    apply_startup_activation_policy(&mut app, headless_mode);

    app.run(|app, event| match &event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            // Fired when the already-running bundle is launched again from
            // Spotlight/Finder or the Dock icon is clicked. If the settings
            // window is hidden, the user is likely looking for a tray icon
            // that vanished (#1948): recreate it. When the window is
            // already visible this is just a focus request and the tray is
            // left alone.
            let window_visible = app
                .get_webview_window(window_labels::HUB)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if !window_visible {
                tray::recreate_tray_icon(app);
            }
            show_main_window(app);
        }
        // Teardown transcribe.cpp before exit
        tauri::RunEvent::Exit => {
            // A Claude sign-in still waiting on the browser must not outlive us.
            llm::claude_session::shutdown(app);
            if let Some(tm) = app.try_state::<Arc<TranscriptionManager>>() {
                let _ = tm.unload_model();
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod bindings_tests {
    use super::*;

    /// The checked-in `src/bindings.ts` must match what tauri-specta generates.
    /// The export only runs on debug app startup, so hand-edited drift slips in
    /// easily — this test is the bindings-export check `specta_builder()` was
    /// extracted for.
    #[test]
    fn exported_typescript_bindings_match_checked_in_file() {
        let dir = tempfile::tempdir().expect("temp dir for bindings export");
        let out = dir.path().join("bindings.ts");
        super::specta_builder()
            .export(
                Typescript::default().bigint(BigIntExportBehavior::Number),
                &out,
            )
            .expect("typescript bindings export");
        let generated = std::fs::read_to_string(&out).expect("generated bindings");
        let checked_in =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/bindings.ts"))
                .expect("checked-in src/bindings.ts");
        if generated != checked_in {
            // Keep the regenerated copy around for diffing.
            let keep = std::env::temp_dir().join("transcreve-bindings.generated.ts");
            let _ = std::fs::write(&keep, &generated);
            eprintln!(
                "stale bindings — regenerated copy left at {}",
                keep.display()
            );
        }
        assert_eq!(
            generated, checked_in,
            "src/bindings.ts is stale — regenerate it by launching a debug build (`bun run tauri dev` exports it on startup)"
        );
    }
}
