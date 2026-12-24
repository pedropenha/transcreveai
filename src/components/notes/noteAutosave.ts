/**
 * Autosave of one open note (FR-007-07). Saves run one at a time, so a slow
 * write never lands after a newer one, and a new note is created only once,
 * when it first has text. Framework-free: unit-tested in noteAutosave.test.ts.
 */

import type { NoteSummary } from "@/bindings";

export const AUTOSAVE_MS = 500;

export interface NoteStore {
  create: (body: string) => Promise<NoteSummary>;
  save: (id: string, body: string) => Promise<NoteSummary>;
}

export interface AutosaveOptions {
  /** Null for a new note, which only exists on the screen until it has text. */
  id: string | null;
  body: string;
  store: NoteStore;
  onSaved: (note: NoteSummary) => void;
  /** Receives the text that could not be saved. */
  onError: (body: string) => void;
  delayMs?: number;
}

export interface NoteAutosave {
  /** The stored note, or null while it was never saved. */
  id: () => string | null;
  body: () => string;
  edit: (body: string) => void;
  /** Save now whatever is pending; resolves when it is stored. */
  flush: () => Promise<void>;
  /** Stop saving, dropping what is pending: the note is being deleted. */
  discard: () => Promise<void>;
}

export function createNoteAutosave(options: AutosaveOptions): NoteAutosave {
  const { store, onSaved, onError, delayMs = AUTOSAVE_MS } = options;
  let id = options.id;
  let body = options.body;
  let savedBody = options.body;
  let isDiscarded = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let queue: Promise<void> = Promise.resolve();

  const write = async () => {
    const text = body;
    const isBlankDraft = id === null && text.trim() === "";
    if (isDiscarded || isBlankDraft || text === savedBody) return;
    try {
      const note = await (id === null
        ? store.create(text)
        : store.save(id, text));
      id = note.id;
      savedBody = text;
      onSaved(note);
    } catch (error) {
      console.warn("Saving the note failed:", error);
      onError(text);
    }
  };
  const flush = () => {
    clearTimeout(timer);
    queue = queue.then(write);
    return queue;
  };

  return {
    id: () => id,
    body: () => body,
    edit: (text) => {
      body = text;
      clearTimeout(timer);
      timer = setTimeout(() => void flush(), delayMs);
    },
    flush,
    discard: () => {
      isDiscarded = true;
      clearTimeout(timer);
      return queue;
    },
  };
}
