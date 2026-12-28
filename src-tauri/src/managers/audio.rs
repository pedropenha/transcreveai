use crate::audio_toolkit::{
    audio::FrameTap,
    list_input_devices,
    vad::{
        frames_for_duration_ms, EarshotVad, SmoothedVad, MIN_SPEECH_DURATION_MS,
        VAD_OFFLINE_HANGOVER_MS, VAD_ONSET_MS, VAD_PREFILL_MS, VAD_STREAMING_HANGOVER_MS,
    },
    AudioFrameCallback, AudioRecorder, RecordedClip, SileroVad, VadPolicy, VoiceActivityDetector,
};
use crate::helpers::clamshell;
use crate::managers::transcription::StreamRouter;
use crate::settings::{get_settings, write_settings, AppSettings, VadBackend};
use crate::utils;
use log::{debug, error, info, trace, warn};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
// `pub(crate)`: meeting live transcription (T-065) instantiates its own
// offline detector with the same tuned thresholds.
pub(crate) const SILERO_VAD_THRESHOLD: f32 = 0.3;
pub(crate) const EARSHOT_VAD_THRESHOLD: f32 = 0.5;

fn set_mute(mute: bool) {
    // Expected behavior:
    // - Windows: works on most systems using standard audio drivers.
    // - Linux: works on many systems (PipeWire, PulseAudio, ALSA),
    //   but some distros may lack the tools used.
    // - macOS: works on most standard setups via AppleScript.
    // If unsupported, fails silently.

    #[cfg(target_os = "windows")]
    {
        // SAFETY: COM is initialized on this thread first and never uninitialized here,
        // so each interface below is valid until its own drop releases it;
        // SetMute accepts a null event context.
        unsafe {
            use windows::Win32::{
                Media::Audio::{
                    eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
                    MMDeviceEnumerator,
                },
                System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
            };

            macro_rules! unwrap_or_return {
                ($expr:expr) => {
                    match $expr {
                        Ok(val) => val,
                        Err(_) => return,
                    }
                };
            }

            // Initialize the COM library for this thread.
            // If already initialized (e.g., by another library like Tauri), this does nothing.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let all_devices: IMMDeviceEnumerator =
                unwrap_or_return!(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL));
            let default_device =
                unwrap_or_return!(all_devices.GetDefaultAudioEndpoint(eRender, eMultimedia));
            let volume_interface = unwrap_or_return!(
                default_device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            );

            let _ = volume_interface.SetMute(mute, std::ptr::null());
        }
    }

    #[cfg(target_os = "linux")]
    {
        use std::process::Command;

        let mute_val = if mute { "1" } else { "0" };
        let amixer_state = if mute { "mute" } else { "unmute" };

        // Try multiple backends to increase compatibility
        // 1. PipeWire (wpctl)
        if Command::new("wpctl")
            .args(["set-mute", "@DEFAULT_AUDIO_SINK@", mute_val])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return;
        }

        // 2. PulseAudio (pactl)
        if Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", mute_val])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return;
        }

        // 3. ALSA (amixer)
        let _ = Command::new("amixer")
            .args(["set", "Master", amixer_state])
            .output();
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let script = format!(
            "set volume output muted {}",
            if mute { "true" } else { "false" }
        );
        let _ = Command::new("osascript").args(["-e", &script]).output();
    }
}

/// Reads the current system output mute state, mirroring `set_mute`'s backends.
///
/// Returns `Some(true)`/`Some(false)` when the state could be determined, or
/// `None` when it couldn't (unsupported platform, missing CLI tools, or an
/// error). Callers treat `None` as "unknown" and fall back to unmuting on stop,
/// so we never strand the user's audio muted.
#[cfg(target_os = "windows")]
fn get_mute() -> Option<bool> {
    // SAFETY: COM is initialized on this thread first and never uninitialized here, so
    // each interface below is valid until its own drop releases it.
    unsafe {
        use windows::Win32::{
            Media::Audio::{
                eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
                MMDeviceEnumerator,
            },
            System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
        };

        // Matches set_mute: no-op if COM is already initialized on this thread.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let all_devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let default_device = all_devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let volume_interface = default_device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()?;

        Some(volume_interface.GetMute().ok()?.as_bool())
    }
}

#[cfg(target_os = "linux")]
fn get_mute() -> Option<bool> {
    use std::process::Command;

    // 1. PipeWire (wpctl): prints "[MUTED]" in the volume line when muted.
    if let Ok(out) = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
    {
        if out.status.success() {
            return Some(String::from_utf8_lossy(&out.stdout).contains("[MUTED]"));
        }
    }

    // 2. PulseAudio (pactl): prints "Mute: yes" / "Mute: no".
    // Force LC_ALL=C so a localized system still emits the parseable English
    // "yes"/"no" instead of e.g. "ja"/"nein".
    if let Ok(out) = Command::new("pactl")
        .env("LC_ALL", "C")
        .args(["get-sink-mute", "@DEFAULT_SINK@"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if s.contains("yes") {
                return Some(true);
            }
            if s.contains("no") {
                return Some(false);
            }
        }
    }

    // 3. ALSA (amixer): prints "[off]" for muted channels, "[on]" otherwise.
    // LC_ALL=C keeps the "[on]"/"[off]" tokens stable across locales.
    if let Ok(out) = Command::new("amixer")
        .env("LC_ALL", "C")
        .args(["get", "Master"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            if s.contains("[off]") {
                return Some(true);
            }
            if s.contains("[on]") {
                return Some(false);
            }
        }
    }

    None
}

