//! S1 on Windows (spec F008, FR-008-01): which processes are capturing from a
//! microphone right now, read from the WASAPI session manager of every active
//! capture endpoint (`IAudioSessionManager2` → `IAudioSessionControl2`).
//!
//! Why not the ConsentStore: Windows 11 26H2 (build 26300) stopped updating
//! `CapabilityAccessManager\ConsentStore\microphone\*\LastUsedTimeStart/Stop`
//! in the registry — the values froze on the update date — so the detector
//! never saw a mic in use and no meeting was ever recognized. Audio sessions
//! are the documented, version-stable view of the same fact.
//!
//! The pure part (session filtering, host-process attribution, `since_ms`
//! bookkeeping) is platform-neutral and unit-tested with fakes; only
//! [`WasapiSessionSource`] touches COM.

use std::collections::{BTreeSet, HashMap};

use super::consent::{path_file_name, MicUsage};

/// One WASAPI session on a capture endpoint, as reported by
/// `IAudioSessionControl2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureSession {
    pub pid: u32,
    /// `GetState() == AudioSessionStateActive`: a capture stream is running.
    pub active: bool,
    /// `IsSystemSoundsSession() == S_OK` — never a user app.
    pub system_sounds: bool,
}

/// What the attribution step needs to know about a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    pub exe_path: String,
    pub parent_pid: Option<u32>,
}

/// pid → process facts. The Windows implementation reads
/// `QueryFullProcessImageNameW` + a ToolHelp snapshot; tests use a map.
pub trait ProcessLookup {
    fn lookup(&self, pid: u32) -> Option<ProcessInfo>;
}

/// Shared runtimes that capture audio *on behalf of* another app. Their
/// sessions are attributed to the nearest ancestor that is not one of these,
/// so new Teams (`ms-teams.exe` hosting WebView2) matches its rule — the
/// Windows analogue of the macOS "responsible process" fallback.
pub const HOST_PROCESS_EXES: &[&str] = &["msedgewebview2.exe"];

/// Upper bound on the parent walk; also stops pid-reuse cycles.
const MAX_HOST_HOPS: usize = 8;

fn is_host_exe(exe_path: &str) -> bool {
    let name = path_file_name(exe_path);
    HOST_PROCESS_EXES
        .iter()
        .any(|host| host.eq_ignore_ascii_case(name))
}

/// Exe path the session of `pid` should be attributed to: the process itself,
/// or — for a [`HOST_PROCESS_EXES`] runtime — its nearest non-host ancestor.
/// Falls back to the host itself when no such ancestor resolves.
pub fn attributed_exe_path(pid: u32, lookup: &impl ProcessLookup) -> Option<String> {
    let own = lookup.lookup(pid)?;
    if !is_host_exe(&own.exe_path) {
        return Some(own.exe_path);
    }
    let mut parent = own.parent_pid;
    for _ in 0..MAX_HOST_HOPS {
        let Some(info) = parent.and_then(|p| lookup.lookup(p)) else {
            break;
        };
        if !is_host_exe(&info.exe_path) {
            return Some(info.exe_path);
        }
        parent = info.parent_pid;
    }
    Some(own.exe_path)
}

