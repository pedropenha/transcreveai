//! When the meeting toast stays quiet: do not disturb, full screen and
//! presentation mode (FR-008-12).

/// `QUERY_USER_NOTIFICATION_STATE` values that suppress the toast window
/// (FR-008-12): Busy, D3D full-screen, presentation mode. `QUNS_QUIET_TIME`
/// and friends do NOT suppress — the spec lists these three only.
pub(crate) const QUNS_BUSY: i32 = 2;
pub(crate) const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
pub(crate) const QUNS_PRESENTATION_MODE: i32 = 4;

/// Source for the OS "do not disturb / fullscreen" signal, behind a trait so
/// tests can drive the decision table without touching Win32.
pub trait NotificationStateSource: Send + Sync {
    /// Raw `QUERY_USER_NOTIFICATION_STATE`; `None` on platforms that cannot
    /// report one (never suppresses).
    fn raw_state(&self) -> Option<i32>;
}

/// Maps a raw notification-state query result to "suppress the toast window".
pub(crate) fn suppresses_toasts(raw: Option<i32>) -> bool {
    matches!(
        raw,
        Some(QUNS_BUSY) | Some(QUNS_RUNNING_D3D_FULL_SCREEN) | Some(QUNS_PRESENTATION_MODE)
    )
}

/// Production source: `SHQueryUserNotificationState` on Windows, no signal
/// elsewhere (macOS Focus modes are a later task; v1 detection is Windows).
#[cfg(target_os = "windows")]
struct WindowsNotificationState;

#[cfg(target_os = "windows")]
impl NotificationStateSource for WindowsNotificationState {
    fn raw_state(&self) -> Option<i32> {
        use windows::Win32::UI::Shell::SHQueryUserNotificationState;
        // SAFETY: the windows crate wraps this parameterless shell query; the
        // FFI surface is only the global notification-state read, with no
        // buffers or lifetimes involved.
        unsafe { SHQueryUserNotificationState() }
            .ok()
            .map(|state| state.0)
    }
}

#[cfg(not(target_os = "windows"))]
struct NoNotificationState;

#[cfg(not(target_os = "windows"))]
impl NotificationStateSource for NoNotificationState {
    fn raw_state(&self) -> Option<i32> {
        None
    }
}

pub(super) fn platform_notification_source() -> impl NotificationStateSource {
    #[cfg(target_os = "windows")]
    {
        WindowsNotificationState
    }
    #[cfg(not(target_os = "windows"))]
    {
        NoNotificationState
    }
}

/// Whether a meeting toast must be withheld right now (detection still runs —
/// the amber dot still lands on the Flow Bar).
pub(crate) fn meeting_toast_suppressed(source: &dyn NotificationStateSource) -> bool {
    suppresses_toasts(source.raw_state())
}
