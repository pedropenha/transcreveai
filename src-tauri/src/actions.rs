#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::apple_intelligence;
use crate::audio_feedback::{play_feedback_sound, play_feedback_sound_blocking, SoundType};
use crate::audio_toolkit::{is_microphone_access_denied, is_no_input_device_error, VadPolicy};
use crate::insertion::InsertionStatus;
use crate::managers::audio::{AudioRecordingManager, StopOutcome};
use crate::managers::history::{HistoryManager, SessionEntry};
use crate::managers::model::ModelManager;
use crate::managers::transcription::StagedModelLoad;
use crate::managers::transcription::StreamWorkKind;
use crate::managers::transcription::TranscriptionManager;
use crate::settings::{
    get_settings, AppSettings, InsertionMethod, OverlayStyle, APPLE_INTELLIGENCE_PROVIDER_ID,
};
use crate::shortcut;
use crate::transcription_coordinator::{
    PipelineOutcome, PipelinePhase, SessionResultEvent, SESSION_RESULT_EVENT,
};
use crate::tray::{set_tray_state, TrayIconState};
use crate::utils::{
    self, show_processing_overlay, show_recording_overlay, show_transcribing_overlay,
};
use crate::TranscriptionCoordinator;
use ferrous_opencc::{config::BuiltinConfig, OpenCC};
use log::{debug, error, warn};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Manager;
use tauri::{AppHandle, Emitter};

const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Clone, serde::Serialize)]
struct RecordingErrorEvent {
    error_type: String,
    detail: Option<String>,
}

/// Warnings stay visible when the Hub is hidden without changing focus.
fn translation_error_notice(error_type: &str) -> crate::toast::ToastNotice {
    crate::toast::ToastNotice {
        kind: "translated_dictation_error".to_string(),
        message: error_type.to_string(),
        action: None,
        meeting_id: None,
    }
}

fn emit_translation_error(app: &AppHandle, error_type: &str) {
    let _ = app.emit(
        crate::toast::TOAST_SHOW_EVENT,
        translation_error_notice(error_type),
    );
    let _ = app.emit(
        "recording-error",
        RecordingErrorEvent {
            error_type: error_type.to_string(),
            detail: None,
        },
    );
}

/// Drop guard that finishes the transcription pipeline, including immediate
/// model unloading on early exits. `outcome` is what the pipeline reports to
/// the coordinator — `Done` by default, set explicitly on the
/// empty/failed/cancelled early-exit paths.
struct FinishGuard {
    app: AppHandle,
    tm: Arc<TranscriptionManager>,
    outcome: PipelineOutcome,
}
impl FinishGuard {
    fn new(app: AppHandle, tm: Arc<TranscriptionManager>) -> Self {
        Self {
            app,
            tm,
            outcome: PipelineOutcome::Done,
        }
    }
    /// Report how this pipeline run ended (FR-002-09 outcomes).
    fn report(&mut self, outcome: PipelineOutcome) {
        self.outcome = outcome;
    }
}
impl Drop for FinishGuard {
    fn drop(&mut self) {
        self.tm.maybe_unload_immediately("transcription session");
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.notify_pipeline_finished(self.outcome.clone());
        }
        // The pipeline just freed its large transient buffers (captured PCM,
        // WAV copy, engine scratch); hand the cached pages back to the OS so
        // they don't sit in malloc arenas until they get swapped out (#1792).
        crate::memory::trim_freed_memory();
    }
}

// Shortcut Action Trait
pub trait ShortcutAction: Send + Sync {
    fn clear_session(&self) {}
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
    fn stop_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        shortcut_str: &str,
        _epoch: Option<u64>,
    ) {
        self.stop(app, binding_id, shortcut_str);
    }
    fn start_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        shortcut_str: &str,
        _epoch: Option<u64>,
    ) {
        self.start(app, binding_id, shortcut_str);
    }
}

// Transcribe Action
struct TranscribeAction {
    post_process: bool,
    // Only the translated action writes this private, non-persisted snapshot.
    translation_session: Mutex<Option<(AppSettings, crate::insertion::ForegroundTarget)>>,
}

/// Field name for structured output JSON schema
const TRANSCRIPTION_FIELD: &str = "transcription";

/// Strip invisible Unicode characters that some LLMs may insert
fn strip_invisible_chars(s: &str) -> String {
    s.replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "")
}

/// Strip a leading `<think>...</think>` block. Some endpoints can't disable
/// reasoning, and some local servers put the reasoning text into `content`
/// instead of a separate field — without this the user would get the model's
/// chain of thought pasted along with the cleaned transcription.
fn strip_think_block(s: &str) -> &str {
    if let Some(rest) = s.trim_start().strip_prefix("<think>") {
        if let Some(end) = rest.find("</think>") {
            return rest[end + "</think>".len()..].trim_start();
        }
    }
    s
}

/// Build a system prompt from the user's prompt template.
/// Removes `${output}` placeholder since the transcription is sent as the user message.
fn build_system_prompt(prompt_template: &str) -> String {
    prompt_template.replace("${output}", "").trim().to_string()
}

/// Returns `true` when a transcription has no meaningful content to
/// post-process (empty or whitespace-only). Used to skip the post-processing
/// LLM call when nothing was actually transcribed, which would otherwise make
/// the model reply with an error message such as "you need to provide the
/// transcription".
fn is_blank_transcription(transcription: &str) -> bool {
    transcription.trim().is_empty()
}

// FR-002-14: captures with <300 ms of speech are classified NothingHeard by
// managers::audio::classify_stopped_recording and discarded before the
// provider — the Flow Bar flashes "Nada ouvido" instead.

// FR-002-17 / AC-002-10: the trailing spoken "send" command ("… enviar") was
// consolidated into `pipeline::voice_commands::strip_trailing_submit_command`
// (T-035) — it runs in the voice-commands stage of `process_transcription_output`
// and reports `press_enter` on `ProcessedTranscription`.

/// Compact an error for the `session://state` `error` field and the
/// dictation `error_code` column — never longer than needed for the UI.
fn short_error(err: &impl std::fmt::Display) -> String {
    err.to_string().chars().take(160).collect()
}

async fn complete_unless_cancelled<F, C>(operation: F, is_cancelled: C) -> Option<F::Output>
where
    F: Future,
    C: Fn() -> bool,
{
    tokio::pin!(operation);

    loop {
        if is_cancelled() {
            return None;
        }

        if let Ok(result) =
            tokio::time::timeout(CANCELLATION_POLL_INTERVAL, operation.as_mut()).await
        {
            return Some(result);
        }
    }
}

fn should_use_streaming_overlay(style: OverlayStyle, is_streaming: bool) -> bool {
    style == OverlayStyle::Live && is_streaming
}

/// Whether this session plans a live (streaming) preview: the selected model
/// must advertise streaming and the session must not be a translation.
/// Unknown capability counts as "no streaming".
fn live_stream_planned(is_translation: bool, model_supports_streaming: Option<bool>) -> bool {
    !is_translation && model_supports_streaming.unwrap_or(false)
}

