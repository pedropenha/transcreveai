//! Keeps the Claude Code sign-in usable for meeting summaries without the
//! user ever touching a terminal (the audience is not technical).
//!
//! - Checks `claude auth status` when the app starts, when a meeting starts
//!   recording and every [`CHECK_EVERY`] — only while the summary provider
//!   is `cli_agent/claude`.
//! - A missing/expired login shows the `claude_reconnect` toast with the
//!   **Reconectar** button. The button runs `claude auth login` with no
//!   console window (the browser opens; the CLI's localhost callback
//!   finishes the sign-in) and polls `auth status` until `loggedIn: true`.
//! - Once signed in again, meetings whose summary was left pending are
//!   re-summarized (summary only — the transcript is kept).
//!
//! Nothing user-facing names a command or a technical cause.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Listener, Manager};

use crate::llm::cli_agent::{self, ClaudeAuthState, CLAUDE_PROVIDER_ID};
use crate::meeting::session::{ToastPayload, MEETING_STATE_EVENT, TOAST_SHOW_EVENT};
use crate::settings::get_settings;

/// Periodic re-check while the app runs.
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
/// First check after start-up — lets the windows and the toast settle.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(15);
/// `auth status` polling while the browser sign-in is open.
const LOGIN_POLL_EVERY: Duration = Duration::from_secs(2);
/// The sign-in is abandoned (process killed, button offered again) after this.
const LOGIN_GIVE_UP_AFTER: Duration = Duration::from_secs(5 * 60);

/// Toast kinds and the button action (see `src/toast/toastView.ts`).
pub const RECONNECT_TOAST_KIND: &str = "claude_reconnect";
pub const RECONNECT_ACTION: &str = "reconnect_claude";
const RECONNECTING_TOAST_KIND: &str = "claude_reconnecting";
const RECONNECTED_TOAST_KIND: &str = "claude_reconnected";

/// What the app does after learning the sign-in state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reaction {
    /// Show the "reconnect" toast.
    PromptReconnect,
    /// Signed in: re-run summaries left pending by an expired login.
    ResumePending,
    Nothing,
}

/// Pure bookkeeping so the toast is shown once per lapse, never while a
/// sign-in is already open, and pending summaries resume once it is back.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    /// The reconnect toast was shown for the current lapse.
    prompted: bool,
    /// A `claude auth login` is running.
    reconnecting: bool,
    /// `auth status` reported logged out since the last resume — a later
    /// "logged in" is a real comeback worth resuming for.
    lapsed: bool,
    /// The first "logged in" after start-up resumed meetings left pending
    /// by a previous run.
    resumed_once: bool,
}

impl Tracker {
    /// A periodic/start-up/meeting-start probe answered.
    pub(crate) fn on_status(&mut self, state: ClaudeAuthState) -> Reaction {
        match state {
            ClaudeAuthState::LoggedIn => {
                // `auth status` only reads the local credentials: it can say
                // "logged in" while the token is already refused. Resume only
                // on a real comeback (or once after start-up), never on every
                // check — otherwise a stale token loops resume → failure →
                // toast every 30 minutes.
                let resume = (self.lapsed || !self.resumed_once) && !self.reconnecting;
                if resume {
                    self.lapsed = false;
                    self.resumed_once = true;
                    self.prompted = false;
                    Reaction::ResumePending
                } else {
                    Reaction::Nothing
                }
            }
            ClaudeAuthState::LoggedOut if self.reconnecting || self.prompted => {
                self.lapsed = true;
                Reaction::Nothing
            }
            ClaudeAuthState::LoggedOut => {
                self.lapsed = true;
                self.prompted = true;
                Reaction::PromptReconnect
            }
            ClaudeAuthState::Unknown => Reaction::Nothing,
        }
    }

    /// A summary just failed on the expired login: the user must hear about
    /// it even if an earlier toast was ignored — unless a sign-in is open.
    pub(crate) fn on_login_failure(&mut self) -> Reaction {
        if self.reconnecting {
            return Reaction::Nothing;
        }
        self.prompted = true;
        Reaction::PromptReconnect
    }

    /// The **Reconectar** button. `false` = a sign-in is already running.
    pub(crate) fn begin_reconnect(&mut self) -> bool {
        if self.reconnecting {
            return false;
        }
        self.reconnecting = true;
        true
    }

    /// The sign-in finished (`signed_in`) or was abandoned.
    pub(crate) fn end_reconnect(&mut self, signed_in: bool) -> Reaction {
        self.reconnecting = false;
        if signed_in {
            self.prompted = false;
            self.lapsed = false;
            self.resumed_once = true;
            Reaction::ResumePending
        } else {
            // Offer the button again.
            self.prompted = true;
            Reaction::PromptReconnect
        }
    }
}

