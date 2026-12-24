import assert from "node:assert/strict";
import {
  CONFIRMATION_MS,
  COLLAPSE_AFTER_MS,
  CHECKIN_COUNTDOWN_MS,
  countdownExpiry,
  isWarningKind,
  meetingMenuItems,
  noticeActionFor,
  noticeCardHeight,
  NOTE_SAVED_MS,
  NOTICE_AUTO_DISMISS_MS,
  reportedWindowHeight,
  resolveToastView,
  toastCountdownMs,
  toastCountdownRunning,
  startsRecording,
  toastWindowHeight,
  type MeetingDetection,
  type ToastNotice,
  type ToastStateEvent,
  type ToastViewInput,
} from "./toastView";

const detection: MeetingDetection = {
  detection_id: "d1",
  app_label: "Google Meet",
  exe: "chrome.exe",
  action: "ask",
  started_at: 123,
};

const notice: ToastNotice = { kind: "warning", message: "mic fallback" };

const idle: ToastStateEvent = {
  collapsed: false,
  detection: null,
  notice: null,
};
const meeting: ToastStateEvent = { collapsed: false, detection, notice: null };

const base: ToastViewInput = {
  state: meeting,
  hovered: false,
  menuOpen: false,
  confirming: null,
};

// Nothing to show → hidden; collapsed → hidden (the amber dot lives on the
// Flow Bar, FR-008-10/12).
assert.equal(resolveToastView({ ...base, state: idle }), "hidden");
assert.equal(
  resolveToastView({ ...base, state: { ...meeting, collapsed: true } }),
  "hidden",
);
assert.equal(
  resolveToastView({
    ...base,
    state: { collapsed: true, detection: null, notice },
  }),
  "hidden",
);

// The detection card is always expanded (FR-008-07/08) — no hover needed.
assert.equal(resolveToastView(base), "expanded");
assert.equal(resolveToastView({ ...base, hovered: true }), "expanded");
assert.equal(resolveToastView({ ...base, menuOpen: true }), "expanded");

// Confirmation outranks expansion and survives hover loss (FR-008-09).
assert.equal(
  resolveToastView({ ...base, confirming: "Google Meet" }),
  "confirming",
);
assert.equal(
  resolveToastView({ ...base, hovered: true, confirming: "Google Meet" }),
  "confirming",
);
// A cleared detection drops the confirmation instead of ghosting it.
assert.equal(
  resolveToastView({ ...base, state: idle, confirming: "Google Meet" }),
  "hidden",
);

// Generic toast://show notices: compact, expand on hover.
const noticed: ToastViewInput = {
  ...base,
  state: { collapsed: false, detection: null, notice },
};
assert.equal(resolveToastView(noticed), "notice");
assert.equal(
  resolveToastView({ ...noticed, hovered: true }),
  "notice-expanded",
);

// T-069 (AC-008-05): notices carrying a known action open expanded without
// hover — the "Continuar gravando" button must be reachable inside 15 s.
const autoStopNotice: ToastNotice = {
  kind: "meeting_auto_stop",
  message: "A reunião terminou — finalizando a gravação em 15 s…",
  action: "continue_recording",
};
assert.equal(
  resolveToastView({
    ...base,
    state: { collapsed: false, detection: null, notice: autoStopNotice },
  }),
  "notice-expanded",
);
const limitNotice: ToastNotice = {
  kind: "meeting_limit",
  message: "limite em 5 min",
  action: "extend_30",
};
assert.equal(
  resolveToastView({
    ...base,
    state: { collapsed: false, detection: null, notice: limitNotice },
  }),
  "notice-expanded",
);
// FR-009-09/AC-009-08: the silence check-in opens expanded — Continuar /
// Parar must be clickable immediately — and is exempt from the 60 s
// collapse so it survives its 2-minute response window.
const checkinNotice: ToastNotice = {
  kind: "meeting_checkin",
  message: "Ainda em reunião?",
  action: "checkin",
};
assert.equal(
  resolveToastView({
    ...base,
    state: { collapsed: false, detection: null, notice: checkinNotice },
  }),
  "notice-expanded",
);
// Every toast carries the ✕ countdown ring: 30 s by default, the check-in
// keeps its 2-min answer window; nothing on screen → no countdown.
const noticeState = (n: ToastNotice): ToastStateEvent => ({
  collapsed: false,
  detection: null,
  notice: n,
});
assert.equal(toastCountdownMs(meeting), COLLAPSE_AFTER_MS);
assert.equal(toastCountdownMs(noticeState(notice)), NOTICE_AUTO_DISMISS_MS);
assert.equal(
  toastCountdownMs(noticeState(checkinNotice)),
  CHECKIN_COUNTDOWN_MS,
);
assert.equal(CHECKIN_COUNTDOWN_MS, 120_000);
assert.equal(NOTICE_AUTO_DISMISS_MS, 30_000);
assert.equal(toastCountdownMs(idle), null);
// A detection outranks a notice (the card shown is the meeting card).
assert.equal(
  toastCountdownMs({ collapsed: false, detection, notice: checkinNotice }),
  COLLAPSE_AFTER_MS,
);
// Detection cards collapse to the amber dot; notices are dismissed.
assert.equal(countdownExpiry(meeting), "collapse");
assert.equal(countdownExpiry(noticeState(notice)), "dismiss");
assert.equal(countdownExpiry(idle), null);
const checkin = noticeActionFor("checkin");
assert.equal(checkin?.command, "meeting_checkin_respond");
assert.deepEqual(checkin?.args, { keepRecording: true });
assert.equal(checkin?.secondary?.command, "meeting_checkin_respond");
assert.deepEqual(checkin?.secondary?.args, { keepRecording: false });