async fn post_process_transcription(
    app: &AppHandle,
    settings: &AppSettings,
    transcription: &str,
) -> Option<String> {
    if is_blank_transcription(transcription) {
        debug!("Post-processing skipped because the transcription is empty");
        return None;
    }

    // A retry or a request from the command line may ask for it after the user
    // turned it off, and the Privacy page says nothing is sent then.
    if !settings.post_process_enabled {
        debug!("Post-processing skipped because it is turned off");
        return None;
    }

    let provider = match settings.active_post_process_provider().cloned() {
        Some(provider) => provider,
        None => {
            debug!("Post-processing enabled but no provider is selected");
            return None;
        }
    };

    if crate::llm::router::is_blocked_offline(settings, &provider) {
        debug!("Post-processing skipped because offline mode is on");
        return None;
    }

    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    if model.trim().is_empty() {
        debug!(
            "Post-processing skipped because provider '{}' has no model configured",
            provider.id
        );
        return None;
    }

    let selected_prompt_id = match &settings.post_process_selected_prompt_id {
        Some(id) => id.clone(),
        None => {
            debug!("Post-processing skipped because no prompt is selected");
            return None;
        }
    };

    let prompt = match settings
        .post_process_prompts
        .iter()
        .find(|prompt| prompt.id == selected_prompt_id)
    {
        Some(prompt) => prompt.prompt.clone(),
        None => {
            debug!(
                "Post-processing skipped because prompt '{}' was not found",
                selected_prompt_id
            );
            return None;
        }
    };

    if prompt.trim().is_empty() {
        debug!("Post-processing skipped because the selected prompt is empty");
        return None;
    }

    debug!(
        "Starting LLM post-processing with provider '{}' (model: {})",
        provider.id, model
    );

    // The key lives only in the OS credential vault (FR-011-01); it is pulled
    // transiently to build the request and never reaches settings or the UI.
    let api_key = crate::secrets::provider_api_key(app, &provider.id).unwrap_or_default();

    // Ask these providers to skip reasoning/thinking — post-processing rarely
    // benefits from it and it adds seconds of latency. llm_client picks the
    // field the endpoint understands and retries without it if rejected.
    let disable_reasoning = matches!(provider.id.as_str(), "custom" | "openrouter");

    if provider.supports_structured_output {
        debug!("Using structured outputs for provider '{}'", provider.id);

        let system_prompt = build_system_prompt(&prompt);
        let user_content = transcription.to_string();

        // Handle Apple Intelligence separately since it uses native Swift APIs
        if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            {
                if !apple_intelligence::check_apple_intelligence_availability() {
                    debug!(
                        "Apple Intelligence selected but not currently available on this device"
                    );
                    return None;
                }

                let token_limit = model.trim().parse::<i32>().unwrap_or(0);
                return match apple_intelligence::process_text_with_system_prompt(
                    &system_prompt,
                    &user_content,
                    token_limit,
                ) {
                    Ok(result) => {
                        if result.trim().is_empty() {
                            debug!("Apple Intelligence returned an empty response");
                            None
                        } else {
                            let result = strip_invisible_chars(&result);
                            debug!(
                                "Apple Intelligence post-processing succeeded. Output length: {} chars",
                                result.len()
                            );
                            Some(result)
                        }
                    }
                    Err(err) => {
                        error!("Apple Intelligence post-processing failed: {}", err);
                        None
                    }
                };
            }

            #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
            {
                debug!("Apple Intelligence provider selected on unsupported platform");
                return None;
            }
        }

        // Define JSON schema for transcription output
        let json_schema = serde_json::json!({
            "type": "object",
            "properties": {
                (TRANSCRIPTION_FIELD): {
                    "type": "string",
                    "description": "The cleaned and processed transcription text"
                }
            },
            "required": [TRANSCRIPTION_FIELD],
            "additionalProperties": false
        });

        match crate::llm_client::send_chat_completion_with_schema(
            &provider,
            api_key.clone(),
            &model,
            user_content,
            Some(system_prompt),
            Some(json_schema),
            disable_reasoning,
        )
        .await
        {
            Ok(Some(content)) => {
                // Parse the JSON response to extract the transcription field
                let content = strip_think_block(&content);
                match serde_json::from_str::<serde_json::Value>(content) {
                    Ok(json) => {
                        if let Some(transcription_value) =
                            json.get(TRANSCRIPTION_FIELD).and_then(|t| t.as_str())
                        {
                            let result = strip_invisible_chars(transcription_value);
                            debug!(
                                "Structured output post-processing succeeded for provider '{}'. Output length: {} chars",
                                provider.id,
                                result.len()
                            );
                            return Some(result);
                        } else {
                            error!("Structured output response missing 'transcription' field");
                            return Some(strip_invisible_chars(content));
                        }
                    }
                    Err(e) => {
                        error!(
                            "Failed to parse structured output JSON: {}. Returning raw content.",
                            e
                        );
                        return Some(strip_invisible_chars(content));
                    }
                }
            }
            Ok(None) => {
                error!("LLM API response has no content");
                return None;
            }
            Err(e) => {
                warn!(
                    "Structured output failed for provider '{}': {}. Falling back to legacy mode.",
                    provider.id, e
                );
                // Fall through to legacy mode below
            }
        }
    }

    // Legacy mode: Replace ${output} variable in the prompt with the actual text
    let processed_prompt = prompt.replace("${output}", transcription);
    debug!("Processed prompt length: {} chars", processed_prompt.len());

    match crate::llm_client::send_chat_completion(
        &provider,
        api_key,
        &model,
        processed_prompt,
        disable_reasoning,
    )
    .await
    {
        Ok(Some(content)) => {
            let content = strip_invisible_chars(strip_think_block(&content));
            debug!(
                "LLM post-processing succeeded for provider '{}'. Output length: {} chars",
                provider.id,
                content.len()
            );
            Some(content)
        }
        Ok(None) => {
            error!("LLM API response has no content");
            None
        }
        Err(e) => {
            error!(
                "LLM post-processing failed for provider '{}': {}. Falling back to original transcription.",
                provider.id,
                e
            );
            None
        }
    }
}

async fn maybe_convert_chinese_variant(
    effective_language: &str,
    transcription: &str,
) -> Option<String> {
    // Gate on the language the model actually transcribed in (the effective
    // language), not the persisted intent. A leftover zh-Hans/zh-Hant intent
    // from a previously selected model must not run OpenCC S2T/T2S over output a
    // non-Chinese model produced — that would silently rewrite any shared CJK
    // characters (e.g. Japanese kanji) in the result.
    let is_simplified = effective_language == "zh-Hans";
    let is_traditional = effective_language == "zh-Hant";

    if !is_simplified && !is_traditional {
        debug!("effective language is not Simplified or Traditional Chinese; skipping conversion");
        return None;
    }

    debug!(
        "Starting Chinese variant conversion using OpenCC for language: {}",
        effective_language
    );

    // Use OpenCC to convert based on selected language
    let config = if is_simplified {
        // Convert Traditional Chinese to Simplified Chinese
        BuiltinConfig::Tw2sp
    } else {
        // Convert Simplified Chinese to Traditional Chinese
        BuiltinConfig::S2tw
    };

    match OpenCC::from_config(config) {
        Ok(converter) => {
            let converted = converter.convert(transcription);
            debug!(
                "OpenCC translation completed. Input length: {}, Output length: {}",
                transcription.len(),
                converted.len()
            );
            Some(converted)
        }
        Err(e) => {
            error!("Failed to initialize OpenCC converter: {}. Falling back to original transcription.", e);
            None
        }
    }
}

pub(crate) struct ProcessedTranscription {
    pub final_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    /// FR-004-02: the deterministic text pipeline (`pipeline`) found a
    /// trailing spoken send command ("… enviar"/"… send") — send the submit
    /// key after insertion.
    pub press_enter: bool,
}

/// Resolve the persisted language *intent* into the language the currently-loaded
/// model will actually use — the same capability-aware coercion the transcription
/// paths apply (see [`crate::managers::model::effective_language`]). Post-processing
/// resolves it independently so it agrees with the language the transcription ran
/// in, without threading a value through the pipeline.
fn resolve_effective_language(app: &AppHandle, settings: &AppSettings) -> String {
    let tm = app.state::<Arc<TranscriptionManager>>();
    let model_manager = app.state::<Arc<ModelManager>>();
    let active_model = tm
        .get_current_model()
        .unwrap_or_else(|| settings.selected_model.clone());
    match model_manager.get_model_info(&active_model) {
        Some(info) => crate::managers::model::effective_language(
            &settings.selected_language,
            &info.supported_languages,
            info.supports_language_detection,
        ),
        None => settings.selected_language.clone(),
    }
}