/// Whether a running sign-in is over. `exited`: the login process ended
/// (`Some(success)`); `before`: the status when the button was pressed.
/// `None` = keep waiting.
pub(crate) fn sign_in_outcome(
    before: ClaudeAuthState,
    exited: Option<bool>,
    now: ClaudeAuthState,
) -> Option<bool> {
    match exited {
        Some(success) => Some(success && now == ClaudeAuthState::LoggedIn),
        // Still running: a logged-out → logged-in flip is the user finishing
        // in the browser. A status that already said "logged in" (stale
        // token) proves nothing — wait for the process to finish instead.
        None if before != ClaudeAuthState::LoggedIn && now == ClaudeAuthState::LoggedIn => {
            Some(true)
        }
        None => None,
    }
}

/// Managed state.
#[derive(Default)]
pub struct ClaudeSession {
    tracker: Mutex<Tracker>,
    /// The running `claude auth login`, killed on sign-in, give-up or exit.
    login: Mutex<Option<cli_agent::LoginProcess>>,
}

impl ClaudeSession {
    fn with<R>(&self, f: impl FnOnce(&mut Tracker) -> R) -> R {
        let mut guard = self
            .tracker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut guard)
    }

    fn login_slot(&self) -> std::sync::MutexGuard<'_, Option<cli_agent::LoginProcess>> {
        self.login
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `Some(success)` once the login process ended; `None` while it runs
    /// (or when there is none).
    fn login_exited(&self) -> Option<bool> {
        self.login_slot().as_mut().and_then(|p| p.exit_status())
    }
}

/// App exit: kill a sign-in still waiting on the browser so it does not
/// outlive the app holding its callback port.
pub fn shutdown(app: &AppHandle) {
    if let Some(session) = app.try_state::<ClaudeSession>() {
        session.login_slot().take();
    }
}

/// The one field of `meeting://state` this module reads.
#[derive(serde::Deserialize)]
struct StateStatus {
    status: String,
}

/// Whether summaries run through Claude Code — the only case the checks
/// and the reconnect apply to.
fn summary_uses_claude(app: &AppHandle) -> bool {
    get_settings(app).post_process_provider_id == CLAUDE_PROVIDER_ID
}

/// Wire the checks: start-up, every meeting start, and periodically.
pub fn init(app: &AppHandle) {
    app.manage(ClaudeSession::default());

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            check(&handle).await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });

    let handle = app.clone();
    app.listen(MEETING_STATE_EVENT, move |event| {
        let Ok(state) = serde_json::from_str::<StateStatus>(event.payload()) else {
            return;
        };
        if state.status == "recording" {
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move { check(&handle).await });
        }
    });
}

/// Probe the sign-in and react (toast / resume pending summaries).
pub async fn check(app: &AppHandle) {
    if !summary_uses_claude(app) || get_settings(app).offline_mode {
        return;
    }
    let config = get_settings(app).cli_agent_config(CLAUDE_PROVIDER_ID);
    let state = cli_agent::claude_auth_state(&config).await;
    log::debug!("claude session check: {state:?}");
    let Some(session) = app.try_state::<ClaudeSession>() else {
        return;
    };
    let reaction = session.with(|t| t.on_status(state));
    react(app, reaction, None);
}

/// A summary failed because the Claude login expired — called by the
/// meeting pipeline, which keeps the meeting's summary pending.
pub fn report_login_failure(app: &AppHandle, meeting_id: &str) {
    let reaction = app
        .try_state::<ClaudeSession>()
        .map(|session| session.with(Tracker::on_login_failure))
        .unwrap_or(Reaction::PromptReconnect);
    react(app, reaction, Some(meeting_id));
}

