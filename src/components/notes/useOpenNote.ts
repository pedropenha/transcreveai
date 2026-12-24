import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { NoteDetail, NoteSummary } from "@/bindings";
import type { OpenNote } from "./NoteEditor";
import { createNoteAutosave, type NoteAutosave } from "./noteAutosave";
import { noteCommands } from "./noteCommands";

/** Last save of the page that was closed: a reopened page waits for it, so
 *  it never shows, and then saves over, an older text (AC-007-04). */
let savingOnExit: Promise<void> = Promise.resolve();

interface OpenNoteOptions {
  onSaved: (note: NoteSummary) => void;
  onSaveError: (body: string) => void;
  onOpenError: () => void;
}

export interface OpenNoteState {
  note: OpenNote | null;
  /** Row to mark in the list, set as soon as the user picks it. */
  selectedId: string | null;
  open: (id: string) => Promise<void>;
  startDraft: () => void;
  close: () => void;
  edit: (body: string) => void;
  flush: () => Promise<void>;
  /** Text on the screen, saved or not. */
  text: () => string;
  /** Stop saving the open note (it is being deleted). */
  discard: () => Promise<void>;
  /** Show what changed in the open note besides its text. */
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
    () => autosaveRef.current?.flush() ?? Promise.resolve(),
    [],
  );

  useEffect(
    () => () => {
      savingOnExit = flush();
    },
    [flush],
  );

  const patch = useCallback((saved: NoteSummary, key?: string) => {
    setNote((current) =>
      current && (key === undefined || current.key === key)
        ? {
            ...current,
            pinned: saved.pinned,
            createdAt: saved.created_at,
            updatedAt: saved.updated_at,
          }
        : current,
    );
  }, []);

  const show = useCallback(
    (detail: NoteDetail | null) => {
      // What was typed while the next note loaded still belongs to this one.
      void flush();
      const key = crypto.randomUUID();
      const now = Math.floor(Date.now() / 1000);
      const body = detail?.body ?? "";
      autosaveRef.current = createNoteAutosave({
        id: detail?.id ?? null,
        body,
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
        body,
        pinned: detail?.pinned ?? false,
        createdAt: detail?.created_at ?? now,
        updatedAt: detail?.updated_at ?? now,
      });
    },
    [flush, patch],
  );

  const open = useCallback(
    async (id: string) => {
      const request = ++requestRef.current;
      setSelectedId(id);
      if (autosaveRef.current?.id() === id) return;
      try {
        await Promise.all([savingOnExit, flush()]);
        const detail = await noteCommands.get(id);
        if (request === requestRef.current) show(detail);
      } catch (error) {
        console.warn("Opening the note failed:", error);
        if (request !== requestRef.current) return;
        setSelectedId(autosaveRef.current?.id() ?? null);
        optionsRef.current.onOpenError();
      }
    },
    [flush, show],
  );

  const startDraft = useCallback(() => {
    requestRef.current += 1;
    show(null);
  }, [show]);

  const close = useCallback(() => {
    requestRef.current += 1;
    autosaveRef.current = null;
    setNote(null);
    setSelectedId(null);
  }, []);

  return useMemo(
    () => ({
      note,
      selectedId,
      open,
      startDraft,
      close,
      flush,
      patch,
      edit: (body) => autosaveRef.current?.edit(body),
      text: () => autosaveRef.current?.body() ?? "",
      discard: () => autosaveRef.current?.discard() ?? Promise.resolve(),
    }),
    [note, selectedId, open, startDraft, close, flush, patch],
  );
}
