/**
 * Pure view model for the meeting toast (F008 / T-062): which face the toast
 * window shows, given the backend's `toast://state` broadcast, pointer hover,
 * the ▾ menu and the post-start confirmation. Framework-free so every
 * transition is unit-tested without a DOM — the FR-008-07..10 evidence.
 *
 * State source:
 * - `toast://state` (toast.rs, broadcast to every window):
 *   `{ collapsed, detection, notice }`. `collapsed: true` means the window is
 *   hidden and the Flow Bar shows the amber reopen dot instead.
 */

/** A meeting detection forwarded by `detector://meeting`. */
export interface MeetingDetection {
  detection_id: string;
  app_label: string;
  exe: string;
  /** Rule action that produced the detection (`ask`, `auto_start`, …). */
  action?: string | null;
  started_at?: string | number | null;
  /** App icon as a PNG data URI (`data:image/png;base64,…`) or null. */
  icon?: string | null;
}

/** A generic `toast://show` warning/notice. */
export interface ToastNotice {
  kind: string;
  message: string;
  action?: unknown;
  /** Meeting the action acts on — `retry_processing` invokes
   *  `meeting_retry_processing(meetingId)`, so notices that need it but
   *  lack one render no button. Absent for detection-level notices. */
  meeting_id?: string | null;
}

/** `toast://state` payload — all keys always present (null when absent). */
export interface ToastStateEvent {
  collapsed: boolean;
  detection: MeetingDetection | null;
  notice: ToastNotice | null;
}

/** The toast's visual classes (FR-008-07..09). */
export type ToastView =
  | "hidden" // nothing to show, or collapsed to the amber dot
  | "expanded" // always: icon + "Reunião detectada" + Iniciar Notetaker ▾ (FR-008-07/08)
  | "confirming" // "Gravando · <App>" for 3 s after start (FR-008-09)
  | "notice" // generic compact informational toast (toast://show)
  | "notice-expanded"; // hovered notice (✕ dismiss visible)

export interface ToastViewInput {
  /** Latest `toast://state`. */
  state: ToastStateEvent;
  /** Pointer is over the card (window is always interactive — no
   *  click-through like the Flow Bar). */
  hovered: boolean;
  /** The ▾ action menu is open. */
  menuOpen: boolean;
  /** App label while the "Gravando · <App>" confirmation is up. */
  confirming: string | null;
}

export function resolveToastView(input: ToastViewInput): ToastView {
  const { state, hovered, confirming } = input;

  if (state.detection === null && state.notice === null) return "hidden";
  // Collapsed = the amber dot on the Flow Bar is the whole UI (FR-008-10/12).
  if (state.collapsed) return "hidden";
  // The confirmation outranks expansion: after "Iniciar Notetaker" lands the
  // toast morphs to "Gravando · <App>" regardless of where the cursor sits.
  if (confirming !== null && state.detection !== null) return "confirming";
  if (state.detection !== null) {
    return "expanded";
  }
  // Notices carrying an answerable action open expanded straight away —
  // the button must be clickable without a hover dance (AC-008-05 gives
  // the user 15 s; FR-009-09's check-in gets 2 min).
  return hovered ||
    noticeActionFor(state.notice?.action, state.notice?.meeting_id) !== null
    ? "notice-expanded"
    : "notice";
}

/** FR-008-10: the meeting card collapses after this long; the ✕ shows the
 *  remaining time as a ring, and hover or the open ▾ menu pause it. */
export const COLLAPSE_AFTER_MS = 30_000;
/** Generic notices are dismissed when their ✕ ring drains (default). */
export const NOTICE_AUTO_DISMISS_MS = 30_000;
/** FR-007-04: a saved note only needs a glance. */
export const NOTE_SAVED_MS = 5_000;
/** FR-009-09: the silence check-in keeps its whole 2-minute answer window. */
export const CHECKIN_COUNTDOWN_MS = 120_000;

/** What holds the ✕ countdown: pointer over the card, keyboard focus inside
 *  it, or the ▾ menu open (WCAG 2.2.1 — the user can stop the time limit). */
export interface CountdownHolds {
  hovered: boolean;
  focused: boolean;
  menuOpen: boolean;
}

/** Views that show a card with the ✕ countdown ring. */
const COUNTDOWN_VIEWS: ReadonlySet<ToastView> = new Set([
  "expanded",
  "notice",
  "notice-expanded",
]);

/** Whether the ✕ countdown ring of the visible toast is ticking — every
 *  toast face but the 3 s confirmation carries one. */
export function toastCountdownRunning(
  view: ToastView,
  holds: CountdownHolds,
): boolean {
  return (
    COUNTDOWN_VIEWS.has(view) &&
    !holds.hovered &&
    !holds.focused &&
    !holds.menuOpen
  );
}

/** Ring duration for what is on screen: the detection card collapses after
 *  30 s, the check-in waits 2 min, a saved note 5 s, every other notice 30 s.
 *  `null` = no card. */