/// The **Reconectar** button: run the browser sign-in and wait for it.
/// Returns once the sign-in started; completion is reported by toasts.
pub async fn reconnect(app: &AppHandle) -> Result<(), crate::llm::LlmError> {
    if get_settings(app).offline_mode {
        return Err(crate::llm::LlmError::Offline);
    }
    let Some(session) = app.try_state::<ClaudeSession>() else {
        return Err(crate::llm::LlmError::Provider(
            "Claude session tracking is not running".into(),
        ));
    };
    if !session.with(Tracker::begin_reconnect) {
        // Already open in the browser — remind the user where to finish.
        emit_toast(app, RECONNECTING_TOAST_KIND, None, None);
        return Ok(());
    }
    let config = get_settings(app).cli_agent_config(CLAUDE_PROVIDER_ID);
    let before = cli_agent::claude_auth_state(&config).await;
    match cli_agent::start_claude_login(&config) {
        Ok(login) => *session.login_slot() = Some(login),
        Err(e) => {
            session.with(|t| t.end_reconnect(false));
            return Err(e);
        }
    }
    log::info!("claude session: browser sign-in started");
    emit_toast(app, RECONNECTING_TOAST_KIND, None, None);

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        use futures_util::FutureExt;
        let signed_in = std::panic::AssertUnwindSafe(wait_for_sign_in(&handle, &config, before))
            .catch_unwind()
            .await
            .unwrap_or_else(|_| {
                log::error!("claude session: sign-in watcher panicked");
                false
            });
        let Some(session) = handle.try_state::<ClaudeSession>() else {
            return;
        };
        // Kills `claude auth login` if it is still waiting.
        session.login_slot().take();
        log::info!("claude session: sign-in finished (signed_in={signed_in})");
        let reaction = session.with(|t| t.end_reconnect(signed_in));
        if signed_in {
            emit_toast(&handle, RECONNECTED_TOAST_KIND, None, None);
        }
        react(&handle, reaction, None);
    });
    Ok(())
}

async fn wait_for_sign_in(
    app: &AppHandle,
    config: &crate::settings::CliAgentConfig,
    before: ClaudeAuthState,
) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < LOGIN_GIVE_UP_AFTER {
        tokio::time::sleep(LOGIN_POLL_EVERY).await;
        let exited = app
            .try_state::<ClaudeSession>()
            .and_then(|s| s.login_exited());
        let now = cli_agent::claude_auth_state(config).await;
        if let Some(done) = sign_in_outcome(before, exited, now) {
            return done;
        }
    }
    false
}

fn react(app: &AppHandle, reaction: Reaction, meeting_id: Option<&str>) {
    match reaction {
        Reaction::PromptReconnect => emit_toast(
            app,
            RECONNECT_TOAST_KIND,
            Some(RECONNECT_ACTION),
            meeting_id,
        ),
        Reaction::ResumePending => {
            if let Some(processor) =
                app.try_state::<crate::meeting::postprocess::MeetingPostProcessor>()
            {
                processor.resume_pending_summaries();
            }
        }
        Reaction::Nothing => {}
    }
}

fn emit_toast(app: &AppHandle, kind: &str, action: Option<&str>, meeting_id: Option<&str>) {
    let pt = get_settings(app).app_language == "pt-BR";
    let payload = ToastPayload {
        kind: kind.to_string(),
        message: toast_message(kind, meeting_id.is_some(), pt).to_string(),
        action: action.map(str::to_string),
        meeting_id: meeting_id.map(str::to_string),
    };
    if let Err(e) = app.emit(TOAST_SHOW_EVENT, payload) {
        log::warn!("Failed to emit {TOAST_SHOW_EVENT}: {e}");
    }
}