/// Distinct exe paths currently capturing, from every endpoint's sessions.
/// Inactive sessions, the system-sounds session and pid 0 are skipped.
pub fn active_exe_paths(sessions: &[CaptureSession], lookup: &impl ProcessLookup) -> Vec<String> {
    sessions
        .iter()
        .filter(|s| s.active && !s.system_sounds && s.pid != 0)
        .filter_map(|s| attributed_exe_path(s.pid, lookup))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Gives each capturing exe a stable `since_ms` — the first tick it was seen —
/// so the detector's `detection_id` (`exe:path:since_ms`, FR-008-05) stays
/// fixed for one meeting and changes for the next one (AC-008-07). An exe
/// that stops capturing is forgotten.
#[derive(Debug, Default)]
pub struct FirstSeen {
    seen: HashMap<String, i64>,
    last_stamp_ms: Option<i64>,
}

/// A gap this long between snapshots (≈ 5 missed 2 s ticks) means the monitor
/// was suppressed and nothing was observed: start every identity afresh.
pub const STALE_GAP_MS: i64 = 10_000;

impl FirstSeen {
    pub fn stamp(&mut self, exe_paths: &[String], now_ms: i64) -> Vec<MicUsage> {
        if self
            .last_stamp_ms
            .is_some_and(|last| now_ms - last > STALE_GAP_MS)
        {
            self.seen.clear();
        }
        self.last_stamp_ms = Some(now_ms);
        self.seen = exe_paths
            .iter()
            .map(|path| {
                let since = self.seen.get(path).copied().unwrap_or(now_ms);
                (path.clone(), since)
            })
            .collect();
        exe_paths
            .iter()
            .map(|path| MicUsage {
                key: path.clone(),
                exe_path: Some(path.clone()),
                exe_name: path_file_name(path).to_string(),
                since_ms: self.seen.get(path).copied(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeProcesses(HashMap<u32, ProcessInfo>);

    impl FakeProcesses {
        fn new(entries: &[(u32, &str, Option<u32>)]) -> Self {
            Self(
                entries
                    .iter()
                    .map(|&(pid, path, parent)| {
                        (
                            pid,
                            ProcessInfo {
                                exe_path: path.to_string(),
                                parent_pid: parent,
                            },
                        )
                    })
                    .collect(),
            )
        }
    }

    impl ProcessLookup for FakeProcesses {
        fn lookup(&self, pid: u32) -> Option<ProcessInfo> {
            self.0.get(&pid).cloned()
        }
    }

    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    const ZOOM: &str = r"C:\Users\u\AppData\Roaming\Zoom\bin\Zoom.exe";
    const TEAMS: &str = r"C:\Program Files\WindowsApps\MSTeams_1\ms-teams.exe";
    const WEBVIEW: &str =
        r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\msedgewebview2.exe";

    fn session(pid: u32) -> CaptureSession {
        CaptureSession {
            pid,
            active: true,
            system_sounds: false,
        }
    }

    #[test]
    fn only_active_user_sessions_count() {
        let procs = FakeProcesses::new(&[(10, CHROME, None), (20, ZOOM, None)]);
        let sessions = [
            CaptureSession {
                active: false,
                ..session(10)
            },
            CaptureSession {
                system_sounds: true,
                ..session(20)
            },
            session(0),
        ];
        assert!(active_exe_paths(&sessions, &procs).is_empty());

        let paths = active_exe_paths(&[session(20)], &procs);
        assert_eq!(paths, vec![ZOOM.to_string()]);
    }

    #[test]
    fn same_exe_on_two_endpoints_is_one_usage() {
        // Chrome's audio service and a second mic both show sessions.
        let procs = FakeProcesses::new(&[(10, CHROME, None), (11, CHROME, Some(10))]);
        let paths = active_exe_paths(&[session(10), session(11), session(10)], &procs);
        assert_eq!(paths, vec![CHROME.to_string()]);
    }

    #[test]
    fn unresolvable_pid_is_skipped() {
        let procs = FakeProcesses::new(&[(20, ZOOM, None)]);
        let paths = active_exe_paths(&[session(99), session(20)], &procs);
        assert_eq!(paths, vec![ZOOM.to_string()]);
    }

    #[test]
    fn webview_session_is_attributed_to_its_host_app() {
        // new Teams → msedgewebview2 (browser) → msedgewebview2 (audio).
        let procs = FakeProcesses::new(&[
            (1, TEAMS, None),
            (2, WEBVIEW, Some(1)),
            (3, WEBVIEW, Some(2)),
        ]);
        assert_eq!(attributed_exe_path(3, &procs).as_deref(), Some(TEAMS));
        assert_eq!(attributed_exe_path(1, &procs).as_deref(), Some(TEAMS));
    }

    #[test]
    fn orphan_webview_keeps_its_own_path() {
        // Parent exited (or is inaccessible): report the host itself rather
        // than dropping a real mic user.
        let procs = FakeProcesses::new(&[(3, WEBVIEW, Some(2))]);
        assert_eq!(attributed_exe_path(3, &procs).as_deref(), Some(WEBVIEW));
    }

    #[test]
    fn parent_cycle_terminates() {
        // pid reuse can make a webview look like its own ancestor.
        let procs = FakeProcesses::new(&[(2, WEBVIEW, Some(3)), (3, WEBVIEW, Some(2))]);
        assert_eq!(attributed_exe_path(3, &procs).as_deref(), Some(WEBVIEW));
    }

    #[test]
    fn host_match_ignores_case() {
        let upper = r"C:\X\MsEdgeWebView2.EXE";
        let procs = FakeProcesses::new(&[(1, TEAMS, None), (2, upper, Some(1))]);
        assert_eq!(attributed_exe_path(2, &procs).as_deref(), Some(TEAMS));
    }

    #[test]
    fn usage_carries_exe_name_and_path() {
        let mut first_seen = FirstSeen::default();
        let usages = first_seen.stamp(&[ZOOM.to_string()], 5_000);
        assert_eq!(
            usages,
            vec![MicUsage {
                key: ZOOM.to_string(),
                exe_path: Some(ZOOM.to_string()),
                exe_name: "Zoom.exe".to_string(),
                since_ms: Some(5_000),
            }]
        );
    }

    #[test]
    fn since_ms_is_stable_while_capturing_and_resets_after_release() {
        let mut first_seen = FirstSeen::default();
        let zoom = vec![ZOOM.to_string()];

        assert_eq!(first_seen.stamp(&zoom, 1_000)[0].since_ms, Some(1_000));
        // Same meeting, later tick: the identity must not move.
        assert_eq!(first_seen.stamp(&zoom, 3_000)[0].since_ms, Some(1_000));
        // Released, then a new call: a new since_ms → a new detection_id.
        assert!(first_seen.stamp(&[], 5_000).is_empty());
        assert_eq!(first_seen.stamp(&zoom, 7_000)[0].since_ms, Some(7_000));
    }

    #[test]
    fn a_long_gap_between_snapshots_starts_a_new_identity() {
        // Suppressed ticks (pause / offline / disabled) never call snapshot:
        // a call that ended and restarted meanwhile must not inherit the old
        // since_ms — the detector keeps dismissed ids across a pause.
        let mut first_seen = FirstSeen::default();
        let zoom = vec![ZOOM.to_string()];
        assert_eq!(first_seen.stamp(&zoom, 1_000)[0].since_ms, Some(1_000));
        let after_pause = 1_000 + STALE_GAP_MS + 1;
        assert_eq!(
            first_seen.stamp(&zoom, after_pause)[0].since_ms,
            Some(after_pause)
        );
        // Normal cadence right after keeps the new identity.
        assert_eq!(
            first_seen.stamp(&zoom, after_pause + 2_000)[0].since_ms,
            Some(after_pause)
        );
    }
}

// ---------------------------------------------------------------------------
// Windows implementation (COM / WASAPI + ToolHelp)
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod imp {
    use std::cell::OnceCell;
    use std::collections::HashMap;
    use std::io;

    use windows::core::Interface;
    use windows::Win32::Foundation::{CloseHandle, S_OK};
    use windows::Win32::Media::Audio::{
        eCapture, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    use super::super::consent::{MicUsage, MicUsageSource};
    use super::super::window_snapshot::process_image_name;
    use super::{
        active_exe_paths, is_host_exe, CaptureSession, FirstSeen, ProcessInfo, ProcessLookup,
    };

    /// S1 for the Windows monitor: polled every [`crate::meeting::POLL_INTERVAL`]
    /// (the trait's default `wait_for_change` sleep — WASAPI has no cheap
    /// "any capture session changed state" notification across endpoints).
    pub struct WasapiSessionSource {
        first_seen: FirstSeen,
        com_ready: bool,
    }

    impl WasapiSessionSource {
        pub fn new() -> Self {
            Self {
                first_seen: FirstSeen::default(),
                com_ready: false,
            }
        }
    }

    impl Default for WasapiSessionSource {
        fn default() -> Self {
            Self::new()
        }
    }

    impl MicUsageSource for WasapiSessionSource {
        fn snapshot(&mut self) -> io::Result<Vec<MicUsage>> {
            if !self.com_ready {
                // SAFETY: initializes COM on the monitor thread that owns this
                // source; S_FALSE / RPC_E_CHANGED_MODE still leave the thread
                // in an apartment where the calls below are valid.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                self.com_ready = true;
            }
            let sessions = capture_sessions().map_err(io::Error::other)?;
            let paths = active_exe_paths(&sessions, &Win32Processes::default());
            Ok(self.first_seen.stamp(&paths, crate::tray::now_unix_ms()))
        }
    }

    /// Every session on every active capture endpoint. A device or session
    /// that fails to open is skipped — one broken driver must not blind the
    /// detector to the other microphones.
    fn capture_sessions() -> windows::core::Result<Vec<CaptureSession>> {
        // SAFETY: plain COM calls on interfaces owned by this function, on a
        // thread where COM was initialized by `snapshot`.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut sessions = Vec::new();
            for index in 0..devices.GetCount()? {
                let Ok(device) = devices.Item(index) else {
                    continue;
                };
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                sessions.extend(endpoint_sessions(&manager));
            }
            Ok(sessions)
        }
    }

    fn endpoint_sessions(manager: &IAudioSessionManager2) -> Vec<CaptureSession> {
        // SAFETY: COM calls on interfaces kept alive by `manager` / locals.
        unsafe {
            let Ok(list) = manager.GetSessionEnumerator() else {
                return Vec::new();
            };
            (0..list.GetCount().unwrap_or(0))
                .filter_map(|index| list.GetSession(index).ok())
                .filter_map(|control| {
                    let control2 = control.cast::<IAudioSessionControl2>().ok()?;
                    Some(CaptureSession {
                        // A session shared by several processes reports
                        // AUDCLNT_S_NO_SINGLE_PROCESS (Ok(0)) and is skipped
                        // by the `pid != 0` filter — no single owner to rule on.
                        pid: control2.GetProcessId().unwrap_or(0),
                        active: control
                            .GetState()
                            .is_ok_and(|state| state == AudioSessionStateActive),
                        system_sounds: control2.IsSystemSoundsSession() == S_OK,
                    })
                })
                .collect()
        }
    }

    /// Live process facts for one tick. The parent pid is only resolved for
    /// [`super::HOST_PROCESS_EXES`] — the only processes attribution walks up
    /// from — so the common tick never takes a ToolHelp snapshot, and a tick
    /// with several WebView2 sessions takes exactly one.
    #[derive(Default)]
    struct Win32Processes {
        parents: OnceCell<HashMap<u32, u32>>,
    }

    impl ProcessLookup for Win32Processes {
        fn lookup(&self, pid: u32) -> Option<ProcessInfo> {
            let exe_path = process_image_name(pid)?;
            let parent_pid = if is_host_exe(&exe_path) {
                self.parents.get_or_init(parent_map).get(&pid).copied()
            } else {
                None
            };
            Some(ProcessInfo {
                exe_path,
                parent_pid,
            })
        }
    }

    fn parent_map() -> HashMap<u32, u32> {
        let mut parents = HashMap::new();
        // SAFETY: `entry.dwSize` is set as Process32*W require, and the
        // snapshot handle is closed before returning.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return parents;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        parents
    }
}

#[cfg(target_os = "windows")]
pub use imp::WasapiSessionSource;

/// Manual check against the real machine: open the mic in another app, then
/// `cargo test --lib meeting::audio_sessions::live -- --ignored --nocapture`.
#[cfg(all(test, target_os = "windows"))]
mod live {
    use super::super::consent::MicUsageSource;
    use super::WasapiSessionSource;

    #[test]
    #[ignore = "opens the real default microphone of this machine"]
    fn sees_this_process_while_it_captures() {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let device = cpal::default_host()
            .default_input_device()
            .expect("a default microphone");
        let config = device.default_input_config().expect("input config");
        let stream = device
            .build_input_stream(
                &config.into(),
                |_: &[f32], _: &cpal::InputCallbackInfo| {},
                |e| eprintln!("stream error: {e}"),
                None,
            )
            .expect("open input stream");
        stream.play().expect("start capture");
        std::thread::sleep(std::time::Duration::from_millis(1_500));

        let usages = WasapiSessionSource::new()
            .snapshot()
            .expect("WASAPI capture sessions");
        eprintln!("CAPTURING NOW: {usages:#?}");
        let me = std::env::current_exe().expect("own exe");
        assert!(
            usages
                .iter()
                .any(|u| u.exe_path.as_deref().map(std::path::Path::new) == Some(me.as_path())),
            "own capture session not reported"
        );
        drop(stream);
    }
}
