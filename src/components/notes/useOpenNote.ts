import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { NoteDetail, NoteSummary } from "@/bindings";
import type { OpenNote } from "./NoteEditor";
import { createNoteAutosave, type NoteAutosave } from "./noteAutosave";
import { noteCommands } from "./noteCommands";

/** Text of a closed page that could not be stored. */
interface UnsavedNote {
  id: string | null;
  body: string;
}

/** Last save of the page that was closed: a reopened page waits for it, so
 *  it never shows, and then saves over, an older text (AC-007-04). When that
 *  save fails, the text comes back here for the reopened page to show. */
let savingOnExit: Promise<UnsavedNote | null> = Promise.resolve(null);

/** A note created here and then emptied is discarded like a new one that
 *  never had text. */
async function removeIfBlank(autosave: NoteAutosave): Promise<string | null> {
  const id = autosave.id();
  if (id === null || !autosave.wasCreatedHere()) return null;
  if (autosave.body().trim() !== "") return null;
  try {
    await noteCommands.delete(id);
    return id;
  } catch (error) {
    console.warn("Removing the blank note failed:", error);
    return null;
  }
}

/** The app is about to quit: there is no page to come back to. */
const APP_CLOSING_EVENT = "app://closing";

interface OpenNoteOptions {
  onSaved: (note: NoteSummary) => void;
  onSaveError: (body: string) => void;
  onOpenError: () => void;
  onBlankRemoved: (id: string) => void;
}

export interface OpenNoteState {
  note: OpenNote | null;
  /** Row to mark in the list, set as soon as the user picks it. */
  selectedId: string | null;
  /** Show another note. False when it did not open, including when the text
   *  of the current one could not be stored: it stays on the screen. */
  open: (id: string) => Promise<boolean>;
  startDraft: () => Promise<boolean>;
  /** What a closed page could not store, back on the screen to be saved. */
  recover: () => Promise<boolean>;
  edit: (body: string) => void;
  flush: () => Promise<boolean>;
  /** Text on the screen, saved or not. */
  text: () => string;
  /** The note was deleted: close it, if it is still the one on the screen. */
  closeDeleted: (id: string) => Promise<boolean>;
  /** Show what changed in a note besides its text. */
  patch: (saved: NoteSummary) => void;
}

/** The note in the editor and its autosave (FR-007-07). */
export function useOpenNote(options: OpenNoteOptions): OpenNoteState {
  const [note, setNote] = useState<OpenNote | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const autosaveRef = useRef<NoteAutosave | null>(null);
  const requestRef = useRef(0);
  const optionsRef = useRef(options);
  optionsRef.current = options;

  const flush = useCallback(
    () => autosaveRef.current?.flush() ?? Promise.resolve(true),
    [],
  );

  useEffect(() => {
    const unlisten = listen(APP_CLOSING_EVENT, () => void flush());
    return () => {
      void unlisten.then((stop) => stop());
      const autosave = autosaveRef.current;
      if (autosave === null) return;
      savingOnExit = autosave.flush().then((isStored) => {
        autosave.stop();
        if (!isStored) return { id: autosave.id(), body: autosave.body() };
        void removeIfBlank(autosave);
        return null;
      });
    };
  }, [flush]);

  const patch = useCallback((saved: NoteSummary, key?: string) => {
    setNote((current) =>
      current && (current.id === saved.id || current.key === key)
        ? {
            ...current,
            id: saved.id,
            pinned: saved.pinned,
            createdAt: saved.created_at,
            updatedAt: saved.updated_at,
          }
        : current,
    );
  }, []);

  const show = useCallback(
    (detail: NoteDetail | null, unsavedBody?: string) => {
      const previous = autosaveRef.current;
      if (previous !== null) {
        previous.stop();
        void removeIfBlank(previous).then((id) => {
          if (id !== null) optionsRef.current.onBlankRemoved(id);
        });
      }
      const key = crypto.randomUUID();
      const now = Math.floor(Date.now() / 1000);
      const storedBody = detail?.body ?? "";
      autosaveRef.current = createNoteAutosave({
        id: detail?.id ?? null,
        body: storedBody,
        unsavedBody,
        store: noteCommands,
        onSaved: (saved) => {
          // A new note gets its row now; never pull back from another note
          // the user has already picked.
          if (autosaveRef.current?.id() === saved.id) {
            setSelectedId((selected) => selected ?? saved.id);
          }
          patch(saved, key);
          optionsRef.current.onSaved(saved);
        },
        onError: (text) => optionsRef.current.onSaveError(text),
      });
      setSelectedId(detail?.id ?? null);
      setNote({
        key,
        id: detail?.id ?? null,
        body: unsavedBody ?? storedBody,
        pinned: detail?.pinned ?? false,
        createdAt: detail?.created_at ?? now,
        updatedAt: detail?.updated_at ?? now,
      });
    },
    [patch],
  );

  const open = useCallback(
    async (id: string) => {
      const request = ++requestRef.current;
      setSelectedId(id);
      if (autosaveRef.current?.id() === id) return true;
      const stay = () => {
        if (request === requestRef.current) {
          setSelectedId(autosaveRef.current?.id() ?? null);
        }
        return false;
      };
      try {
        await savingOnExit;
        const detail = await noteCommands.get(id);
        // Last thing before the change: what was typed while the next note
        // loaded is still this one's, and only stored text leaves the screen.
        if (request !== requestRef.current || !(await flush())) return stay();
        if (request !== requestRef.current) return false;
        show(detail);
        return true;
      } catch (error) {
        console.warn("Opening the note failed:", error);
        if (request === requestRef.current) optionsRef.current.onOpenError();
        return stay();
      }
    },
    [flush, show],
  );

  const startDraft = useCallback(async () => {
    const request = ++requestRef.current;
    if (!(await flush()) || request !== requestRef.current) return false;
    show(null);
    return true;
  }, [flush, show]);

  const recover = useCallback(async () => {
    const unsaved = await savingOnExit;
    if (unsaved === null || !(await flush())) return false;
    savingOnExit = Promise.resolve(null);
    requestRef.current += 1;
    // Deleted meanwhile, or unreadable: the text becomes a new note.
    const detail =
      unsaved.id === null
        ? null
        : await noteCommands.get(unsaved.id).catch(() => null);
    show(detail, unsaved.body);
    return true;
  }, [flush, show]);

  const closeDeleted = useCallback(async (id: string) => {
    const autosave = autosaveRef.current;
    if (autosave?.id() !== id) return false;
    requestRef.current += 1;
    autosaveRef.current = null;
    setNote(null);
    setSelectedId(null);
    await autosave.discard();
    return true;
  }, []);

  return useMemo(
    () => ({
      note,
      selectedId,
      open,
      startDraft,
      recover,
      flush,
      closeDeleted,
      patch: (saved) => patch(saved),
      edit: (body) => autosaveRef.current?.edit(body),
      text: () => autosaveRef.current?.body() ?? "",
    }),
    [note, selectedId, open, startDraft, recover, flush, closeDeleted, patch],
  );
}