// FR-009-22: retry_processing needs the notice's meeting_id — without it
// the action is unanswerable and the notice stays compact.
const retryNotice: ToastNotice = {
  kind: "meeting_error",
  message: "falha ao processar",
  action: "retry_processing",
};
assert.equal(noticeActionFor("retry_processing"), null);
assert.equal(noticeActionFor("retry_processing", null), null);
const retry = noticeActionFor("retry_processing", "m-1");
assert.equal(retry?.command, "meeting_retry_processing");
assert.equal(retry?.needsMeetingId, true);
assert.equal(
  resolveToastView({
    ...base,
    state: {
      collapsed: false,
      detection: null,
      notice: { ...retryNotice, meeting_id: "m-1" },
    },
  }),
  "notice-expanded",
);
assert.equal(
  resolveToastView({
    ...base,
    state: { collapsed: false, detection: null, notice: retryNotice },
  }),
  "notice",
);

// open_summary_settings shows the Hub and deep-links Settings → General.
const summaryNotice = noticeActionFor("open_summary_settings");
assert.equal(summaryNotice?.command, "show_main_window_command");
assert.equal(summaryNotice?.navigateSection, "settings");
assert.equal(summaryNotice?.navigateSettingsTab, "intelligence/summaries");

// Actions the toast cannot answer inline keep the compact notice face.
assert.equal(
  resolveToastView({
    ...base,
    state: {
      collapsed: false,
      detection: null,
      notice: { kind: "meeting_consent", message: "x", action: "open_consent" },
    },
  }),
  "notice",
);
// FR-009-02: the post-start consent reminder carries `copy_consent` — the
// "Copiar aviso" inline action, expanded face, clipboard on click.
// FR-007-04: "Nota salva" is brief and opens the Notes page; losing the note
// is a warning that stays longer and has nothing to open.
const noteSaved = noticeActionFor("open_notes");
assert.equal(noteSaved?.command, "show_main_window_command");
assert.equal(noteSaved?.navigateSection, "notes");
assert.equal(noticeActionFor("retry_note_save")?.command, "note_retry_unsaved");
const noteNotice = (kind: string): ToastStateEvent => ({
  collapsed: false,
  detection: null,
  notice: { kind, message: "x", action: null },
});
assert.equal(toastCountdownMs(noteNotice("note_saved")), NOTE_SAVED_MS);
assert.equal(
  toastCountdownMs(noteNotice("note_save_failed")),
  NOTICE_AUTO_DISMISS_MS,
);
assert.equal(isWarningKind("note_saved"), false);
assert.equal(isWarningKind("note_save_failed"), true);

const copyNotice = noticeActionFor("copy_consent");
assert.equal(copyNotice?.command, "meeting_consent_copy");
assert.equal(copyNotice?.labelKey, "copyNotice");
assert.equal(copyNotice?.copiesTextToClipboard, true);
assert.equal(
  resolveToastView({
    ...base,
    state: {
      collapsed: false,
      detection: null,
      notice: { kind: "meeting_consent", message: "x", action: "copy_consent" },
    },
  }),
  "notice-expanded",
);
assert.equal(
  noticeActionFor("continue_recording")?.command,
  "meeting_continue_recording",
);
// T-069: an auto-start detection never renders the ask prompt — the
// overlay feeds `confirming = app_label` into the resolver on the very
// first paint, so it lands on the "Gravando · <App>" face directly.
assert.equal(
  resolveToastView({
    ...base,
    state: {
      collapsed: false,
      detection: { ...detection, action: "auto_start" },
      notice: null,
    },
    confirming: "Google Meet",
  }),
  "confirming",
);

// Which actions end in the "Gravando · <App>" confirmation (FR-008-09).
assert.equal(startsRecording("start"), true);
assert.equal(startsRecording("start_mic_only"), true);
assert.equal(startsRecording("always"), true);
assert.equal(startsRecording("never"), false);
assert.equal(startsRecording("ignore_meeting"), false);
assert.equal(startsRecording("dismiss"), false);

