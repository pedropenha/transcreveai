import { useCallback, useEffect, useRef, useState } from "react";
import type { NoteSummary } from "@/bindings";
import { noteCommands } from "./noteCommands";
import { upsertNote } from "./notesView";

export interface NotesList {
  notes: NoteSummary[];
  /** False until the first answer: an empty list is not "no notes" yet. */
  isLoaded: boolean;
  hasError: boolean;
  /** Search the shown notes answer to; behind the field while it loads. */
  query: string;
  /** Read the list again, with the current search. */
  refresh: () => Promise<void>;
  put: (note: NoteSummary) => void;
  remove: (id: string) => void;
}

/** The notes matching `query`, newest first (FR-007-06/14). */
export function useNotesList(query: string): NotesList {
  const [state, setState] = useState({
    notes: [] as NoteSummary[],
    isLoaded: false,
    hasError: false,
    query: "",
  });
  const requestRef = useRef(0);
  const queryRef = useRef(query);

  const refresh = useCallback(async () => {
    const request = ++requestRef.current;
    const query = queryRef.current;
    const notes = await noteCommands.list(query).catch((error: unknown) => {
      console.warn("Loading the notes failed:", error);
      return null;
    });
    // A slower, older search never replaces a newer one.
    if (request !== requestRef.current) return;
    if (notes === null) {
      setState((s) => ({ ...s, isLoaded: true, hasError: true }));
      return;
    }
    setState({ notes, isLoaded: true, hasError: false, query });
  }, []);

  useEffect(() => {
    queryRef.current = query;
    void refresh();
  }, [query, refresh]);

  const put = useCallback((note: NoteSummary) => {
    setState((s) => ({ ...s, notes: upsertNote(s.notes, note) }));
  }, []);
  const remove = useCallback((id: string) => {
    setState((s) => ({ ...s, notes: s.notes.filter((n) => n.id !== id) }));
  }, []);

  return { ...state, refresh, put, remove };
}