pub(crate) async fn process_transcription_output(
    app: &AppHandle,
    transcription: &str,
    post_process: bool,
    accepts_submit: bool,
) -> ProcessedTranscription {
    process_transcription_output_in_language(app, transcription, post_process, None, accepts_submit)
        .await
}

/// `accepts_submit`: whether a trailing "enviar" is the send command. A note
/// has nowhere to send, so there the word is part of the text.
async fn process_transcription_output_in_language(
    app: &AppHandle,
    transcription: &str,
    post_process: bool,
    output_language: Option<&str>,
    accepts_submit: bool,
) -> ProcessedTranscription {
    let settings = get_settings(app);
    let voice_submit_phrases = if accepts_submit {
        settings.voice_submit_phrases.clone()
    } else {
        HashMap::new()
    };
    let mut final_text = transcription.to_string();
    let mut post_processed_text: Option<String> = None;
    let mut post_process_prompt: Option<String> = None;

    // Resolve the language the transcription actually ran in (the persisted
    // intent coerced against the loaded model's capabilities) so OpenCC keys off
    // the effective language rather than a possibly-stale intent.
    let effective_language = output_language
        .map(str::to_string)
        .unwrap_or_else(|| resolve_effective_language(app, &settings));
    if let Some(converted_text) =
        maybe_convert_chinese_variant(&effective_language, transcription).await
    {
        final_text = converted_text;
    }

    // F004 (T-035): deterministic text pipeline — normalize → voice commands
    // (incl. the trailing "enviar" send command → `press_enter`) → vocabulary
    // corrections → `light` cleanup. Pure and fast; fail-open like the rest
    // of post-processing so a pipeline bug can never eat a transcription.
    let mut press_enter = false;
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::pipeline::run(&crate::pipeline::PipelineInput {
            text: final_text.clone(),
            language: Some(effective_language.clone()),
            cleanup_level: settings.cleanup_level,
            cleanup_filler_words: settings.custom_filler_words.clone(),
            filler_removal_enabled: settings.filler_word_removal_enabled,
            custom_words: settings.custom_words.clone(),
            word_correction_threshold: settings.word_correction_threshold,
            voice_command_phrases: settings.voice_command_phrases.clone(),
            voice_submit_phrases,
            spoken_punctuation_enabled: settings.spoken_punctuation_enabled,
        })
    })) {
        Ok(output) => {
            final_text = output.text;
            press_enter = output.press_enter;
        }
        Err(_) => {
            error!("text pipeline panicked; keeping pre-pipeline text");
        }
    }

    if post_process {
        if let Some(processed_text) = post_process_transcription(app, &settings, &final_text).await
        {
            post_processed_text = Some(processed_text.clone());
            final_text = processed_text;

            if let Some(prompt_id) = &settings.post_process_selected_prompt_id {
                if let Some(prompt) = settings
                    .post_process_prompts
                    .iter()
                    .find(|prompt| &prompt.id == prompt_id)
                {
                    post_process_prompt = Some(prompt.prompt.clone());
                }
            }
        } else if final_text != transcription {
            post_processed_text = Some(final_text.clone());
        }
    } else if final_text != transcription {
        post_processed_text = Some(final_text.clone());
    }

    ProcessedTranscription {
        final_text,
        post_processed_text,
        post_process_prompt,
        press_enter,
    }
}