/// Plain-language copy — never a command or a technical cause.
pub(crate) fn toast_message(kind: &str, for_meeting: bool, pt: bool) -> &'static str {
    match (kind, for_meeting, pt) {
        (RECONNECT_TOAST_KIND, true, true) => {
            "Transcrição salva. Sua conta do Claude precisa ser reconectada — o resumo será gerado assim que ela voltar."
        }
        (RECONNECT_TOAST_KIND, true, false) => {
            "Transcript saved. Your Claude account needs to be reconnected — the summary will be created as soon as it's back."
        }
        (RECONNECT_TOAST_KIND, false, true) => {
            "Sua conta do Claude precisa ser reconectada para gerar os resumos das reuniões."
        }
        (RECONNECT_TOAST_KIND, false, false) => {
            "Your Claude account needs to be reconnected to create meeting summaries."
        }
        (RECONNECTING_TOAST_KIND, _, true) => {
            "Conclua a entrada na sua conta do Claude no navegador que acabou de abrir."
        }
        (RECONNECTING_TOAST_KIND, _, false) => {
            "Finish signing in to your Claude account in the browser that just opened."
        }
        (RECONNECTED_TOAST_KIND, _, true) => {
            "Conta do Claude reconectada. Os resumos pendentes serão gerados agora."
        }
        (RECONNECTED_TOAST_KIND, _, false) => {
            "Claude account reconnected. Pending summaries will be created now."
        }
        (_, _, true) => "Sua conta do Claude precisa de atenção.",
        (_, _, false) => "Your Claude account needs attention.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logged_out_prompts_once_per_lapse() {
        let mut t = Tracker::default();
        assert_eq!(
            t.on_status(ClaudeAuthState::LoggedOut),
            Reaction::PromptReconnect
        );
        // The periodic check must not nag every 30 minutes.
        assert_eq!(t.on_status(ClaudeAuthState::LoggedOut), Reaction::Nothing);
        // Back in → resume pending summaries and re-arm the prompt.
        assert_eq!(
            t.on_status(ClaudeAuthState::LoggedIn),
            Reaction::ResumePending
        );
        assert_eq!(
            t.on_status(ClaudeAuthState::LoggedOut),
            Reaction::PromptReconnect
        );
    }

    #[test]
    fn a_stale_logged_in_status_does_not_loop_resumes() {
        let mut t = Tracker::default();
        // First check after start-up resumes what a previous run left.
        assert_eq!(
            t.on_status(ClaudeAuthState::LoggedIn),
            Reaction::ResumePending
        );
        // The summary still fails (token refused while status says "in").
        assert_eq!(t.on_login_failure(), Reaction::PromptReconnect);
        // Later checks keep saying "logged in": no resume → failure loop.
        assert_eq!(t.on_status(ClaudeAuthState::LoggedIn), Reaction::Nothing);
        assert_eq!(t.on_status(ClaudeAuthState::LoggedIn), Reaction::Nothing);
    }

    #[test]
    fn sign_in_needs_a_real_transition() {
        use ClaudeAuthState::*;
        // Logged out → in while the browser flow runs: done.
        assert_eq!(sign_in_outcome(LoggedOut, None, LoggedIn), Some(true));
        assert_eq!(sign_in_outcome(Unknown, None, LoggedIn), Some(true));
        // Stale "logged in" before the click proves nothing until the
        // process finishes.
        assert_eq!(sign_in_outcome(LoggedIn, None, LoggedIn), None);
        assert_eq!(sign_in_outcome(LoggedIn, Some(true), LoggedIn), Some(true));
        // Still waiting in the browser.
        assert_eq!(sign_in_outcome(LoggedOut, None, LoggedOut), None);
        // The process gave up or failed.
        assert_eq!(
            sign_in_outcome(LoggedOut, Some(false), LoggedOut),
            Some(false)
        );
        assert_eq!(
            sign_in_outcome(LoggedOut, Some(true), LoggedOut),
            Some(false)
        );
    }

    #[test]
    fn unknown_status_never_acts() {
        let mut t = Tracker::default();
        assert_eq!(t.on_status(ClaudeAuthState::Unknown), Reaction::Nothing);
        assert_eq!(
            t.on_status(ClaudeAuthState::LoggedOut),
            Reaction::PromptReconnect
        );
    }

    #[test]
    fn a_failed_summary_prompts_even_after_an_ignored_toast() {
        let mut t = Tracker::default();
        t.on_status(ClaudeAuthState::LoggedOut);
        assert_eq!(t.on_login_failure(), Reaction::PromptReconnect);
    }

    #[test]
    fn nothing_is_prompted_while_a_sign_in_is_open() {
        let mut t = Tracker::default();
        assert!(t.begin_reconnect());
        assert!(
            !t.begin_reconnect(),
            "a second click must not start a second login"
        );
        assert_eq!(t.on_login_failure(), Reaction::Nothing);
        assert_eq!(t.on_status(ClaudeAuthState::LoggedOut), Reaction::Nothing);
    }

    #[test]
    fn a_finished_sign_in_resumes_pending_summaries() {
        let mut t = Tracker::default();
        t.begin_reconnect();
        assert_eq!(t.end_reconnect(true), Reaction::ResumePending);
        assert!(t.begin_reconnect(), "the button works again afterwards");
    }

    #[test]
    fn an_abandoned_sign_in_offers_the_button_again() {
        let mut t = Tracker::default();
        t.begin_reconnect();
        assert_eq!(t.end_reconnect(false), Reaction::PromptReconnect);
    }

    #[test]
    fn copy_never_mentions_a_terminal_command() {
        for kind in [
            RECONNECT_TOAST_KIND,
            RECONNECTING_TOAST_KIND,
            RECONNECTED_TOAST_KIND,
        ] {
            for for_meeting in [true, false] {
                for pt in [true, false] {
                    let text = toast_message(kind, for_meeting, pt).to_lowercase();
                    assert!(!text.contains("claude auth"), "{text}");
                    assert!(!text.contains("login"), "{text}");
                    assert!(!text.contains("terminal"), "{text}");
                    assert!(!text.contains("cli"), "{text}");
                }
            }
        }
    }
}
