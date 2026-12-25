/**
 * Pure helpers behind the Notes page (F007): grouping by creation day, the
 * date each row shows, search highlight and the editor's text format. No
 * React, no IPC: unit-tested in notesView.test.ts.
 */

import type { NoteSummary } from "@/bindings";
import type { SessionPhase } from "@/overlay/flowbarView";

export type NoteGroupKind =
  | "pinned"
  | "today"
  | "yesterday"
  | "last7"
  | "last30"
  | "month"
  | "year";

export interface NoteGroup {
  key: string;
  kind: NoteGroupKind;
  /** First day of the month or year of the group; null for the others. */
  date: Date | null;
  notes: NoteSummary[];
}

const DAY_MS = 86_400_000;

const fromSeconds = (seconds: number) => new Date(seconds * 1000);

/** Calendar days between two moments, immune to daylight saving changes. */
function daysBetween(earlier: Date, later: Date): number {
  const day = (d: Date) =>
    Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / DAY_MS;
  return day(later) - day(earlier);
}

function groupOf(note: NoteSummary, now: Date): Omit<NoteGroup, "notes"> {
  if (note.pinned) return { key: "pinned", kind: "pinned", date: null };
  const created = fromSeconds(note.created_at);
  const age = daysBetween(created, now);
  if (age <= 0) return { key: "today", kind: "today", date: null };
  if (age === 1) return { key: "yesterday", kind: "yesterday", date: null };
  if (age <= 7) return { key: "last7", kind: "last7", date: null };
  if (age <= 30) return { key: "last30", kind: "last30", date: null };
  const year = created.getFullYear();
  if (year !== now.getFullYear()) {
    return { key: `y${year}`, kind: "year", date: new Date(year, 0, 1) };
  }
  const month = created.getMonth();
  return {
    key: `m${year}-${month}`,
    kind: "month",
    date: new Date(year, month, 1),
  };
}

/** FR-007-06: pinned first, then by creation date. `notes` come newest first. */
export function groupNotes(
  notes: readonly NoteSummary[],
  now: Date,
): NoteGroup[] {
  const groups = new Map<string, NoteGroup>();
  const pinnedFirst = [
    ...notes.filter((note) => note.pinned),
    ...notes.filter((note) => !note.pinned),
  ];
  for (const note of pinnedFirst) {
    const group = groupOf(note, now);
    const current = groups.get(group.key);
    if (current) current.notes.push(note);
    else groups.set(group.key, { ...group, notes: [note] });
  }
  return [...groups.values()];
}

/** Keep only the first `limit` notes, dropping the groups left empty. */
export function takeNotes(
  groups: readonly NoteGroup[],
  limit: number,
): NoteGroup[] {
  let left = limit;
  return groups.flatMap((group) => {
    if (left <= 0) return [];
    const notes = group.notes.slice(0, left);
    left -= notes.length;
    return [{ ...group, notes }];
  });
}

export type DateStyle = "time" | "weekday" | "date";

/** FR-007-13: today shows the hour, the last days their weekday, then a date. */
export function rowDateStyle(createdAt: number, now: Date): DateStyle {
  const age = daysBetween(fromSeconds(createdAt), now);
  if (age <= 0) return "time";
  // Seven days ago has today's weekday: only the date tells them apart.
  return age < 7 ? "weekday" : "date";
}

const ROW_DATE_OPTIONS: Readonly<
  Record<DateStyle, Intl.DateTimeFormatOptions>
> = {
  time: { hour: "2-digit", minute: "2-digit" },
  weekday: { weekday: "long" },
  date: { day: "2-digit", month: "2-digit", year: "numeric" },
};

export function rowDate(createdAt: number, now: Date, locale: string): string {
  const options = ROW_DATE_OPTIONS[rowDateStyle(createdAt, now)];
  return new Intl.DateTimeFormat(locale, options).format(
    fromSeconds(createdAt),
  );
}

export interface NoteStamp {
  created: string;
  /** Null while the note shows the same date and time it was created at. */
  edited: string | null;
}