impl ShortcutAction for TranscribeAction {
    fn clear_session(&self) {
        crate::dictation_origin::clear();
        *self
            .translation_session
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        self.start_with_epoch(app, binding_id, shortcut_str, None);
    }
    fn start_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        _shortcut_str: &str,
        epoch: Option<u64>,
    ) {
        let start_time = Instant::now();
        debug!("TranscribeAction::start called for binding: {}", binding_id);

        // Load model in the background
        let tm = app.state::<Arc<TranscriptionManager>>();
        let rm = app.state::<Arc<AudioRecordingManager>>();

        self.clear_session();
        let mut settings = get_settings(app);
        let is_translation = binding_id == "transcribe_translate";
        if is_translation {
            if crate::meeting::session::meeting_recording_active() {
                emit_translation_error(app, "translation_meeting_active");
                return;
            }
            if settings.paste_method == crate::settings::PasteMethod::ExternalScript {
                emit_translation_error(app, "translation_insertion_unsupported");
                return;
            }
            settings = crate::managers::transcription::translation::translation_settings(&settings);
            let mm = app.state::<Arc<ModelManager>>();
            let info = mm.get_model_info(&settings.selected_model);
            let validated = crate::managers::transcription::translation::validate_translation_model(
                info.is_some(),
                info.as_ref().is_some_and(|m| {
                    matches!(
                        m.engine_type,
                        crate::managers::model::EngineType::TranscribeCpp
                    )
                }),
                info.as_ref().is_some_and(|m| m.supports_translation),
                mm.get_model_path(&settings.selected_model).is_ok(),
            );
            if let Err(error_type) = validated {
                emit_translation_error(app, error_type);
                return;
            }
            *self
                .translation_session
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some((
                settings.clone(),
                crate::insertion::probe_foreground_target(),
            ));
        }

        // Load ASR model and VAD model in parallel. The ASR load is only
        // *staged* here: `is_loading` is already marked (so `start_stream` and
        // `transcribe` wait correctly), but the heavy load job runs only after
        // the microphone opens — see the `try_start_recording` block below.
        let kickoff_started = Instant::now();
        let staged_load = match tm.stage_model_load_for(&settings.selected_model) {
            Some(staged) => staged,
            None => {
                self.clear_session();
                emit_translation_error(app, "translation_model_loading");
                return;
            }
        };
        let rm_clone = Arc::clone(&rm);
        std::thread::spawn(move || {
            if let Err(e) = rm_clone.preload_vad() {
                debug!("VAD pre-load failed: {}", e);
            }
        });
        let kickoff_elapsed = kickoff_started.elapsed();

        // Don't open the mic if nothing can transcribe the recording; the load
        // kicked off above fails and reports why.
        if !tm.is_model_loaded() {
            let selected_model = settings.selected_model.clone();
            if let Err(e) = app
                .state::<Arc<ModelManager>>()
                .get_model_path(&selected_model)
            {
                warn!("Not starting recording: no model can transcribe it ({})", e);
                self.clear_session();
                return;
            }
        }

        // Capture the destination before opening the microphone. The
        // coordinator serializes captures; queued pipelines own their origin.
        crate::dictation_origin::remember_foreground(binding_id);
        let binding_id = binding_id.to_string();
        let tray_started = Instant::now();
        set_tray_state(app, TrayIconState::Recording);
        let tray_elapsed = tray_started.elapsed();

        // Get the microphone mode to determine audio feedback timing
        let plan_started = Instant::now();
        let is_always_on = settings.always_on_microphone;

        let selected_model_info = app
            .state::<Arc<ModelManager>>()
            .get_model_info(&settings.selected_model);

        // Use the app-facing model capability as the single pre-recording source
        // for live streaming decisions. Unknown support is represented as false
        // until the model registry is updated by discovery or runtime load.
        // Load state is deliberately not an input: `start_stream` waits for an
        // in-flight load and queues frames meanwhile, so gating on "already
        // loaded" only made the live card vanish after an idle unload.
        let model_supports_streaming = live_stream_planned(
            is_translation,
            selected_model_info.as_ref().map(|m| m.supports_streaming),
        );
        let vad_policy = if !settings.vad_enabled {
            VadPolicy::Disabled
        } else if model_supports_streaming {
            VadPolicy::Streaming
        } else {
            VadPolicy::Offline
        };
        if model_supports_streaming {
            tm.start_stream();
        }
        let plan_elapsed = plan_started.elapsed();

        // Sizing the overlay follows the same advertised capability. A model that
        // doesn't stream (or whose capability is not known yet) gets the compact
        // pill instead of an oversized transparent live window.
        let overlay_started = Instant::now();
        match settings.overlay_style {
            OverlayStyle::Live if model_supports_streaming => utils::show_streaming_overlay(app),
            OverlayStyle::Live | OverlayStyle::Minimal => show_recording_overlay(app),
            OverlayStyle::None => {} // show_overlay_state no-ops on None anyway
        }
        // Everything above runs before capture can begin, so each span here is
        // added keypress->capture latency.
        debug!(
            "start-path pre-recording steps: model_kickoff={:?} tray={:?} settings+stream_plan={:?} overlay={:?}",
            kickoff_elapsed,
            tray_elapsed,
            plan_elapsed,
            overlay_started.elapsed()
        );
        debug!("Microphone mode - always_on: {}", is_always_on);

        // The microphone opens before the staged model load runs: the load's
        // CPU burst (GGUF mmap, Metal init, ORT session) starves CoreAudio
        // bring-up for seconds on a cold start, and speech spoken while the
        // mic stream was still opening is unrecoverable — a release queued
        // behind that blocked start used to classify as "nada ouvido" (T-114).
        // The load runs under held speech instead; `transcribe` waits on the
        // load condvar.
        let mut recording_error: Option<String> = None;
        let recording_start_time = Instant::now();
        let capture = if binding_id == "assistant" {
            let Some(capture) = crate::assistant::start_reserved_dictation(app, epoch, || {
                rm.try_start_recording(&binding_id, vad_policy)
            }) else {
                tm.cancel_stream();
                return;
            };
            capture
        } else {
            rm.try_start_recording(&binding_id, vad_policy)
        };

        // Capture is armed (or failed) — run the staged model load now.
        if let StagedModelLoad::Pending(run) = staged_load {
            std::thread::spawn(run);
        }
        match capture {
            Ok(readiness) => {
                debug!(
                    "Recording request accepted in {:?}; waiting for first microphone samples",
                    recording_start_time.elapsed()
                );
                // FR-012-12: the `assistant` binding's session output is
                // claimed for the panel — `stop` skips `paste_for_session`
                // and auto-sends the final text to the provider.
                crate::assistant::maybe_claim_dictation(app, &binding_id);
                let generation = readiness.generation();
                let app_clone = app.clone();
                let rm_clone = Arc::clone(&rm);
                std::thread::spawn(move || {
                    if !readiness.wait() {
                        debug!("Microphone readiness wait ended without receiving samples");
                        return;
                    }

                    // Development-only preview hook for evaluating the brief
                    // arming animation on hardware that normally starts too fast
                    // to make it visible.
                    #[cfg(debug_assertions)]
                    if let Ok(delay_ms) = std::env::var("TRANSCREVE_DEBUG_MIC_READY_DELAY_MS")
                        .unwrap_or_default()
                        .parse::<u64>()
                    {
                        let delay_ms = delay_ms.min(10_000);
                        if delay_ms > 0 {
                            debug!("Delaying microphone-ready cue by {delay_ms}ms for UI preview");
                            std::thread::sleep(Duration::from_millis(delay_ms));
                        }
                    }

                    if !rm_clone.is_recording_readiness_current(generation) {
                        debug!("Microphone became ready for an inactive recording");
                        return;
                    }

                    debug!("Microphone is receiving samples; recording is ready");
                    utils::emit_recording_ready(&app_clone);

                    // The start chime is a readiness cue, so it must follow the
                    // first real input callback rather than Stream::play() or a
                    // fixed delay. The helper returns immediately when feedback
                    // is disabled; mute still follows the same readiness point.
                    if rm_clone.is_recording_readiness_current(generation) {
                        play_feedback_sound_blocking(&app_clone, SoundType::Start);
                    }
                    if rm_clone.is_recording_readiness_current(generation) {
                        rm_clone.apply_mute();
                    }
                });
            }
            Err(e) => {
                debug!("Failed to start recording: {}", e);
                recording_error = Some(e);
            }
        }

        if recording_error.is_none() {
            // Dynamically register the cancel shortcut in a separate task to avoid deadlock
            shortcut::register_cancel_shortcut(app);
        } else {
            // Starting failed (for example due to blocked microphone permissions).
            // Revert UI state so we don't stay stuck in the recording overlay.
            self.clear_session();
            tm.cancel_stream();
            utils::hide_recording_overlay(app);
            set_tray_state(app, TrayIconState::Idle);
            if let Some(err) = recording_error {
                let error_type = if is_microphone_access_denied(&err) {
                    "microphone_permission_denied"
                } else if is_no_input_device_error(&err) {
                    "no_input_device"
                } else {
                    "unknown"
                };
                let _ = app.emit(
                    "recording-error",
                    RecordingErrorEvent {
                        error_type: error_type.to_string(),
                        detail: Some(err),
                    },
                );
            }
        }

        debug!(
            "TranscribeAction::start completed in {:?}",
            start_time.elapsed()
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        self.stop_with_epoch(app, binding_id, shortcut_str, None);
    }
    fn stop_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        _shortcut_str: &str,
        epoch: Option<u64>,
    ) {
        // Prevent a slow microphone from emitting a ready event or start chime
        // after the user has already requested stop.
        app.state::<Arc<AudioRecordingManager>>()
            .invalidate_recording_readiness();

        // Unregister the cancel shortcut when transcription stops
        shortcut::unregister_cancel_shortcut(app);

        let stop_time = Instant::now();
        debug!("TranscribeAction::stop called for binding: {}", binding_id);

        // FR-005-09: remember which window is focused now — the user just
        // finished dictating in it — so the insertion can detect a focus
        // change before the text arrives.
        crate::insertion::note_session_window();
        let origin = crate::dictation_origin::take(binding_id);

        let ah = app.clone();
        let rm = Arc::clone(&app.state::<Arc<AudioRecordingManager>>());
        let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
        let hm = Arc::clone(&app.state::<Arc<HistoryManager>>());

        set_tray_state(app, TrayIconState::Transcribing);
        // Stop should give immediate visual feedback. Live streaming can keep
        // the larger panel, but it still switches from listening to a working
        // spinner while the stream finalizes. Non-streaming paths use the
        // compact transcribing pill (None no-ops in show_*).
        let style = get_settings(app).overlay_style;
        // Capture this before finalizing the stream so every later working state
        // targets the same overlay that was shown for this transcription.
        let use_streaming_overlay = should_use_streaming_overlay(style, tm.is_streaming());
        if use_streaming_overlay {
            tm.emit_stream_working(StreamWorkKind::Transcribing);
        } else {
            show_transcribing_overlay(app);
        }

        // Unmute before playing audio feedback so the stop sound is audible
        rm.remove_mute();

        // Play audio feedback for recording stop
        play_feedback_sound(app, SoundType::Stop);

        let binding_id = binding_id.to_string(); // Clone binding_id for the async task
        let post_process = self.post_process;
        let translation_session = if binding_id == "transcribe_translate" {
            self.translation_session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
        } else {
            None
        };
        let is_translation = binding_id == "transcribe_translate";
        let is_note = binding_id == crate::voice_notes::VOICE_NOTE_BINDING;
        let history_mode = if is_note {
            crate::voice_notes::HISTORY_MODE
        } else {
            "dictation"
        };
        let translation_settings = translation_session
            .as_ref()
            .map(|(settings, _)| settings.clone());
        let translation_target = translation_session.map(|(_, target)| target);
        // FR-012-12: a dictation claimed by the assistant panel never gets
        // the LLM cleanup pass and never reaches `paste_for_session` — the
        // final text is sent to the provider (`Send`) or dropped entirely
        // when the panel was closed mid-dictation (`Drop`).
        let (dictation_route, dictation_epoch) = if binding_id == "assistant" {
            crate::assistant::take_dictation_route_with_epoch(app, &binding_id, epoch)
        } else {
            (crate::assistant::DictationRoute::Normal, 0)
        };
        let dictation_route = if binding_id == "assistant"
            && matches!(dictation_route, crate::assistant::DictationRoute::Normal)
        {
            crate::assistant::DictationRoute::Drop
        } else {
            dictation_route
        };
        let routed_to_assistant =
            !matches!(dictation_route, crate::assistant::DictationRoute::Normal);
        let post_process = post_process && !routed_to_assistant;
        let cancel_generation = rm.cancel_generation();
        // The session the pipeline is about to work: its id rides on
        // `session://result` and its capture start feeds `duration_ms` and
        // the FR-002-14 minimum-duration discard.
        let session = app
            .try_state::<TranscriptionCoordinator>()
            .and_then(|c| c.current_session());

        tauri::async_runtime::spawn(async move {
            let mut finish = FinishGuard::new(ah.clone(), Arc::clone(&tm));
            debug!(
                "Starting async transcription task for binding: {}",
                binding_id
            );

            let stop_recording_time = Instant::now();
            if let Some(outcome) = rm.stop_recording(&binding_id, cancel_generation) {
                debug!(
                    "Recording stopped and clip retrieved in {:?}",
                    stop_recording_time.elapsed()
                );

                if rm.was_cancelled_since(cancel_generation) {
                    debug!("Transcription operation cancelled after recording stop");
                    tm.cancel_stream();
                    utils::hide_recording_overlay(&ah);
                    set_tray_state(&ah, TrayIconState::Idle);
                    finish.report(PipelineOutcome::Cancelled);
                    return;
                }

                // FR-002-14 / FR-003-11: "nada ouvido" — a clip under ~300 ms
                // of captured audio, or one the VAD left with no speech, is
                // discarded before any provider call, history entry, or paste;
                // the Flow Bar flashes feedback instead (auto-hiding shortly).
                let samples = match outcome {
                    StopOutcome::NothingHeard {
                        captured_samples,
                        voiced_samples,
                    } => {
                        debug!(
                            "Discarding 'nada ouvido' session: captured={}ms voiced={}ms",
                            captured_samples / 16,
                            voiced_samples.map(|v| v / 16).unwrap_or(0)
                        );
                        // Tear down any streaming worker so its channel doesn't
                        // leak and block the next start_stream.
                        tm.cancel_stream();
                        utils::show_nothing_heard_overlay(&ah);
                        set_tray_state(&ah, TrayIconState::Idle);
                        finish.report(PipelineOutcome::Empty);
                        return;
                    }
                    StopOutcome::Ready(samples) => samples,
                };

                {
                    // Save WAV concurrently with transcription
                    let sample_count = samples.len();
                    let file_name = format!("transcreve-ai-{}.wav", chrono::Utc::now().timestamp());
                    let wav_path = hm.recordings_dir().join(&file_name);
                    let wav_path_for_verify = wav_path.clone();
                    let samples_for_wav = samples.clone();
                    let wav_handle = tauri::async_runtime::spawn_blocking(move || {
                        crate::audio_toolkit::save_wav_file(&wav_path, &samples_for_wav)
                    });

                    // Transcribe concurrently with WAV save. If a live stream was
                    // running, finalize it and use its text (all audio was already
                    // fed to the stream); otherwise batch-transcribe the samples.
                    let transcription_time = Instant::now();
                    let transcription_result = if is_translation {
                        match translation_settings.clone() {
                            Some(settings) => tm.transcribe_with_settings(samples, Some(settings)),
                            None => Err(anyhow::anyhow!("translation_model_required")),
                        }
                    } else {
                        match tm.finalize_stream() {
                            // A finalized stream with usable text wins. An empty result
                            // (no active stream, produced nothing, or a finalize error
                            // after the engine was returned) falls back to a full batch
                            // transcription of the same audio. A finalize timeout is
                            // surfaced instead — the worker may still hold the engine,
                            // so a batch fallback would contend with it.
                            Ok(Some(text)) if !text.trim().is_empty() => Ok(text),
                            Ok(_) => tm.transcribe(samples),
                            Err(err) => Err(err),
                        }
                    };

                    // Await WAV save and verify
                    let wav_saved = match wav_handle.await {
                        Ok(Ok(())) => {
                            match crate::audio_toolkit::verify_wav_file(
                                &wav_path_for_verify,
                                sample_count,
                            ) {
                                Ok(()) => true,
                                Err(e) => {
                                    error!("WAV verification failed: {}", e);
                                    false
                                }
                            }
                        }
                        Ok(Err(e)) => {
                            error!("Failed to save WAV file: {}", e);
                            false
                        }
                        Err(e) => {
                            error!("WAV save task panicked: {}", e);
                            false
                        }
                    };

                    if rm.was_cancelled_since(cancel_generation) {
                        debug!("Transcription operation cancelled before output handling");
                        utils::hide_recording_overlay(&ah);
                        set_tray_state(&ah, TrayIconState::Idle);
                        finish.report(PipelineOutcome::Cancelled);
                        return;
                    }

                    let mut settings = get_settings(&ah);
                    if is_translation {
                        settings.selected_language = "en".to_string();
                        settings.dictation_provider_id = None;
                    }
                    let session_duration_ms = session
                        .as_ref()
                        .map(|s| s.capture_started_at.elapsed().as_millis() as i64)
                        .unwrap_or_default();

                    match transcription_result {
                        Ok(transcription) => {
                            debug!(
                                "Transcription completed in {:?}: '{}'",
                                transcription_time.elapsed(),
                                utils::redact_text(&transcription)
                            );

                            // Raw text exists — Transcribing → Processing
                            // (FR-002-09), even when no post-processing runs.
                            if let Some(c) = ah.try_state::<TranscriptionCoordinator>() {
                                c.notify_pipeline_phase(PipelinePhase::Processing);
                            }

                            // FR-002-17 / AC-002-10 + F004 (T-035): the
                            // deterministic text pipeline (normalization,
                            // voice commands incl. the trailing "enviar" →
                            // `press_enter`, vocabulary, `light` cleanup)
                            // runs inside `process_transcription_output`, so
                            // history keeps the raw dictation and the submit
                            // flag comes back in `processed`.

                            if post_process {
                                if use_streaming_overlay {
                                    tm.emit_stream_working(StreamWorkKind::Polishing);
                                } else {
                                    show_processing_overlay(&ah);
                                }
                            }
                            let Some(processed) = complete_unless_cancelled(
                                process_transcription_output_in_language(
                                    &ah,
                                    &transcription,
                                    post_process,
                                    is_translation.then_some("en"),
                                    !is_note,
                                ),
                                || rm.was_cancelled_since(cancel_generation),
                            )
                            .await
                            else {
                                debug!("Transcription operation cancelled during output handling");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Cancelled);
                                return;
                            };

                            if rm.was_cancelled_since(cancel_generation) {
                                debug!("Transcription operation cancelled before paste");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Cancelled);
                                return;
                            }

                            // Save the provisional history row when the WAV
                            // was kept; a note's text is kept either way, as
                            // nothing was typed anywhere else. `inserted` is the optimistic default —
                            // the row is patched with the real insertion
                            // outcome after the attempt below (FR-005-11), or
                            // overwritten on the cancelled/empty paths.
                            let history_entry_id = if wav_saved || is_note {
                                match hm.save_session_entry(SessionEntry {
                                    file_name: wav_saved.then(|| file_name.clone()),
                                    origin: origin.clone(),
                                    raw_text: transcription.clone(),
                                    post_processed_text: processed.post_processed_text.clone(),
                                    post_process_prompt: processed.post_process_prompt.clone(),
                                    post_process_requested: post_process,
                                    mode: history_mode.to_string(),
                                    status: "inserted".to_string(),
                                    error_code: None,
                                    duration_ms: session_duration_ms,
                                    language: Some(settings.selected_language.clone()),
                                    // `stt_provider_id` REFERENCES providers(id)
                                    // — `local_model:*` pseudo-ids (v1
                                    // selection) are not table keys and would
                                    // break the FK; only real provider ids
                                    // persist.
                                    stt_provider_id: crate::stt::selection::provider_row_id(
                                        settings.dictation_provider_id.as_deref(),
                                    ),
                                }) {
                                    Ok(entry) => Some(entry.id),
                                    Err(err) => {
                                        error!("Failed to save history entry: {}", err);
                                        None
                                    }
                                }
                            } else {
                                None
                            };

                            if processed.final_text.is_empty()
                                || (is_note && processed.final_text.trim().is_empty())
                            {
                                // Nothing was produced to deliver — the row
                                // keeps its WAV but cannot claim `inserted`.
                                if let Some(id) = history_entry_id {
                                    if let Err(err) = hm.update_session_status(
                                        id,
                                        "failed",
                                        Some("empty_transcription"),
                                    ) {
                                        error!("Failed to update history entry: {}", err);
                                    }
                                }
                                if is_note {
                                    // F007: no text field stays empty in
                                    // front of the user to tell them nothing
                                    // was understood.
                                    utils::show_nothing_heard_overlay(&ah);
                                } else {
                                    utils::hide_recording_overlay(&ah);
                                }
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Empty);
                            } else if is_note {
                                // FR-007-02: the text becomes a note; nothing
                                // is typed and the clipboard stays as it was.
                                let final_text = processed.final_text;
                                let failure = crate::voice_notes::deliver(&ah, &final_text)
                                    .inspect_err(|err| error!("Failed to save voice note: {err}"))
                                    .err()
                                    .map(|_| crate::voice_notes::SAVE_FAILED);
                                let status = if failure.is_some() {
                                    "failed"
                                } else {
                                    crate::voice_notes::SAVED_STATUS
                                };
                                if let Some(id) = history_entry_id {
                                    if let Err(err) = hm.update_session_status(id, status, failure)
                                    {
                                        error!("Failed to update history entry: {}", err);
                                    }
                                }
                                let _ = ah.emit(
                                    SESSION_RESULT_EVENT,
                                    SessionResultEvent {
                                        session_id: session
                                            .as_ref()
                                            .map(|s| s.id.clone())
                                            .unwrap_or_default(),
                                        final_text,
                                        inserted: false,
                                        insertion_status: Some(status.to_string()),
                                        insertion_method: None,
                                        insertion_fallback: None,
                                        insert_ms: None,
                                    },
                                );
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(match failure {
                                    Some(code) => PipelineOutcome::Failed(code.to_string()),
                                    None => PipelineOutcome::Done,
                                });
                            } else if matches!(
                                dictation_route,
                                crate::assistant::DictationRoute::Drop
                            ) {
                                // FR-012-12: the panel was closed mid-
                                // dictation — closing is the abort gesture,
                                // so the transcript is dropped. It must
                                // never fall through to `paste_for_session`
                                // (that would leak an assistant-bound
                                // dictation into a random focused app).
                                debug!("Assistant dictation dropped: panel closed mid-dictation");
                                if let Some(id) = history_entry_id {
                                    if let Err(err) =
                                        hm.update_session_status(id, "cancelled", None)
                                    {
                                        error!("Failed to mark history entry cancelled: {}", err);
                                    }
                                }
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Cancelled);
                            } else if routed_to_assistant {
                                // FR-012-12/13: the dictation belongs to the
                                // assistant panel — the final text is sent
                                // straight to the provider (second hotkey
                                // press = dictate end = send); nothing is
                                // pasted into another app.
                                let final_text = processed.final_text;
                                if let Err(err) = crate::assistant::send_dictation(
                                    &ah,
                                    &final_text,
                                    dictation_epoch,
                                ) {
                                    warn!("assistant auto-send failed: {err}");
                                }
                                if let Some(id) = history_entry_id {
                                    if let Err(err) = hm.update_session_status(id, "routed", None) {
                                        error!("Failed to mark history entry routed: {}", err);
                                    }
                                }
                                let _ = ah.emit(
                                    SESSION_RESULT_EVENT,
                                    SessionResultEvent {
                                        session_id: session
                                            .as_ref()
                                            .map(|s| s.id.clone())
                                            .unwrap_or_default(),
                                        final_text,
                                        inserted: false,
                                        // Not an insertion — the text went
                                        // to the assistant panel.
                                        insertion_status: Some("routed".to_string()),
                                        insertion_method: None,
                                        insertion_fallback: None,
                                        insert_ms: None,
                                    },
                                );
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Done);
                            } else {
                                let ah_clone = ah.clone();
                                let hm_for_paste = Arc::clone(&hm);
                                let paste_time = Instant::now();
                                let final_text = processed.final_text;
                                let rm_for_paste = Arc::clone(&rm);
                                // Final text exists — Processing → Inserting
                                // (FR-002-09).
                                if let Some(c) = ah.try_state::<TranscriptionCoordinator>() {
                                    c.notify_pipeline_phase(PipelinePhase::Inserting);
                                }
                                let session_id =
                                    session.as_ref().map(|s| s.id.clone()).unwrap_or_default();
                                // `clipboard_only` never injects, so the
                                // auto-submit key can't have been sent by the
                                // insertion. Every other method counts as
                                // "inserting" for the double-submit check.
                                let method_inserts =
                                    settings.insertion_method != InsertionMethod::ClipboardOnly;
                                // The auto-submit setting already sends the
                                // submit key after every insertion; the
                                // spoken "enviar" only needs its own send
                                // when that setting is off.
                                let need_spoken_submit = processed.press_enter
                                    && !(settings.auto_submit && method_inserts);
                                // Keep the pipeline lease until native insertion completes;
                                // the queue must not start another capture before delivery.
                                finish.report(PipelineOutcome::Failed(
                                    "insertion_dispatch_failed".to_string(),
                                ));
                                ah.run_on_main_thread(move || {
                                    let mut finish = finish;
                                    finish.report(PipelineOutcome::Done);
                                    if rm_for_paste.was_cancelled_since(cancel_generation) {
                                        finish.report(PipelineOutcome::Cancelled);
                                        debug!("Transcription operation cancelled before paste");
                                        if let Some(id) = history_entry_id {
                                            if let Err(e) = hm_for_paste.update_session_status(
                                                id,
                                                "cancelled",
                                                None,
                                            ) {
                                                error!(
                                                    "Failed to mark history entry cancelled: {e}"
                                                );
                                            }
                                        }
                                        utils::hide_recording_overlay(&ah_clone);
                                        set_tray_state(&ah_clone, TrayIconState::Idle);
                                        return;
                                    }

                                    // Translation keeps the target from activation. A focus
                                    // change fails before any clipboard write or injected key.
                                    if translation_target.as_ref().is_some_and(|target| {
                                        !crate::managers::transcription::translation::translation_delivery_allowed(
                                            rm_for_paste.was_cancelled_since(cancel_generation), target.probed, target.has_window, target.window_id,
                                            crate::insertion::probe_foreground_target().window_id,
                                        )
                                    }) {
                                        if let Some(id) = history_entry_id {
                                            let _ = hm_for_paste.update_session_status(id, "failed", Some("translation_target_changed"));
                                        }
                                        finish.report(PipelineOutcome::Failed("translation_target_changed".to_string()));
                                        emit_translation_error(&ah_clone, "translation_target_changed");
                                        utils::hide_recording_overlay(&ah_clone);
                                        set_tray_state(&ah_clone, TrayIconState::Idle);
                                        return;
                                    }
                                    let can_deliver = || {
                                        if rm_for_paste.was_cancelled_since(cancel_generation) {
                                            return Err("cancelled".to_string());
                                        }
                                        if translation_target.as_ref().is_some_and(|target| !crate::managers::transcription::translation::translation_delivery_allowed(false, target.probed, target.has_window, target.window_id, crate::insertion::probe_foreground_target().window_id)) {
                                            return Err("translation_target_changed".to_string());
                                        }
                                        Ok(())
                                    };
                                    let report = if is_translation {
                                        crate::clipboard::paste_for_translation(final_text.clone(), ah_clone.clone(), &can_deliver)
                                    } else {
                                        utils::paste_for_session(final_text.clone(), ah_clone.clone())
                                    };
                                    let inserted = report.status == InsertionStatus::Inserted;
                                    if report.status == InsertionStatus::Failed {
                                        finish.report(if rm_for_paste.was_cancelled_since(cancel_generation) { PipelineOutcome::Cancelled } else { PipelineOutcome::Failed(report.error.clone().unwrap_or_else(|| "insertion_failed".to_string())) });
                                        error!(
                                            "Failed to insert transcription: {}",
                                            report.error.as_deref().unwrap_or("unknown error")
                                        );
                                        if is_translation && !rm_for_paste.was_cancelled_since(cancel_generation) {
                                            emit_translation_error(&ah_clone, report.error.as_deref().unwrap_or("translation_failed"));
                                        }
                                        let _ = ah_clone.emit("paste-error", ());
                                    } else {
                                        debug!(
                                            "Text delivered in {:?} via {} (requested {:?})",
                                            paste_time.elapsed(),
                                            report.plan.method_name(),
                                            report.requested,
                                        );
                                        if need_spoken_submit && (!is_translation || can_deliver().is_ok()) {
                                            // FR-002-17: the spoken
                                            // "enviar" submits after the
                                            // insertion (AC-002-10).
                                            let submit_result = if is_translation {
                                                crate::clipboard::send_auto_submit_key_guarded(&ah_clone, &can_deliver)
                                            } else {
                                                crate::clipboard::send_auto_submit_key(&ah_clone)
                                            };
                                            if let Err(e) = submit_result {
                                                warn!(
                                                    "Voice 'send' command: auto-submit failed: {e}"
                                                );
                                            }
                                        }
                                    }

                                    // FR-005-11: patch the provisional row
                                    // with the real outcome, method and
                                    // `insert_ms`.
                                    if let Some(id) = history_entry_id {
                                        if let Err(e) =
                                            hm_for_paste.record_insertion_outcome(id, &report)
                                        {
                                            error!("Failed to record insertion outcome: {e}");
                                        }
                                        if is_translation && rm_for_paste.was_cancelled_since(cancel_generation) {
                                            let _ = hm_for_paste.update_session_status(id, "cancelled", None);
                                        }
                                    }

                                    let _ = ah_clone.emit(
                                        SESSION_RESULT_EVENT,
                                        SessionResultEvent {
                                            session_id,
                                            final_text,
                                            inserted,
                                            insertion_status: Some(
                                                report.status.as_str().to_string(),
                                            ),
                                            insertion_method: Some(
                                                report.plan.method_name().to_string(),
                                            ),
                                            insertion_fallback: report
                                                .clipboard_only_reason
                                                .map(|r| r.as_str().to_string()),
                                            insert_ms: Some(report.elapsed.as_millis() as u64),
                                        },
                                    );
                                    utils::hide_recording_overlay(&ah_clone);
                                    set_tray_state(&ah_clone, TrayIconState::Idle);
                                })
                                .unwrap_or_else(|e| {
                                    error!("Failed to run paste on main thread: {:?}", e);
                                    utils::hide_recording_overlay(&ah);
                                    set_tray_state(&ah, TrayIconState::Idle);
                                });
                            }
                        }
                        Err(err) => {
                            if rm.was_cancelled_since(cancel_generation) {
                                debug!(
                                    "Transcription operation cancelled after transcription error"
                                );
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                finish.report(PipelineOutcome::Cancelled);
                                return;
                            }

                            error!("Transcription failed: {}", err);
                            // Surface the failure to the UI (toast). The full
                            // message is also in transcreve-ai.log via the line above.
                            let _ = ah.emit("transcription-error", err.to_string());
                            if is_translation {
                                let message = err.to_string();
                                let code = if message.starts_with("translation_") {
                                    message.as_str()
                                } else {
                                    "translation_failed"
                                };
                                emit_translation_error(&ah, code);
                            }
                            // AC-002-09 / FR-002-18: keep the WAV and record
                            // the session as `failed` with its error so
                            // history can offer "Tentar novamente".
                            if wav_saved {
                                if let Err(save_err) = hm.save_session_entry(SessionEntry {
                                    file_name: Some(file_name.clone()),
                                    origin: origin.clone(),
                                    raw_text: String::new(),
                                    post_processed_text: None,
                                    post_process_prompt: None,
                                    post_process_requested: post_process,
                                    mode: history_mode.to_string(),
                                    status: "failed".to_string(),
                                    error_code: Some(short_error(&err)),
                                    duration_ms: session_duration_ms,
                                    language: Some(settings.selected_language.clone()),
                                    stt_provider_id: crate::stt::selection::provider_row_id(
                                        settings.dictation_provider_id.as_deref(),
                                    ),
                                }) {
                                    error!("Failed to save failed history entry: {}", save_err);
                                }
                            }
                            let _ = ah.emit(
                                SESSION_RESULT_EVENT,
                                SessionResultEvent {
                                    session_id: session
                                        .as_ref()
                                        .map(|s| s.id.clone())
                                        .unwrap_or_default(),
                                    final_text: String::new(),
                                    inserted: false,
                                    // No insertion was attempted — the
                                    // failure happened upstream (STT).
                                    insertion_status: None,
                                    insertion_method: None,
                                    insertion_fallback: None,
                                    insert_ms: None,
                                },
                            );
                            utils::hide_recording_overlay(&ah);
                            set_tray_state(&ah, TrayIconState::Idle);
                            finish.report(PipelineOutcome::Failed(short_error(&err)));
                        }
                    }
                }
            } else {
                debug!("No samples retrieved from recording stop");
                // Tear down any streaming worker so its channel doesn't leak.
                tm.cancel_stream();
                utils::hide_recording_overlay(&ah);
                set_tray_state(&ah, TrayIconState::Idle);
                finish.report(PipelineOutcome::Cancelled);
            }
        });

        debug!(
            "TranscribeAction::stop completed in {:?}",
            stop_time.elapsed()
        );
    }
}