#[cfg(target_os = "macos")]
fn get_mute() -> Option<bool> {
    use std::process::Command;

    let out = Command::new("osascript")
        .args(["-e", "output muted of (get volume settings)"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    match String::from_utf8_lossy(&out.stdout).trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn get_mute() -> Option<bool> {
    None
}

/// Restores the system mute state after our forced mute, given the state
/// captured just before we muted. We only ever need to unmute — and only when
/// the system was NOT already muted beforehand. If the prior state was muted,
/// we leave it muted (the user's own state). If it's unknown (`None`), we
/// default to unmuting so audio is never left stranded muted by us.
fn restore_mute(prev_muted: Option<bool>) {
    if prev_muted != Some(true) {
        set_mute(false);
    }
}

const WHISPER_SAMPLE_RATE: usize = 16000;

/// FR-002-14 speech floor in 16 kHz samples: a session with less than 300 ms
/// of speech — or under 300 ms of captured audio when no VAD ran — is
/// "nada ouvido" and is discarded without calling the provider (FR-003-11).
const MIN_SPEECH_SAMPLES: usize = WHISPER_SAMPLE_RATE * MIN_SPEECH_DURATION_MS as usize / 1000;

/// What a completed dictation recording yielded. `stop_recording` returns
/// `None` for "no matching session / cancelled" and `Some` of this for a real
/// stop, so the session layer can tell discard-with-feedback apart from
/// cancel-silently.
#[derive(Debug)]
pub enum StopOutcome {
    /// Below the speech floor: discard without calling the provider; the Flow
    /// Bar flashes "Nada ouvido" (FR-002-14). Carries the evidence for logging.
    NothingHeard {
        /// Pre-VAD session duration in 16 kHz samples.
        captured_samples: usize,
        /// Voiced samples reported by the VAD; `None` when no VAD ran.
        voiced_samples: Option<usize>,
    },
    /// Speech audio — VAD-gated when a policy ran — ready for the provider.
    Ready(Vec<f32>),
}

/// FR-002-14 / FR-003-11: decide whether a finished recording reaches the
/// provider. The speech measure is the VAD's pre-smoothing voiced count when a
/// policy ran (its pre-roll/hangover padding must not inflate "fala"), and the
/// captured duration when no VAD ran (`Disabled` keeps raw audio by contract).
/// Pads short-but-real speech to the engine's minimum window, as before.
fn classify_stopped_recording(clip: RecordedClip) -> StopOutcome {
    let speech_samples = clip.voiced_samples.unwrap_or(clip.captured_samples);
    if clip.samples.is_empty() || speech_samples < MIN_SPEECH_SAMPLES {
        return StopOutcome::NothingHeard {
            captured_samples: clip.captured_samples,
            voiced_samples: clip.voiced_samples,
        };
    }

    let mut samples = clip.samples;
    if samples.len() < WHISPER_SAMPLE_RATE {
        samples.resize(WHISPER_SAMPLE_RATE * 5 / 4, 0.0);
    }
    StopOutcome::Ready(samples)
}

/* ──────────────────────────────────────────────────────────────── */

#[derive(Clone, Debug)]
pub enum RecordingState {
    Idle,
    Recording { binding_id: String },
    Stopping,
}

#[derive(Clone, Debug)]
pub enum MicrophoneMode {
    AlwaysOn,
    OnDemand,
}

/// Tracks our forced "mute while recording" so we can restore the user's audio
/// exactly as it was. `did_mute` is true while our mute is active; `prev_muted`
/// is the system mute state captured just before we muted, used to decide
/// whether to unmute on stop (so a system that was already muted stays muted).
#[derive(Debug, Default, Clone, Copy)]
struct MuteState {
    did_mute: bool,
    prev_muted: Option<bool>,
}

/// The persisted microphone preference currently in effect. Clamshell and
/// regular selections are kept distinct so losing a clamshell-only device does
/// not erase the user's normal microphone preference.
#[derive(Debug)]
enum DesiredMicrophone {
    Default,
    Selected(String),
    Clamshell(String),
}

/// What `resolve_microphone_device` should open, decided purely from the
/// persisted preference and the names enumeration returned — kept free of cpal
/// so the FR-002-20 fallback policy is unit-testable without hardware.
#[derive(Debug)]
struct ResolutionPlan {
    /// Name to look up among the enumerated devices; `None` opens the system
    /// default input.
    device_name: Option<String>,
    /// The user's regular selected microphone was confirmed absent. Populated
    /// only when enumeration *succeeded* (a transient backend error must not
    /// erase the persisted preference) and only for `Selected`, never for the
    /// transient clamshell override.
    unavailable_selected: Option<String>,
}

/// FR-002-20: `_Padrão do sistema_` opens cpal's default input; a specific
/// selection opens the enumerated device by name; when enumeration proves the
/// selection is gone, fall back to the default and surface the device name so
/// the caller can warn the user and persist the fallback.
fn plan_microphone_resolution(
    desired: &DesiredMicrophone,
    enumerated_names: Option<&[String]>,
) -> ResolutionPlan {
    let (name, is_regular_selection) = match desired {
        DesiredMicrophone::Default => {
            return ResolutionPlan {
                device_name: None,
                unavailable_selected: None,
            };
        }
        DesiredMicrophone::Selected(name) => (name, true),
        DesiredMicrophone::Clamshell(name) => (name, false),
    };

    match enumerated_names {
        Some(names) if names.iter().any(|n| n == name) => ResolutionPlan {
            device_name: Some(name.clone()),
            unavailable_selected: None,
        },
        Some(_) => ResolutionPlan {
            device_name: None,
            unavailable_selected: is_regular_selection.then(|| name.clone()),
        },
        // Enumeration failed: fall back to the default without warning — the
        // device may reappear and the preference must survive the outage.
        None => ResolutionPlan {
            device_name: None,
            unavailable_selected: None,
        },
    }
}

/// Result of resolving the persisted preference to a live cpal device.
/// `device: None` means cpal should open the system default. The unavailable
/// name is populated only when enumeration succeeded and confirmed that the
/// user's regular selected microphone is missing.
struct MicrophoneResolution {
    device: Option<cpal::Device>,
    unavailable_selected_microphone: Option<String>,
}

/* ──────────────────────────────────────────────────────────────── */

fn create_audio_recorder(
    backend: VadBackend,
    app_handle: &tauri::AppHandle,
    selected_channel: Option<u16>,
    stream_router: Arc<StreamRouter>,
) -> Result<AudioRecorder, anyhow::Error> {
    let detector: Box<dyn VoiceActivityDetector> = match backend {
        VadBackend::Silero => {
            let vad_path = app_handle
                .path()
                .resolve(
                    "resources/models/silero_vad_v4.onnx",
                    tauri::path::BaseDirectory::Resource,
                )
                .map_err(|e| anyhow::anyhow!("Failed to resolve VAD path: {e}"))?;
            Box::new(
                SileroVad::new(vad_path, SILERO_VAD_THRESHOLD)
                    .map_err(|e| anyhow::anyhow!("Failed to create SileroVad: {e}"))?,
            )
        }
        VadBackend::Earshot => Box::new(
            EarshotVad::new(EARSHOT_VAD_THRESHOLD)
                .map_err(|e| anyhow::anyhow!("Failed to create EarshotVad: {e}"))?,
        ),
    };

    // Earshot uses 16 ms frames while Silero uses 30 ms. Convert the existing
    // time-based capture profile to each detector's frame size so selecting a
    // backend does not shorten pre-roll, onset, or post-speech audio.
    let frame_samples = detector.frame_samples();
    let prefill_frames = frames_for_duration_ms(VAD_PREFILL_MS, frame_samples);
    let offline_hangover_frames = frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, frame_samples);
    let streaming_hangover_frames =
        frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, frame_samples);
    let onset_frames = frames_for_duration_ms(VAD_ONSET_MS, frame_samples);
    let smoothed_vad = SmoothedVad::new(
        detector,
        prefill_frames,
        offline_hangover_frames,
        onset_frames,
    );

    info!(
        "Initialized {:?} VAD backend ({} samples/frame)",
        backend, frame_samples
    );

    // Recorder with VAD, a spectrum-level callback that forwards level updates to
    // the frontend, and an audio-frame callback that feeds live streaming via a
    // shared `StreamRouter` (captured directly, not via Tauri state — see its docs).
    let recorder = AudioRecorder::new()
        .map_err(|e| anyhow::anyhow!("Failed to create AudioRecorder: {}", e))?
        .with_vad(
            Box::new(smoothed_vad),
            offline_hangover_frames,
            streaming_hangover_frames,
        )
        .with_selected_channel(selected_channel)
        .with_level_callback({
            let app_handle = app_handle.clone();
            move |levels| {
                utils::emit_levels(&app_handle, &levels);
            }
        })
        .with_audio_callback({
            let router = stream_router;
            move |frame| {
                router.feed(frame);
            }
        });

    Ok(recorder)
}

/* ──────────────────────────────────────────────────────────────── */

/// One recording session's first-sample notification. Waiting on this never
/// blocks the shortcut coordinator: callers hand it to a dedicated worker.
pub struct RecordingReadiness {
    receiver: mpsc::Receiver<()>,
    generation: u64,
}

impl RecordingReadiness {
    pub fn wait(self) -> bool {
        self.receiver.recv().is_ok()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

#[derive(Clone)]
pub struct AudioRecordingManager {
    /// Never assign through this directly — route every write through
    /// `set_state()`, which keeps `recording_active` in sync.
    state: Arc<Mutex<RecordingState>>,
    mode: Arc<Mutex<MicrophoneMode>>,
    app_handle: tauri::AppHandle,

    recorder: Arc<Mutex<Option<AudioRecorder>>>,
    is_open: Arc<Mutex<bool>>,
    is_recording: Arc<Mutex<bool>>,
    mute_state: Arc<Mutex<MuteState>>,
    close_generation: Arc<AtomicU64>,
    cancel_generation: Arc<AtomicU64>,
    stream_router: Arc<StreamRouter>,
    /// Lock-free mirror of "is the state in {Recording, Stopping}",
    /// maintained by `set_state()`. The hot-path `is_recording()` reads THIS
    /// instead of the std `state` mutex, so a UI poll can no longer deadlock
    /// the main/webview thread when a worker holds `state` across a slow
    /// CoreAudio open/close.
    recording_active: Arc<AtomicBool>,
    /// Invalidates asynchronous first-sample UI/chime work when a recording is
    /// stopped or cancelled. This prevents a slow device from producing a late
    /// "ready" indication for a session the user already ended.
    capture_generation: Arc<AtomicU64>,
    /// Resolution of a *named* microphone (selected or clamshell) to its cpal
    /// device, cached so on-demand recording starts skip the full device
    /// enumeration (~40-110ms). Keyed by the resolved name, so a settings
    /// change misses naturally; cleared when an open fails (device unplugged)
    /// so the retry re-enumerates. The system-default case is never cached —
    /// the recorder resolves the current default itself, cheaply.
    cached_device: Arc<Mutex<Option<(String, cpal::Device)>>>,
}

impl AudioRecordingManager {
    /* ---------- construction ------------------------------------------------ */

    pub fn new(
        app: &tauri::AppHandle,
        stream_router: Arc<StreamRouter>,
    ) -> Result<Self, anyhow::Error> {
        let settings = get_settings(app);
        let mode = if settings.always_on_microphone {
            MicrophoneMode::AlwaysOn
        } else {
            MicrophoneMode::OnDemand
        };

        let manager = Self {
            state: Arc::new(Mutex::new(RecordingState::Idle)),
            mode: Arc::new(Mutex::new(mode.clone())),
            app_handle: app.clone(),

            recorder: Arc::new(Mutex::new(None)),
            is_open: Arc::new(Mutex::new(false)),
            is_recording: Arc::new(Mutex::new(false)),
            mute_state: Arc::new(Mutex::new(MuteState::default())),
            close_generation: Arc::new(AtomicU64::new(0)),
            cancel_generation: Arc::new(AtomicU64::new(0)),
            stream_router,
            recording_active: Arc::new(AtomicBool::new(false)),
            capture_generation: Arc::new(AtomicU64::new(0)),
            cached_device: Arc::new(Mutex::new(None)),
        };

        // Always-on?  Open immediately.
        if matches!(mode, MicrophoneMode::AlwaysOn) {
            manager.start_microphone_stream()?;
        }

        Ok(manager)
    }

    /* ---------- helper methods --------------------------------------------- */

    /// The persisted microphone preference currently in effect. Only runs the
    /// clamshell probe (an `ioreg` subprocess, ~10-20ms) when a clamshell
    /// microphone is actually configured.
    fn desired_microphone(&self, settings: &AppSettings) -> DesiredMicrophone {
        if let Some(clamshell_microphone) = &settings.clamshell_microphone {
            let clamshell_started = Instant::now();
            let is_clamshell = clamshell::is_clamshell().unwrap_or(false);
            debug!(
                "device resolve: clamshell_check={:?} (clamshell={})",
                clamshell_started.elapsed(),
                is_clamshell
            );
            if is_clamshell {
                return DesiredMicrophone::Clamshell(clamshell_microphone.clone());
            }
        }
        match &settings.selected_microphone {
            Some(name) => DesiredMicrophone::Selected(name.clone()),
            None => DesiredMicrophone::Default,
        }
    }

    pub fn invalidate_device_cache(&self) {
        *self.cached_device.lock().unwrap() = None;
    }

    fn resolve_microphone_device(&self, settings: &AppSettings) -> MicrophoneResolution {
        let desired = self.desired_microphone(settings);
        let device_name = match &desired {
            DesiredMicrophone::Default => {
                debug!("device resolve: no mic configured -> system default");
                return MicrophoneResolution {
                    device: None,
                    unavailable_selected_microphone: None,
                };
            }
            DesiredMicrophone::Selected(name) | DesiredMicrophone::Clamshell(name) => name,
        };

        // Cache hit: skip the full enumeration. A stale device (unplugged)
        // fails at open, where the caller invalidates and retries fresh.
        if let Some((cached_name, device)) = self.cached_device.lock().unwrap().as_ref() {
            if cached_name == device_name {
                debug!("device resolve: cache hit for '{}'", device_name);
                return MicrophoneResolution {
                    device: Some(device.clone()),
                    unavailable_selected_microphone: None,
                };
            }
        }

        let enumerate_started = Instant::now();
        let devices = match list_input_devices() {
            Ok(devices) => Some(devices),
            Err(e) => {
                debug!("Failed to list devices, using default: {}", e);
                None
            }
        };
        let enumerated_names: Option<Vec<String>> = devices
            .as_ref()
            .map(|list| list.iter().map(|d| d.name.clone()).collect());
        debug!(
            "device resolve: enumerate={:?} (found={})",
            enumerate_started.elapsed(),
            enumerated_names
                .as_ref()
                .is_some_and(|names| names.iter().any(|n| n == device_name))
        );

        let plan = plan_microphone_resolution(&desired, enumerated_names.as_deref());
        let device = match (devices, &plan.device_name) {
            (Some(list), Some(name)) => {
                list.into_iter().find(|d| d.name == *name).map(|d| d.device)
            }
            _ => None,
        };
        if let (Some(name), Some(d)) = (&plan.device_name, &device) {
            *self.cached_device.lock().unwrap() = Some((name.clone(), d.clone()));
        }

        MicrophoneResolution {
            device,
            unavailable_selected_microphone: plan.unavailable_selected,
        }
    }

    /// Keep persisted settings and the UI aligned with a successful runtime
    /// fallback. Re-read first so recovery cannot clear a microphone the user
    /// selected concurrently while the stream was being rebuilt.
    fn persist_default_microphone_after_fallback(&self, unavailable_name: &str) {
        let mut settings = get_settings(&self.app_handle);
        if settings.selected_microphone.as_deref() != Some(unavailable_name) {
            return;
        }

        settings.selected_microphone = None;
        write_settings(&self.app_handle, settings);
        let _ = self.app_handle.emit(
            "settings-changed",
            serde_json::json!({
                "setting": "selected_microphone",
                "value": "Default"
            }),
        );
    }

    fn schedule_lazy_close(&self) {
        let gen = self.close_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let app = self.app_handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(STREAM_IDLE_TIMEOUT);
            let rm = app.state::<Arc<AudioRecordingManager>>();
            // Hold state lock across the check AND close to serialize against
            // try_start_recording, preventing a race where the stream is closed
            // under an active recording.
            let state = rm.state.lock().unwrap();
            if rm.close_generation.load(Ordering::SeqCst) == gen
                && matches!(*state, RecordingState::Idle)
            {
                // stop_microphone_stream does not acquire the state lock,
                // so holding it here is safe (no deadlock).
                info!(
                    "Closing idle microphone stream after {:?}",
                    STREAM_IDLE_TIMEOUT
                );
                rm.stop_microphone_stream();
            }
        });
    }

    /* ---------- microphone life-cycle -------------------------------------- */

    /// Applies mute if mute_while_recording is enabled and stream is open.
    /// Snapshots the system's prior mute state first so `remove_mute` can
    /// restore it instead of unconditionally unmuting.
    pub fn apply_mute(&self) {
        let settings = get_settings(&self.app_handle);
        if !settings.mute_while_recording {
            return;
        }

        // Lock order: is_open before mute_state (matches stop_microphone_stream).
        let is_open = self.is_open.lock().unwrap();
        let mut mute_guard = self.mute_state.lock().unwrap();
        // Already muted this session — don't re-snapshot, or a duplicate/late
        // apply would overwrite prev_muted with our own forced-muted state and
        // strand audio muted on stop.
        if mute_guard.did_mute {
            return;
        }
        if *is_open {
            mute_guard.prev_muted = get_mute();
            set_mute(true);
            mute_guard.did_mute = true;
            debug!("Mute applied (prev_muted={:?})", mute_guard.prev_muted);
        }
    }

    /// Removes mute if it was applied, restoring the system's prior mute state
    /// (a system already muted before recording stays muted).
    pub fn remove_mute(&self) {
        let mut mute_guard = self.mute_state.lock().unwrap();
        if mute_guard.did_mute {
            restore_mute(mute_guard.prev_muted);
            mute_guard.did_mute = false;
            debug!(
                "Mute removed (restored prev_muted={:?})",
                mute_guard.prev_muted
            );
        }
    }

    pub fn preload_vad(&self) -> Result<(), anyhow::Error> {
        let mut recorder_opt = self.recorder.lock().unwrap();
        if recorder_opt.is_none() {
            let settings = get_settings(&self.app_handle);
            *recorder_opt = Some(create_audio_recorder(
                settings.vad_backend,
                &self.app_handle,
                settings.selected_channel,
                Arc::clone(&self.stream_router),
            )?);
        }
        Ok(())
    }

    /// Warm the pieces of the capture path that survive between sessions —
    /// the VAD recorder and the resolved-microphone cache — so a cold dictation
    /// press doesn't pay Silero init and device enumeration while the mic
    /// stream is trying to open (T-114). Does not open the mic stream.
    pub fn warmup_capture_path(&self) {
        if let Err(e) = self.preload_vad() {
            debug!("capture warmup: VAD preload failed: {e}");
        }
        let settings = get_settings(&self.app_handle);
        let _ = self.resolve_microphone_device(&settings);
    }

    pub fn start_microphone_stream(&self) -> Result<(), anyhow::Error> {
        let mut open_flag = self.is_open.lock().unwrap();
        if *open_flag {
            // `is_open` only records that we opened a stream at some point, not
            // that one is still running. If capture has since failed (mic
            // unplugged mid-session, USB dropout), rebuild it before the next
            // recording instead of handing the caller a stalled recorder.
            let needs_reopen = self
                .recorder
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|rec| rec.needs_reopen());

            if !needs_reopen {
                // trace, not debug: with the aliveness check in
                // try_start_recording this now fires on every keypress in
                // always-on mode.
                trace!("Microphone stream already active");
                return Ok(());
            }

            warn!("Microphone stream is no longer running (device disconnected?); reopening");

            // Torn down inline rather than via stop_microphone_stream(), which
            // takes the `is_open` lock we are already holding.
            {
                let mut mute_guard = self.mute_state.lock().unwrap();
                if mute_guard.did_mute {
                    restore_mute(mute_guard.prev_muted);
                    mute_guard.did_mute = false;
                }
            }
            if let Some(rec) = self.recorder.lock().unwrap().as_mut() {
                let _ = rec.close();
            }
            *self.is_recording.lock().unwrap() = false;
            *open_flag = false;
            self.invalidate_device_cache();
            // Fall through to the same fresh resolution and fallback path used
            // when an on-demand stream opens after its device was unplugged.
        }

        let start_time = Instant::now();

        // Don't mute immediately - caller will handle muting after audio feedback.
        // The previous stream restored audio on close, so did_mute should already
        // be false here; if it somehow isn't, restore rather than just clearing the
        // flag, which would strand system audio muted.
        {
            let mut mute_guard = self.mute_state.lock().unwrap();
            if mute_guard.did_mute {
                restore_mute(mute_guard.prev_muted);
                mute_guard.did_mute = false;
            }
        }

        // Get the selected device from settings, considering clamshell mode.
        // No pre-flight enumeration here: when nothing is configured the
        // recorder resolves the system default itself, and a machine with no
        // input devices at all fails inside open() with the same
        // "No input device found" error this used to check for.
        let settings = get_settings(&self.app_handle);
        let resolve_started = Instant::now();
        let mut resolution = self.resolve_microphone_device(&settings);
        let resolve_elapsed = resolve_started.elapsed();

        // Ensure VAD is loaded if it wasn't for whatever reason
        let vad_started = Instant::now();
        self.preload_vad()?;
        let vad_elapsed = vad_started.elapsed();

        let open_started = Instant::now();
        let mut recorder_opt = self.recorder.lock().unwrap();
        if let Some(rec) = recorder_opt.as_mut() {
            if let Err(first_err) = rec.open(resolution.device.clone()) {
                // A cached device or config may have gone stale (unplugged,
                // rate/format changed). Re-resolve from a fresh enumeration and
                // retry once before surfacing the error.
                warn!("Recorder open failed ({first_err}); re-resolving device and retrying once");
                self.invalidate_device_cache();
                resolution = self.resolve_microphone_device(&settings);
                rec.open(resolution.device.clone())
                    .map_err(|e| anyhow::anyhow!("Failed to open recorder: {}", e))?;
            }
        }
        debug!(
            "mic stream breakdown: device_resolve={:?} vad_ensure={:?} open={:?}",
            resolve_elapsed,
            vad_elapsed,
            open_started.elapsed()
        );
        drop(recorder_opt);

        *open_flag = true;
        if let Some(unavailable_name) = resolution.unavailable_selected_microphone {
            // Do this only after the default stream opened successfully. A
            // failed fallback must not erase the user's microphone preference.
            self.persist_default_microphone_after_fallback(&unavailable_name);
        }
        // This timing covers through cpal's stream.play() returning — i.e. the
        // point cpal surfaces as "stream running." It does NOT guarantee the
        // host audio device is producing samples yet; the first input callback
        // fires asynchronously one buffer period later (hardware dependent,
        // typically ~10–200ms on macOS, longer on Bluetooth/USB).
        info!(
            "Microphone stream initialized in {:?}",
            start_time.elapsed()
        );
        Ok(())
    }

    pub fn stop_microphone_stream(&self) {
        if crate::meeting::session::meeting_recording_active() {
            debug!("Keeping shared microphone stream open for the active meeting");
            return;
        }
        let mut open_flag = self.is_open.lock().unwrap();
        if !*open_flag {
            return;
        }

        {
            let mut mute_guard = self.mute_state.lock().unwrap();
            if mute_guard.did_mute {
                restore_mute(mute_guard.prev_muted);
            }
            mute_guard.did_mute = false;
        }

        if let Some(rec) = self.recorder.lock().unwrap().as_mut() {
            // If still recording, stop first.
            if *self.is_recording.lock().unwrap() {
                let _ = rec.stop();
                *self.is_recording.lock().unwrap() = false;
            }
            let _ = rec.close();
        }

        *open_flag = false;
        debug!("Microphone stream stopped");
    }

    /// Called by consumers that borrow the shared stream (meeting capture) when
    /// they finish. In on-demand mode this applies the same lazy-close policy
    /// as dictation; in always-on mode the stream stays open by design.
    pub fn release_microphone_stream_if_idle(&self) {
        if !matches!(*self.state.lock().unwrap(), RecordingState::Idle) {
            return;
        }
        if matches!(*self.mode.lock().unwrap(), MicrophoneMode::OnDemand) {
            if get_settings(&self.app_handle).lazy_stream_close {
                self.schedule_lazy_close();
            } else {
                self.stop_microphone_stream();
            }
        }
    }

    /* ---------- mode switching --------------------------------------------- */

    pub fn update_mode(&self, new_mode: MicrophoneMode) -> Result<(), anyhow::Error> {
        if crate::meeting::session::meeting_recording_active() {
            return Err(anyhow::anyhow!(
                "Cannot change the microphone mode while a meeting is recording"
            ));
        }
        let cur_mode = self.mode.lock().unwrap().clone();

        match (cur_mode, &new_mode) {
            (MicrophoneMode::AlwaysOn, MicrophoneMode::OnDemand) => {
                if matches!(*self.state.lock().unwrap(), RecordingState::Idle) {
                    self.close_generation.fetch_add(1, Ordering::SeqCst);
                    self.stop_microphone_stream();
                }
            }
            (MicrophoneMode::OnDemand, MicrophoneMode::AlwaysOn) => {
                self.close_generation.fetch_add(1, Ordering::SeqCst);
                self.start_microphone_stream()?;
            }
            _ => {}
        }

        *self.mode.lock().unwrap() = new_mode;
        Ok(())
    }

    /* ---------- recording --------------------------------------------------- */

    /// The one place `state` is written. Derives `recording_active` (the
    /// lock-free mirror read by `is_recording()`) from the new value itself,
    /// so the two can never drift: a new `RecordingState` variant only needs
    /// its active-set membership decided here, once.
    fn set_state(&self, guard: &mut RecordingState, new_state: RecordingState) {
        *guard = new_state;
        self.recording_active.store(
            matches!(
                *guard,
                RecordingState::Recording { .. } | RecordingState::Stopping
            ),
            Ordering::SeqCst,
        );
    }

    pub fn try_start_recording(
        &self,
        binding_id: &str,
        vad_policy: VadPolicy,
    ) -> Result<RecordingReadiness, String> {
        let mut state = self.state.lock().unwrap();

        if let RecordingState::Idle = *state {
            // Cancel any pending lazy close (no-op in always-on mode, where
            // closes are never scheduled).
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            // Opens the stream in on-demand mode. In always-on mode the stream
            // is normally already open and this is a cheap aliveness check —
            // but if the capture worker died (device disconnect), it rebuilds
            // the stream instead of leaving every subsequent start wedged on
            // "Recorder not available".
            if let Err(e) = self.start_microphone_stream() {
                let msg = format!("{e}");
                error!("Failed to open microphone stream: {msg}");
                return Err(msg);
            }

            if let Some(rec) = self.recorder.lock().unwrap().as_ref() {
                match rec.start(vad_policy) {
                    Ok(receiver) => {
                        let generation = self.capture_generation.fetch_add(1, Ordering::AcqRel) + 1;
                        *self.is_recording.lock().unwrap() = true;
                        self.set_state(
                            &mut state,
                            RecordingState::Recording {
                                binding_id: binding_id.to_string(),
                            },
                        );
                        debug!("Recording requested for binding {binding_id}");
                        return Ok(RecordingReadiness {
                            receiver,
                            generation,
                        });
                    }
                    Err(error) => return Err(format!("Failed to start recorder: {error}")),
                }
            }
            Err("Recorder not available".to_string())
        } else {
            Err("Already recording".to_string())
        }
    }

    /// Replace the VAD implementation while idle. If the microphone stream is
    /// currently warm (always-on or lazy-close mode), reopen it with the new
    /// detector before reporting success. A failed reopen restores the previous
    /// recorder so the persisted setting can remain unchanged.
    pub fn update_vad_backend(&self, backend: VadBackend) -> Result<(), anyhow::Error> {
        if crate::meeting::session::meeting_recording_active() {
            return Err(anyhow::anyhow!(
                "Cannot change the VAD backend while a meeting is recording"
            ));
        }
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!(
                "Cannot change the VAD backend while recording"
            ));
        }

        let settings = get_settings(&self.app_handle);
        let replacement = create_audio_recorder(
            backend,
            &self.app_handle,
            settings.selected_channel,
            Arc::clone(&self.stream_router),
        )?;
        let was_open = *self.is_open.lock().unwrap();

        // Invalidate any delayed close before swapping the recorder it targets.
        self.close_generation.fetch_add(1, Ordering::SeqCst);
        if was_open {
            self.stop_microphone_stream();
        }

        let previous_recorder = self.recorder.lock().unwrap().replace(replacement);
        if was_open {
            if let Err(change_error) = self.start_microphone_stream() {
                // Ensure a partially opened replacement cannot retain capture
                // resources before restoring the known-good detector.
                if let Some(recorder) = self.recorder.lock().unwrap().as_mut() {
                    let _ = recorder.close();
                }
                *self.recorder.lock().unwrap() = previous_recorder;

                if let Err(rollback_error) = self.start_microphone_stream() {
                    error!(
                        "Failed to restore microphone stream after VAD backend change failed: {rollback_error}"
                    );
                }
                return Err(anyhow::anyhow!(
                    "Failed to reopen microphone with {:?} VAD: {change_error}",
                    backend
                ));
            }
        }

        info!("VAD backend changed to {:?}", backend);
        drop(state);
        Ok(())
    }

    pub fn update_selected_device(&self) -> Result<(), anyhow::Error> {
        if crate::meeting::session::meeting_recording_active() {
            return Err(anyhow::anyhow!(
                "Cannot change the input device while a meeting is recording"
            ));
        }
        // Device settings changed; re-enumerate the device and restart capture.
        self.invalidate_device_cache();
        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            self.stop_microphone_stream();
            self.start_microphone_stream()?;
        }
        Ok(())
    }

    pub fn update_selected_channel(
        &self,
        selected_channel: Option<u16>,
    ) -> Result<(), anyhow::Error> {
        if crate::meeting::session::meeting_recording_active() {
            return Err(anyhow::anyhow!(
                "Cannot change the input channel while a meeting is recording"
            ));
        }
        // Serialize against recording start/stop. Restarting an active capture
        // would discard its samples and leave the manager's recording state out
        // of sync with the new recorder.
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!(
                "Cannot change the input channel while recording"
            ));
        }

        let previous_channel = get_settings(&self.app_handle).selected_channel;
        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            self.stop_microphone_stream();
        }
        if let Some(recorder) = self.recorder.lock().unwrap().as_mut() {
            recorder.set_selected_channel(selected_channel);
        }
        if was_open {
            if let Err(error) = self.start_microphone_stream() {
                if let Some(recorder) = self.recorder.lock().unwrap().as_mut() {
                    recorder.set_selected_channel(previous_channel);
                }
                return Err(error);
            }
        }
        drop(state);
        Ok(())
    }

    /// Invalidate pending first-sample UI and audio-feedback work immediately.
    /// Called at the beginning of stop, before the slower capture drain starts.
    pub fn invalidate_recording_readiness(&self) {
        self.capture_generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_recording_readiness_current(&self, generation: u64) -> bool {
        self.capture_generation.load(Ordering::Acquire) == generation
    }

    pub fn cancel_generation(&self) -> u64 {
        self.cancel_generation.load(Ordering::Acquire)
    }

    /// Meeting notetaker (F009/T-063): attach a consumer to the shared mic
    /// stream at `FrameTap::Raw` with `when_idle`, so the meeting's mic track
    /// keeps receiving every frame — including between dictation sessions and
    /// audio the dictation VAD would withhold — without opening the mic twice.
    ///
    /// Fails when the stream is not open: call `start_microphone_stream`
    /// first. Runtime subscribers are restored by the recorder across stream
    /// rebuilds until `unsubscribe_frame_consumer` removes them.
    pub fn subscribe_frame_consumer(
        &self,
        callback: AudioFrameCallback,
    ) -> Result<u64, anyhow::Error> {
        let recorder = self.recorder.lock().unwrap();
        let recorder = recorder
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Recorder is not initialized"))?;
        recorder
            .subscribe(FrameTap::Raw, true, callback)
            .map_err(|e| anyhow::anyhow!("Failed to subscribe frame consumer: {e}"))
    }

    /// Detach a consumer previously returned by [`Self::subscribe_frame_consumer`].
    /// Consumed by the meeting session (T-064).
    pub fn unsubscribe_frame_consumer(&self, id: u64) -> Result<(), anyhow::Error> {
        let recorder = self.recorder.lock().unwrap();
        if let Some(recorder) = recorder.as_ref() {
            recorder
                .unsubscribe(id)
                .map_err(|e| anyhow::anyhow!("Failed to unsubscribe frame consumer: {e}"))?;
        }
        Ok(())
    }

    pub fn was_cancelled_since(&self, generation: u64) -> bool {
        self.cancel_generation.load(Ordering::Acquire) != generation
    }

    /// Stop the active recording. `None` means no matching session was running
    /// or the stop was cancelled; `Some(StopOutcome::NothingHeard)` means the
    /// session stayed under the FR-002-14 speech floor and must be discarded
    /// without calling the provider.
    pub fn stop_recording(&self, binding_id: &str, cancel_generation: u64) -> Option<StopOutcome> {
        self.invalidate_recording_readiness();
        let mut state = self.state.lock().unwrap();

        match *state {
            RecordingState::Recording {
                binding_id: ref active,
            } if active == binding_id => {
                self.set_state(&mut state, RecordingState::Stopping);
                drop(state);

                // Optionally keep recording for a bit longer to capture trailing audio.
                // This is only the explicit user setting; streaming VAD must not add
                // hidden post-release capture time.
                let settings = get_settings(&self.app_handle);
                let buffer_ms = settings.extra_recording_buffer_ms;
                if buffer_ms > 0 {
                    debug!(
                        "Extra recording buffer: sleeping {}ms before stopping",
                        buffer_ms
                    );
                    let started = Instant::now();
                    let buffer = Duration::from_millis(buffer_ms);
                    while started.elapsed() < buffer {
                        if self.was_cancelled_since(cancel_generation) {
                            debug!("Recording stop cancelled during extra buffer");
                            break;
                        }
                        let remaining = buffer.saturating_sub(started.elapsed());
                        std::thread::sleep(remaining.min(Duration::from_millis(25)));
                    }
                }

                let clip = if let Some(rec) = self.recorder.lock().unwrap().as_ref() {
                    match rec.stop() {
                        Ok(clip) => Some(clip),
                        Err(e) => {
                            error!("stop() failed: {e}");
                            None
                        }
                    }
                } else {
                    error!("Recorder not available");
                    None
                };

                *self.is_recording.lock().unwrap() = false;
                self.set_state(&mut self.state.lock().unwrap(), RecordingState::Idle);

                // In on-demand mode, close the mic (lazily if the setting is enabled)
                if matches!(*self.mode.lock().unwrap(), MicrophoneMode::OnDemand) {
                    if get_settings(&self.app_handle).lazy_stream_close {
                        self.schedule_lazy_close();
                    } else {
                        self.stop_microphone_stream();
                    }
                }

                if self.was_cancelled_since(cancel_generation) {
                    debug!("Recording stop cancelled; discarding captured samples");
                    return None;
                }

                // A recorder failure keeps the previous visible outcome: clean
                // up quietly instead of flashing a misleading "nada ouvido".
                let clip = clip?;
                Some(classify_stopped_recording(clip))
            }
            _ => None,
        }
    }
    pub fn is_recording(&self) -> bool {
        // Lock-free: mirrors the `state` {Recording, Stopping} membership via
        // an atomic maintained by `set_state()`. Polled from the webview/main
        // thread, so it MUST NOT take the `state` mutex (a worker can hold it
        // across a slow CoreAudio open/close → main-thread deadlock / UI
        // freeze).
        self.recording_active.load(Ordering::SeqCst)
    }

    /// Cancel any ongoing recording without returning audio samples
    pub fn cancel_recording(&self) {
        self.invalidate_recording_readiness();
        self.cancel_generation.fetch_add(1, Ordering::AcqRel);
        let mut state = self.state.lock().unwrap();

        match *state {
            RecordingState::Recording { .. } => {
                self.set_state(&mut state, RecordingState::Idle);
                drop(state);

                if let Some(rec) = self.recorder.lock().unwrap().as_ref() {
                    let _ = rec.stop(); // Discard the result
                }

                *self.is_recording.lock().unwrap() = false;

                // In on-demand mode, close the mic (lazily if the setting is enabled)
                if matches!(*self.mode.lock().unwrap(), MicrophoneMode::OnDemand) {
                    if get_settings(&self.app_handle).lazy_stream_close {
                        self.schedule_lazy_close();
                    } else {
                        self.stop_microphone_stream();
                    }
                }
            }
            RecordingState::Stopping => {
                debug!("Cancellation requested while recording is stopping");
            }
            RecordingState::Idle => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        classify_stopped_recording, plan_microphone_resolution, DesiredMicrophone, StopOutcome,
        MIN_SPEECH_SAMPLES, WHISPER_SAMPLE_RATE,
    };
    use crate::audio_toolkit::RecordedClip;

    fn clip(samples: usize, captured: usize, voiced: Option<usize>) -> RecordedClip {
        RecordedClip {
            samples: vec![0.5; samples],
            captured_samples: captured,
            voiced_samples: voiced,
        }
    }

    #[test]
    fn nothing_heard_when_vad_detects_no_speech() {
        // FR-002-14: a session with zero voiced frames is discarded even when
        // real time was captured.
        match classify_stopped_recording(clip(0, 16_000, Some(0))) {
            StopOutcome::NothingHeard { voiced_samples, .. } => {
                assert_eq!(voiced_samples, Some(0))
            }
            StopOutcome::Ready(_) => panic!("silence must not reach the provider"),
        }
    }

    #[test]
    fn nothing_heard_below_the_300ms_speech_floor() {
        // 200 ms of voiced frames inside a 2 s session is still "nada ouvido".
        match classify_stopped_recording(clip(3_200, 32_000, Some(3_200))) {
            StopOutcome::NothingHeard {
                captured_samples,
                voiced_samples,
            } => {
                assert_eq!(captured_samples, 32_000);
                assert_eq!(voiced_samples, Some(3_200));
            }
            StopOutcome::Ready(_) => panic!("under 300 ms of speech must be discarded"),
        }
    }

    #[test]
    fn nothing_heard_for_short_raw_capture_without_vad() {
        // VAD disabled: no speech measure exists, so the <300 ms floor falls
        // back to the captured duration (AC-002-02's 100 ms hold).
        match classify_stopped_recording(clip(1_600, 1_600, None)) {
            StopOutcome::NothingHeard { voiced_samples, .. } => {
                assert_eq!(voiced_samples, None)
            }
            StopOutcome::Ready(_) => panic!("a 100 ms raw capture must be discarded"),
        }
    }

    #[test]
    fn ready_when_speech_reaches_the_floor() {
        // Exactly 300 ms voiced: ready for the provider, padded to the engine
        // window as before (samples < 1 s are extended to 1.25 s of audio).
        match classify_stopped_recording(clip(
            MIN_SPEECH_SAMPLES,
            MIN_SPEECH_SAMPLES * 2,
            Some(MIN_SPEECH_SAMPLES),
        )) {
            StopOutcome::Ready(samples) => {
                assert_eq!(samples.len(), WHISPER_SAMPLE_RATE * 5 / 4)
            }
            StopOutcome::NothingHeard { .. } => panic!("300 ms of speech must be transcribed"),
        }
    }

    #[test]
    fn ready_keeps_longer_recordings_unpadded() {
        let len = WHISPER_SAMPLE_RATE * 2;
        match classify_stopped_recording(clip(len, len, Some(len))) {
            StopOutcome::Ready(samples) => assert_eq!(samples.len(), len),
            StopOutcome::NothingHeard { .. } => panic!("a real dictation must be transcribed"),
        }
    }

    #[test]
    fn nothing_heard_never_yields_empty_audio() {
        // Defensive: an empty buffer can never be Ready even if a detector
        // misreports voiced evidence.
        match classify_stopped_recording(clip(0, 32_000, Some(32_000))) {
            StopOutcome::NothingHeard { .. } => {}
            StopOutcome::Ready(_) => panic!("empty audio must never be transcribed"),
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn default_preference_always_opens_the_system_default() {
        let plan = plan_microphone_resolution(
            &DesiredMicrophone::Default,
            Some(&names(&["Mic A", "Mic B"])),
        );
        assert!(plan.device_name.is_none());
        assert!(plan.unavailable_selected.is_none());
    }

    #[test]
    fn present_selection_is_opened_by_name() {
        let plan = plan_microphone_resolution(
            &DesiredMicrophone::Selected("Mic B".into()),
            Some(&names(&["Mic A", "Mic B"])),
        );
        assert_eq!(plan.device_name.as_deref(), Some("Mic B"));
        assert!(plan.unavailable_selected.is_none());
    }

    #[test]
    fn vanished_selection_falls_back_to_default_and_warns() {
        // FR-002-20: the specific device is gone -> open the default and
        // report which selection was lost so the user can be warned.
        let plan = plan_microphone_resolution(
            &DesiredMicrophone::Selected("USB Mic".into()),
            Some(&names(&["Mic A"])),
        );
        assert!(plan.device_name.is_none());
        assert_eq!(plan.unavailable_selected.as_deref(), Some("USB Mic"));
    }

    #[test]
    fn failed_enumeration_falls_back_silently() {
        // A transient enumeration error must not erase the user's preference
        // nor produce a spurious "device missing" warning.
        let plan = plan_microphone_resolution(&DesiredMicrophone::Selected("USB Mic".into()), None);
        assert!(plan.device_name.is_none());
        assert!(plan.unavailable_selected.is_none());
    }

    #[test]
    fn missing_clamshell_microphone_falls_back_without_warning() {
        // Clamshell devices are transient (lid closed = expected); losing one
        // must not touch the user's regular preference nor warn.
        let plan = plan_microphone_resolution(
            &DesiredMicrophone::Clamshell("Lid Mic".into()),
            Some(&names(&["Mic A"])),
        );
        assert!(plan.device_name.is_none());
        assert!(plan.unavailable_selected.is_none());
    }

    #[test]
    fn present_clamshell_microphone_is_opened_by_name() {
        let plan = plan_microphone_resolution(
            &DesiredMicrophone::Clamshell("Lid Mic".into()),
            Some(&names(&["Mic A", "Lid Mic"])),
        );
        assert_eq!(plan.device_name.as_deref(), Some("Lid Mic"));
        assert!(plan.unavailable_selected.is_none());
    }
}