/** FR-007-15: the full dates at the top of the open note. */
export function noteStamp(
  createdAt: number,
  updatedAt: number,
  locale: string,
): NoteStamp {
  const formatter = new Intl.DateTimeFormat(locale, {
    dateStyle: "long",
    timeStyle: "short",
  });
  const created = formatter.format(fromSeconds(createdAt));
  const edited = formatter.format(fromSeconds(updatedAt));
  return { created, edited: edited === created ? null : edited };
}

export interface TextPart {
  text: string;
  isMatch: boolean;
}

const WORD = /[\p{L}\p{N}]+/gu;
const COMBINING_MARKS = /\p{M}/gu;

const fold = (char: string) =>
  char.normalize("NFD").replace(COMBINING_MARKS, "").toLowerCase();

/** Letters of `word` covered by the longest term it starts with. */
function matchLength(word: string, terms: readonly string[]): number {
  const letters = [...word];
  const folded = letters.map(fold);
  const covered = terms.map((term) => {
    let prefix = "";
    const end = folded.findIndex((letter) => {
      prefix += letter;
      return prefix.length >= term.length;
    });
    return end >= 0 && prefix.startsWith(term) ? end + 1 : 0;
  });
  const longest = Math.max(0, ...covered);
  return letters.slice(0, longest).join("").length;
}

/**
 * Split `text` around what the search matched (FR-007-14): the start of
 * words, ignoring case and accents, like the search itself does.
 */
export function highlightParts(text: string, query: string): TextPart[] {
  const terms = (query.match(WORD) ?? []).map((term) =>
    [...term].map(fold).join(""),
  );
  const source = text.normalize("NFC");
  if (terms.length === 0) return [{ text: source, isMatch: false }];
  const parts: TextPart[] = [];
  let end = 0;
  for (const word of source.matchAll(WORD)) {
    const length = matchLength(word[0], terms);
    if (length === 0) continue;
    if (word.index > end) {
      parts.push({ text: source.slice(end, word.index), isMatch: false });
    }
    end = word.index + length;
    parts.push({ text: source.slice(word.index, end), isMatch: true });
  }
  if (end < source.length || parts.length === 0) {
    parts.push({ text: source.slice(end), isMatch: false });
  }
  return parts;
}

export type NoteRecording = "idle" | "recording" | "processing";

const RECORDING_BY_PHASE: Readonly<Record<SessionPhase, NoteRecording>> = {
  idle: "idle",
  arming: "recording",
  recording: "recording",
  transcribing: "processing",
  processing: "processing",
  inserting: "processing",
  done: "idle",
  error: "idle",
};

/** What the page's microphone shows for a `session://state` event. */
export function noteRecording(
  mode: string,
  phase: SessionPhase,
): NoteRecording {
  return mode === "note" ? RECORDING_BY_PHASE[phase] : "idle";
}

/** Put a saved note in the list: same place, or on top when it is new. */
export function upsertNote(
  notes: readonly NoteSummary[],
  saved: NoteSummary,
): NoteSummary[] {
  return notes.some((note) => note.id === saved.id)
    ? notes.map((note) => (note.id === saved.id ? saved : note))
    : [saved, ...notes];
}

/** The note `step` rows away in the order shown, or null at the ends. */
export function noteAt(
  groups: readonly NoteGroup[],
  id: string | null,
  step: 1 | -1,
): string | null {
  const ids = groups.flatMap((group) => group.notes.map((note) => note.id));
  const index = id === null ? -1 : ids.indexOf(id);
  if (index === -1) return null;
  return ids[index + step] ?? null;
}

/**
 * An editable element needs one extra line break to show an empty last line:
 * the browser adds it while typing, so it is added here when a note opens and
 * taken out when the text is read.
 */
export function toEditorText(body: string): string {
  return body.endsWith("\n") ? `${body}\n` : body;
}

export function fromEditorText(text: string): string {
  return text.endsWith("\n") ? text.slice(0, -1) : text;
}