// Paste-Last Action (FR-002-19): re-insert the `final_text` of the most
// recent delivered session (inserted / copied).
struct PasteLastAction;

impl ShortcutAction for PasteLastAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        let hm = app.state::<Arc<HistoryManager>>();
        match hm.get_latest_completed_entry() {
            Ok(Some(entry)) => {
                let text = entry
                    .post_processed_text
                    .unwrap_or(entry.transcription_text);
                if text.trim().is_empty() {
                    debug!("Paste-last requested but the last entry has no text");
                    return;
                }
                let ah = app.clone();
                let ah_for_paste = ah.clone();
                if let Err(e) = ah.run_on_main_thread(move || {
                    let report = utils::paste(text, ah_for_paste.clone());
                    if report.status == InsertionStatus::Failed {
                        error!(
                            "Failed to re-paste last transcription: {}",
                            report.error.as_deref().unwrap_or("unknown error")
                        );
                        let _ = ah_for_paste.emit("paste-error", ());
                    }
                }) {
                    error!("Failed to schedule paste-last: {:?}", e);
                }
            }
            Ok(None) => debug!("Paste-last requested but history is empty"),
            Err(e) => warn!("Failed to look up last transcription: {}", e),
        }
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on release for paste-last
    }
}

// Assistant Action (FR-012-10/12/13): a dictation-family binding. The press
// opens the panel and starts a capture whose output is claimed for the
// assistant (routed, never pasted); the next press ends the dictation and
// auto-sends the transcript to the provider. Tap/hold semantics come from
// the coordinator's activation modes, like every transcribe binding.
struct AssistantAction;

