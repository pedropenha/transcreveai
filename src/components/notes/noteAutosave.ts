/**
 * Autosave of one open note (FR-007-07). Saves run one at a time, so a slow
 * write never lands after a newer one, and a new note is created only once,
 * when it first has text. A failed save keeps the text and tries again by
 * itself. Framework-free: unit-tested in noteAutosave.test.ts.
 */

import type { NoteSummary } from "@/bindings";

export const AUTOSAVE_MS = 500;
/** Longest time typing without a pause goes unsaved. */
export const MAX_WAIT_MS = 3_000;
/** Pause before trying a failed save again. */
export const RETRY_MS = 5_000;

export interface NoteStore {
  create: (body: string) => Promise<NoteSummary>;
  save: (id: string, body: string) => Promise<NoteSummary>;
}

export interface AutosaveOptions {
  /** Null for a new note, which only exists on the screen until it has text. */
  id: string | null;
  /** Text as it is stored. */
  body: string;
  /** Text typed before and never stored, to be saved now. */
  unsavedBody?: string;
  store: NoteStore;
  onSaved: (note: NoteSummary) => void;
  /** Receives the text that could not be saved. */
  onError: (body: string) => void;
  delayMs?: number;
  maxWaitMs?: number;
  retryMs?: number;
}

export interface NoteAutosave {
  /** The stored note, or null while it was never saved. */
  id: () => string | null;
  body: () => string;
  /** Whether this note was created here, by typing in a new one. */
  wasCreatedHere: () => boolean;
  edit: (body: string) => void;
  /** Save now whatever is pending; false when some text is still not stored. */
  flush: () => Promise<boolean>;
  /** Stop saving, dropping what is pending: the note is gone. */
  discard: () => Promise<void>;
  /** Stop the timers. What was typed until now still belongs to the caller. */
  stop: () => void;
}

export function createNoteAutosave(options: AutosaveOptions): NoteAutosave {
  const {
    store,
    onSaved,
    onError,
    delayMs = AUTOSAVE_MS,
    maxWaitMs = MAX_WAIT_MS,
    retryMs = RETRY_MS,
  } = options;
  let id = options.id;
  let savedBody = options.body;
  let body = options.unsavedBody ?? options.body;
  let isStopped = false;
  let isDiscarded = false;
  let pendingSince: number | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let queue: Promise<unknown> = Promise.resolve();

  const isStored = () =>
    isDiscarded || body === savedBody || (id === null && body.trim() === "");

  const schedule = (ms: number) => {
    clearTimeout(timer);
    if (!isStopped) timer = setTimeout(() => void flush(), ms);
  };

  const write = async (): Promise<boolean> => {
    pendingSince = null;
    // Again while there is text typed during the previous write.
    while (!isStored()) {
      const text = body;
      try {
        const note = await (id === null
          ? store.create(text)
          : store.save(id, text));
        id = note.id;
        savedBody = text;
        if (!isDiscarded) onSaved(note);
      } catch (error) {
        if (isDiscarded) return true;
        console.warn("Saving the note failed:", error);
        onError(text);
        schedule(retryMs);
        return false;
      }
    }
    return true;
  };
  const flush = (): Promise<boolean> => {
    clearTimeout(timer);
    const result = queue.then(write);
    queue = result;
    return result;
  };

  if (!isStored()) schedule(delayMs);

  return {
    id: () => id,
    body: () => body,
    wasCreatedHere: () => options.id === null && id !== null,
    edit: (text) => {
      body = text;
      const now = Date.now();
      pendingSince ??= now;
      const untilMaxWait = pendingSince + maxWaitMs - now;
      schedule(Math.max(0, Math.min(delayMs, untilMaxWait)));
    },
    flush,
    discard: async () => {
      isDiscarded = true;
      isStopped = true;
      clearTimeout(timer);
      await queue;
    },
    stop: () => {
      isStopped = true;
      clearTimeout(timer);
    },
  };
}