export function toastCountdownMs(state: ToastStateEvent): number | null {
  if (state.detection !== null) return COLLAPSE_AFTER_MS;
  if (state.notice === null) return null;
  if (state.notice.kind === "note_saved") return NOTE_SAVED_MS;
  return state.notice.action === "checkin"
    ? CHECKIN_COUNTDOWN_MS
    : NOTICE_AUTO_DISMISS_MS;
}

/** What a drained ring does: a detection collapses to the Flow Bar's amber
 *  dot (it can be reopened); a notice is dismissed. */
export function countdownExpiry(
  state: ToastStateEvent,
): "collapse" | "dismiss" | null {
  if (state.detection !== null) return "collapse";
  return state.notice !== null ? "dismiss" : null;
}

/** `toast://show.kind` values that render the amber alert icon rather than
 *  the bell — the kind is a semantic discriminator, not a style. */
const WARNING_KINDS: ReadonlySet<string> = new Set([
  "warning",
  "error",
  "translated_dictation_error",
  "note_save_failed",
  "meeting_error",
  "meeting_warning",
  "meeting_limit",
  "meeting_auto_stop",
  "meeting_summary_pending",
  "claude_reconnect",
]);

export function isWarningKind(kind: string | undefined): boolean {
  return kind !== undefined && WARNING_KINDS.has(kind);
}
/** FR-008-09: how long the "Gravando · <App>" confirmation stays up. */
export const CONFIRMATION_MS = 3_000;

/** Actions sent to `detector_respond` (T-061 owns the command; camelCase
 *  args per the tauri-specta convention — `detectionId`). */
export type DetectorAction =
  | "start"
  | "start_mic_only"
  | "always"
  | "never"
  | "ignore_meeting"
  | "dismiss";

/** Actions that start recording — success shows "Gravando · <App>" for 3 s
 *  (FR-008-09); `always`/`never` also write the rule change server-side. */
export const RECORDING_ACTIONS: ReadonlySet<DetectorAction> = new Set([
  "start",
  "start_mic_only",
  "always",
]);

export function startsRecording(action: DetectorAction): boolean {
  return RECORDING_ACTIONS.has(action);
}

/** One button of a notice action: the raw-invoked command plus the args
 *  it carries. `needsMeetingId` buttons only exist when the notice ships
 *  a `meeting_id`. */
export interface NoticeActionButton {
  command: string;
  /** Key under `toast.*` holding the button label. */
  labelKey: string;
  /** Extra invoke args (e.g. `{ keepRecording: false }` for "Parar"). */
  args?: Record<string, unknown>;
}

/** A `toast://show` action the toast can answer inline (T-069): the
 *  button(s) an expanded notice renders. `command` is invoked raw
 *  because the name is data-driven — a `commands.*` call needs a
 *  statically known member, so dynamic dispatch stays on `invoke`. */
export interface NoticeAction extends NoticeActionButton {
  /** Second button for two-choice prompts — FR-009-09's
   *  "Continuar"/"Parar" check-in. */
  secondary?: NoticeActionButton;
  /** The command takes `{ meetingId }` from `notice.meeting_id`. */
  needsMeetingId?: boolean;
  /** Hub sidebar section to open after `command` runs (`hub://navigate`
   *  payload) — `open_summary_settings` lands on the Settings hub. */
  navigateSection?: string;
  /** Settings hub tab to land on when `navigateSection` is "settings"
   *  (see `pendingSettingsTab`). */
  navigateSettingsTab?: string;
  /** The command resolves to text to put on the clipboard — the FR-009-02
   *  reminder's "Copiar aviso" (`meeting_consent_copy` → writeText). */
  copiesTextToClipboard?: boolean;
}

/** Known notice actions, keyed by `toast://show.action`. Notices whose
 *  action is absent here render without a button — e.g. `open_consent`
 *  opens the Hub modal (MeetingConsentGate) and unknown vocabulary stays
 *  informational rather than rendering a dead button. */