impl ShortcutAction for AssistantAction {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        self.start_with_epoch(app, binding_id, shortcut_str, None);
    }
    fn start_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        shortcut_str: &str,
        epoch: Option<u64>,
    ) {
        TranscribeAction {
            post_process: false,
            translation_session: Mutex::new(None),
        }
        .start_with_epoch(app, binding_id, shortcut_str, epoch);
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        self.stop_with_epoch(app, binding_id, shortcut_str, None);
    }
    fn stop_with_epoch(
        &self,
        app: &AppHandle,
        binding_id: &str,
        shortcut_str: &str,
        epoch: Option<u64>,
    ) {
        TranscribeAction {
            post_process: false,
            translation_session: Mutex::new(None),
        }
        .stop_with_epoch(app, binding_id, shortcut_str, epoch);
    }
}

// Meeting Toggle Action (T-115): the `meeting_toggle` binding's press edge —
// the same start/stop funnel as the tray's "Iniciar/Parar reunião" and the
// Flow Bar ◉ button (`toggle_meeting_from_surface` emits the refusal toasts
// itself). A toggle action: `stop` is a no-op so a key release can't undo
// the press.
struct MeetingToggleAction;

impl ShortcutAction for MeetingToggleAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        crate::toggle_meeting_from_surface(app);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on release — the press already toggled the meeting.
    }
}