// The ▾ menu, in spec order (FR-008-08).
assert.deepEqual(
  meetingMenuItems().map((i) => i.action),
  ["start_mic_only", "always", "never", "ignore_meeting"],
);

// Timings per spec.
assert.equal(COLLAPSE_AFTER_MS, 30_000);
assert.equal(CONFIRMATION_MS, 3_000);

// Window heights track the view; hidden reports 0 (never requested anyway).
assert.equal(toastWindowHeight("hidden", false), 0);
assert.equal(toastWindowHeight("confirming", false), 88);
assert.equal(toastWindowHeight("notice", false), 96); // 64 card + 32 pad
assert.equal(toastWindowHeight("expanded", false), 104); // 72 card + 32 pad
assert.equal(toastWindowHeight("expanded", true), 272); // + 168 menu
assert.equal(toastWindowHeight("notice-expanded", false), 144); // 112 + 32
assert.equal(toastWindowHeight("notice-expanded", true), 144);

// Notice card height per wrapped line count (1–4 lines, the clamp): the
// action row is always part of the card, so the window never clips the
// "Tentar novamente" button when the message wraps.
assert.equal(noticeCardHeight(1, false), 64); // 16 + 32 icon + 16
assert.equal(noticeCardHeight(2, false), 68); // 16 + 36 text + 16
assert.equal(noticeCardHeight(3, false), 86);
assert.equal(noticeCardHeight(4, false), 104);
assert.equal(noticeCardHeight(1, true), 112); // + 12 gap + 36 button
assert.equal(noticeCardHeight(2, true), 116);
assert.equal(noticeCardHeight(3, true), 134);
assert.equal(noticeCardHeight(4, true), 152);
// Past the clamp the message stops growing.
assert.equal(noticeCardHeight(9, true), noticeCardHeight(4, true));
assert.equal(noticeCardHeight(0, false), noticeCardHeight(1, false));

// Reported window height = the card's full content (scrollHeight covers
// anything the card's overflow clips) + 32 px stage padding; the per-view
// map only stands in before the card is measured.
assert.equal(
  reportedWindowHeight({ offsetHeight: 112, scrollHeight: 112 }, 96),
  144,
);
assert.equal(
  reportedWindowHeight({ offsetHeight: 104, scrollHeight: 152 }, 96),
  184,
);
assert.equal(
  reportedWindowHeight({ offsetHeight: 0, scrollHeight: 0 }, 96),
  96,
);
assert.equal(reportedWindowHeight(null, 144), 144);
for (let lines = 1; lines <= 4; lines++) {
  const card = noticeCardHeight(lines, true);
  assert.equal(
    reportedWindowHeight({ offsetHeight: card, scrollHeight: card }, 0),
    card + 32,
  );
}

// Warning kinds render the amber alert icon (the Claude reconnect included).
assert.equal(isWarningKind("meeting_error"), true);
assert.equal(isWarningKind("claude_reconnect"), true);
assert.equal(isWarningKind("meeting_summary_pending"), true);
assert.equal(isWarningKind("info"), false);
assert.equal(isWarningKind(undefined), false);

// "Reconectar" runs the in-app Claude login — no meeting id needed.
const reconnect = noticeActionFor("reconnect_claude");
assert.equal(reconnect?.command, "cli_agent_reconnect_claude");
assert.equal(reconnect?.labelKey, "reconnectClaude");

console.log("toastView tests passed");

// Optional app icon (data URI PNG) rides on the detection; absent/null is valid.
const withIcon: MeetingDetection = {
  ...detection,
  icon: "data:image/png;base64,AAAA",
};
const withNullIcon: MeetingDetection = { ...detection, icon: null };
assert.equal(withIcon.icon, "data:image/png;base64,AAAA");
assert.equal(withNullIcon.icon, null);
assert.equal(detection.icon, undefined);

// The ✕ countdown ring (FR-008-10), shared by every toast: ticks on the
// meeting card and on notices, pauses while the cursor is over the card,
// keyboard focus is inside it, or the ▾ menu is open (WCAG 2.2.1: the user
// controls the time limit).
const ringIdle = { hovered: false, focused: false, menuOpen: false };
for (const view of ["expanded", "notice", "notice-expanded"] as const) {
  assert.equal(toastCountdownRunning(view, ringIdle), true, view);
  assert.equal(
    toastCountdownRunning(view, { ...ringIdle, hovered: true }),
    false,
  );
  assert.equal(
    toastCountdownRunning(view, { ...ringIdle, focused: true }),
    false,
  );
  assert.equal(
    toastCountdownRunning(view, { ...ringIdle, menuOpen: true }),
    false,
  );
}
assert.equal(toastCountdownRunning("confirming", ringIdle), false);
assert.equal(toastCountdownRunning("hidden", ringIdle), false);