const NOTICE_ACTIONS: Readonly<Record<string, NoticeAction>> = {
  // FR-008-14: "Continuar gravando" cancels the 15 s auto-stop.
  continue_recording: {
    command: "meeting_continue_recording",
    labelKey: "keepRecording",
  },
  // FR-009-08: "Estender 30 min" on the duration-limit warning.
  extend_30: { command: "meeting_extend_30", labelKey: "extend30" },
  // FR-009-09/AC-009-08: "Ainda em reunião?" — Continuar keeps recording,
  // Parar stops and processes. `meeting_checkin_respond` acts on the
  // active session, so no meeting id is needed.
  checkin: {
    command: "meeting_checkin_respond",
    labelKey: "checkinContinue",
    args: { keepRecording: true },
    secondary: {
      command: "meeting_checkin_respond",
      labelKey: "checkinStop",
      args: { keepRecording: false },
    },
  },
  // FR-009-22: fatal post-processing failure — re-runs the pipeline for
  // the meeting the notice names. No meeting id → no button (the command
  // cannot be invoked without one).
  retry_processing: {
    command: "meeting_retry_processing",
    labelKey: "retryProcessing",
    needsMeetingId: true,
  },
  // `summary_status = disabled` notice: opens the Hub on the Settings →
  // General tab, where the summary provider/key is configured.
  open_summary_settings: {
    command: "show_main_window_command",
    labelKey: "openSettings",
    navigateSection: "settings",
    navigateSettingsTab: "intelligence/summaries",
  },
  // FR-007-04: the voice note just saved; the page opens on the newest one.
  open_notes: {
    command: "show_main_window_command",
    labelKey: "openNotes",
    navigateSection: "notes",
  },
  // A voice note the database refused: the backend still has the text.
  retry_note_save: {
    command: "note_retry_unsaved",
    labelKey: "retryNoteSave",
  },
  // FR-009-02: the every-start consent reminder carries the notice text —
  // "Copiar aviso" puts it on the clipboard to paste in the meeting chat.
  copy_consent: {
    command: "meeting_consent_copy",
    labelKey: "copyNotice",
    copiesTextToClipboard: true,
  },
  // The Claude Code login expired: the app runs the sign-in itself (the
  // browser opens) and redoes pending summaries once it is back.
  reconnect_claude: {
    command: "cli_agent_reconnect_claude",
    labelKey: "reconnectClaude",
  },
};

export function noticeActionFor(
  action: unknown,
  meetingId?: string | null,
): NoticeAction | null {
  if (typeof action !== "string") return null;
  const noticeAction = NOTICE_ACTIONS[action] ?? null;
  if (noticeAction?.needsMeetingId && !meetingId) return null;
  return noticeAction;
}

export interface ToastMenuItem {
  action: DetectorAction;
  /** Key under `toast.*` in the translation files (takes `{{app}}`). */
  labelKey: string;
}

/** The ▾ menu, in spec order (FR-008-08). */
export function meetingMenuItems(): ToastMenuItem[] {
  return [
    { action: "start_mic_only", labelKey: "startMicOnly" },
    { action: "always", labelKey: "alwaysStartFor" },
    { action: "never", labelKey: "neverAskFor" },
    { action: "ignore_meeting", labelKey: "ignoreMeeting" },
  ];
}

/** Vertical padding of the toast stage around the card (16 px each side). */
export const STAGE_PADDING_PX = 32;
/** Notice layout on the 4 px grid — mirrors `.tnotice*` in ToastOverlay.css. */
const NOTICE_PAD_PX = 16;
const NOTICE_ICON_PX = 32;
const NOTICE_LINE_PX = 18;
const NOTICE_MAX_LINES = 4;
const NOTICE_ACTIONS_PX = 12 + 36; // gap + button row

/** Notice card height (CSS px) for a message wrapped over `lines` lines
 *  (clamped to 1..4, the CSS line clamp). The action row is part of the card:
 *  its height always counts, whatever the message length. */
export function noticeCardHeight(lines: number, hasActions: boolean): number {
  const clamped = Math.min(Math.max(Math.round(lines), 1), NOTICE_MAX_LINES);
  const body = Math.max(NOTICE_ICON_PX, clamped * NOTICE_LINE_PX);
  return NOTICE_PAD_PX * 2 + body + (hasActions ? NOTICE_ACTIONS_PX : 0);
}

/**
 * Window height per view in CSS px, including the stage padding. Pre-mount
 * fallback only — once the card renders, the webview reports its measured
 * height instead (see `reportedWindowHeight`). Reported to the backend via
 * `toast_set_content_height` so the native window is only ever as tall as
 * the card (no click-through dead zone, and expansion grows upward from
 * the anchored bottom edge).
 */
export function toastWindowHeight(view: ToastView, menuOpen: boolean): number {
  switch (view) {
    case "hidden":
      return 0;
    case "confirming":
      return 88; // 56 card + 32 stage padding
    case "notice":
      return noticeCardHeight(1, false) + STAGE_PADDING_PX;
    case "notice-expanded":
      return noticeCardHeight(1, true) + STAGE_PADDING_PX;
    case "expanded":
      return menuOpen ? 272 : 104; // 72 card (+168 menu) + 32 padding
  }
}

/** The card's layout box as measured by the webview. */
export interface CardMeasure {
  offsetHeight: number;
  scrollHeight: number;
}

/** Height to report for the native window: the card's full content —
 *  `scrollHeight` also covers rows the card's `overflow: hidden` would clip
 *  (the cut "Tentar novamente" button) — plus the stage padding. Falls back
 *  to the per-view estimate before the card has a size. */
export function reportedWindowHeight(
  card: CardMeasure | null,
  fallback: number,
): number {
  const measured = card ? Math.max(card.offsetHeight, card.scrollHeight) : 0;
  return measured > 0 ? Math.ceil(measured) + STAGE_PADDING_PX : fallback;
}