// Cancel Action
struct CancelAction;

impl ShortcutAction for CancelAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        utils::cancel_current_operation(app);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on stop for cancel
    }
}

// Test Action
struct TestAction;

impl ShortcutAction for TestAction {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Started - {} (App: {})", // Changed "Pressed" to "Started" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Stopped - {} (App: {})", // Changed "Released" to "Stopped" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }
}

// Static Action Map
pub static ACTION_MAP: Lazy<HashMap<String, Arc<dyn ShortcutAction>>> = Lazy::new(|| {
    let mut map = HashMap::new();
    map.insert(
        "transcribe".to_string(),
        Arc::new(TranscribeAction {
            post_process: false,
            translation_session: Mutex::new(None),
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "transcribe_with_post_process".to_string(),
        Arc::new(TranscribeAction {
            post_process: true,
            translation_session: Mutex::new(None),
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "transcribe_translate".to_string(),
        Arc::new(TranscribeAction {
            post_process: false,
            translation_session: Mutex::new(None),
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        crate::voice_notes::VOICE_NOTE_BINDING.to_string(),
        Arc::new(TranscribeAction {
            post_process: false,
            translation_session: Mutex::new(None),
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "cancel".to_string(),
        Arc::new(CancelAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "paste_last".to_string(),
        Arc::new(PasteLastAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "assistant".to_string(),
        Arc::new(AssistantAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "meeting_toggle".to_string(),
        Arc::new(MeetingToggleAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "test".to_string(),
        Arc::new(TestAction) as Arc<dyn ShortcutAction>,
    );
    map
});

#[cfg(test)]
mod tests {
    use super::{
        complete_unless_cancelled, is_blank_transcription, live_stream_planned,
        should_use_streaming_overlay, strip_think_block,
    };
    use crate::settings::OverlayStyle;
    use std::future;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn translation_error_notice_is_visible_without_action_or_raw_detail() {
        let notice = super::translation_error_notice("translation_model_incompatible");
        assert_eq!(notice.kind, "translated_dictation_error");
        assert_eq!(notice.message, "translation_model_incompatible");
        assert!(notice.action.is_none());
        assert!(notice.meeting_id.is_none());
    }

    #[test]
    fn translation_cancel_discards_snapshot_before_next_session() {
        use super::{ShortcutAction, TranscribeAction};
        let mut stored = crate::settings::get_default_settings();
        stored.translation_model_id = Some("medium".into());
        let action = TranscribeAction {
            post_process: false,
            translation_session: std::sync::Mutex::new(Some((
                crate::managers::transcription::translation::translation_settings(&stored),
                crate::insertion::ForegroundTarget::unprobed(),
            ))),
        };
        assert!(action.translation_session.lock().unwrap().is_some());
        action.clear_session();
        assert!(action.translation_session.lock().unwrap().is_none());
        assert!(super::ACTION_MAP.contains_key("transcribe_translate"));
        assert!(crate::transcription_coordinator::is_transcribe_binding(
            "transcribe_translate"
        ));
    }

    /// T-115: `meeting_toggle` dispatches straight to ACTION_MAP on press —
    /// it must not be a transcribe binding (the coordinator's dictation
    /// state machine doesn't own meeting sessions).
    #[test]
    fn meeting_toggle_maps_to_action_not_transcribe_pipeline() {
        assert!(super::ACTION_MAP.contains_key("meeting_toggle"));
        assert!(!crate::transcription_coordinator::is_transcribe_binding(
            "meeting_toggle"
        ));
    }

    #[test]
    fn blank_transcription_is_detected() {
        assert!(is_blank_transcription(""));
        assert!(is_blank_transcription("   "));
        assert!(is_blank_transcription("\t\n  \r\n"));
    }

    #[test]
    fn non_blank_transcription_is_kept() {
        assert!(!is_blank_transcription("hello"));
        assert!(!is_blank_transcription("  hello  "));
    }

    #[test]
    fn completed_operation_returns_its_output() {
        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::ready("done"),
            || false,
        ));

        assert_eq!(result, Some("done"));
    }

    #[test]
    fn pending_operation_stops_after_cancellation() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_for_thread = Arc::clone(&cancelled);
        let cancel_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancelled_for_thread.store(true, Ordering::Release);
        });

        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::pending::<()>(),
            || cancelled.load(Ordering::Acquire),
        ));

        cancel_thread.join().unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn leading_think_block_is_stripped() {
        assert_eq!(
            strip_think_block("<think>pondering...</think>Cleaned text."),
            "Cleaned text."
        );
        assert_eq!(
            strip_think_block("  \n<think>multi\nline</think>\n  Cleaned text."),
            "Cleaned text."
        );
    }

    #[test]
    fn content_without_think_block_is_unchanged() {
        assert_eq!(strip_think_block("Cleaned text."), "Cleaned text.");
        assert_eq!(
            strip_think_block("Mentions <think> mid-sentence."),
            "Mentions <think> mid-sentence."
        );
        // Unclosed block: leave untouched rather than guess
        assert_eq!(
            strip_think_block("<think>never closed"),
            "<think>never closed"
        );
    }

    #[test]
    fn live_overlay_uses_streaming_states_only_for_streaming_models() {
        assert!(should_use_streaming_overlay(OverlayStyle::Live, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::Live, false));
        assert!(!should_use_streaming_overlay(OverlayStyle::Minimal, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::None, true));
    }

    #[test]
    fn live_stream_is_planned_for_streaming_models_regardless_of_load_state() {
        assert!(live_stream_planned(false, Some(true)));
    }

    #[test]
    fn live_stream_is_not_planned_for_translation_or_non_streaming_models() {
        assert!(!live_stream_planned(true, Some(true)));
        assert!(!live_stream_planned(false, Some(false)));
        assert!(!live_stream_planned(false, None));
    }

    // AC-002-10 voice "send" command tests moved with the function into
    // `pipeline::voice_commands` (T-035).
}
