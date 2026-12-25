import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { Mic, Search, Square, SquarePen } from "lucide-react";
import { toast } from "sonner";
import type { NoteDetail } from "@/bindings";
import { useNow } from "@/hooks/useNow";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { copyToClipboard } from "../settings/history/clipboard";
import { NoteCommandError, noteCommands } from "./noteCommands";
import { NoteEditor } from "./NoteEditor";
import { NotesList, noteRowId } from "./NotesList";
import { groupNotes, noteAt, type NoteRecording } from "./notesView";
import { useNoteRecording } from "./useNoteRecording";
import { useNotesList } from "./useNotesList";
import { useOpenNote } from "./useOpenNote";
import "./notes.css";

/** Short: the search itself takes a few milliseconds (AC-007-02). */
const SEARCH_DEBOUNCE_MS = 80;
/** FR-007-08: how long a deletion can be undone. */
const UNDO_MS = 5_000;
const SAVE_ERROR_TOAST = "note-save-error";

function useDebounced(value: string, delayMs: number): string {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(value), delayMs);
    return () => clearTimeout(timer);
  }, [value, delayMs]);
  return debounced;
}

/**
 * Notes (F007), after Apple Notes: the list by creation day on the left, the
 * open note on the right with its date on top, everything saved by itself.
 */
export const NotesPage: React.FC = () => {
  const { t, i18n } = useTranslation();
  const now = useNow();
  const [search, setSearch] = useState("");
  const list = useNotesList(useDebounced(search, SEARCH_DEBOUNCE_MS));
  const recording = useNoteRecording();
  /** In a narrow window only one of the two columns fits. */
  const [pane, setPane] = useState<"list" | "note">("list");
  const editorRef = useRef<HTMLDivElement>(null);
  const newNoteRef = useRef<HTMLButtonElement>(null);
  const wasOpenedRef = useRef(false);
  /** The user, or a voice note, already chose what the editor shows. */
  const wasPickedRef = useRef(false);

  const copy = useCallback(
    async (text: string) => {
      if (await copyToClipboard(text)) toast.success(t("notes.copied"));
      else toast.error(t("notes.copyError"));
    },
    [t],
  );
  const current = useOpenNote({
    onSaved: (saved) => {
      toast.dismiss(SAVE_ERROR_TOAST);
      list.put(saved);
    },
    onBlankRemoved: list.remove,
    // Stays until the text is stored: it is the way to not lose it.
    onSaveError: (body) =>
      toast.error(t("notes.saveError"), {
        id: SAVE_ERROR_TOAST,
        duration: Infinity,
        action: { label: t("notes.copy"), onClick: () => void copy(body) },
      }),
    onOpenError: () => toast.error(t("notes.openError")),
  });
  const { open, startDraft, recover, closeDeleted, flush, patch, text } =
    current;
  const { notes, isLoaded, refresh, put, remove } = list;
  const groups = useMemo(() => groupNotes(notes, now), [notes, now]);

  // The page opens on the newest note, or on the text it could not store the
  // last time it was closed.
  useEffect(() => {
    if (!isLoaded || wasOpenedRef.current) return;
    wasOpenedRef.current = true;
    const newest = notes[0];
    void recover().then((isRecovered) => {
      if (!isRecovered && newest && !wasPickedRef.current) open(newest.id);
    });
  }, [isLoaded, notes, open, recover]);

  // A voice note was saved. Whoever is typing here keeps their note open.
  useEffect(() => {
    const unlisten = listen<{ note_id: string }>(
      "notes://changed",
      ({ payload }) => {
        const isInEditor = document.activeElement === editorRef.current;
        const isTyping = isInEditor && document.hasFocus();
        if (!isTyping) {
          // Coming back to this window must not type into the voice note.
          if (isInEditor) editorRef.current?.blur();
          wasPickedRef.current = true;
          setSearch("");
          setPane("note");
          void open(payload.note_id);
        }
        void refresh();
      },
    );
    return () => void unlisten.then((stop) => stop());
  }, [open, refresh]);

  const select = useCallback(
    async (id: string) => {
      wasPickedRef.current = true;
      setPane("note");
      await open(id);
      // In a narrow window the row just clicked is gone, and the focus too.
      requestAnimationFrame(() => {
        if (document.activeElement === document.body) {
          editorRef.current?.focus();
        }
      });
    },
    [open],
  );

  const backToList = () => {
    setPane("list");
    requestAnimationFrame(() => {
      const id = current.selectedId;
      const row = id === null ? null : document.getElementById(noteRowId(id));
      (row ?? newNoteRef.current)?.focus();
    });
  };

  const newNote = async () => {
    const isBlankDraft =
      current.note !== null && current.note.id === null && text().trim() === "";
    wasPickedRef.current = true;
    setSearch("");
    setPane("note");
    if (isBlankDraft || (await startDraft())) {
      requestAnimationFrame(() => editorRef.current?.focus());
    }
  };

  /** Run an action of the page, saying `errorKey` when it does not work. */
  const attempt = async (errorKey: string, action: () => Promise<void>) => {
    try {
      await action();
    } catch (error) {
      console.warn(`${errorKey}:`, error);
      const isBusy = error instanceof NoteCommandError && error.code === "busy";
      toast.error(t(isBusy ? "notes.busy" : errorKey));
    }
  };

  const togglePin = async () => {
    const { note } = current;
    if (note === null || note.id === null) return;
    await flush();
    const saved = await noteCommands.setPinned(note.id, !note.pinned);
    patch(saved);
    put(saved);
  };

  const restore = async (note: NoteDetail) => {
    await noteCommands.restore(note);
    await refresh();
    await open(note.id);
  };

  const deleteNote = async () => {
    const id = current.note?.id ?? null;
    if (id === null) return;
    const neighbour = noteAt(groups, id, 1) ?? noteAt(groups, id, -1);
    await flush();
    // The undo gives back the text on the screen, even one that could not be
    // stored.
    const body = text();
    const deleted = { ...(await noteCommands.delete(id)), body };
    remove(id);
    if (await closeDeleted(id)) {
      toast.dismiss(SAVE_ERROR_TOAST);
      setPane("list");
      if (neighbour === null) newNoteRef.current?.focus();
      else void open(neighbour);
    }
    toast(t("notes.deleted"), {
      duration: UNDO_MS,
      action: {
        label: t("notes.undo"),
        onClick: () =>
          void attempt("notes.restoreError", () => restore(deleted)),
      },
    });
  };

  const toggleRecording = async () => {
    await noteCommands.toggleDictation();
  };

  return (
    <main className="notes-root" data-pane={pane}>
      <div className="notes-side">
        <header className="notes-head">
          <h1>{t("sidebar.notes")}</h1>
          <button
            ref={newNoteRef}
            type="button"
            className="icon-button"
            aria-label={t("notes.new")}
            title={t("notes.new")}
            onClick={() => void newNote()}
          >
            <SquarePen width={17} height={17} aria-hidden="true" />
          </button>
        </header>
        <RecordButton
          recording={recording}
          onToggle={() => void attempt("notes.recordError", toggleRecording)}
        />
        <div className="search-field notes-search">
          <Search width={15} height={15} aria-hidden="true" />
          <input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder={t("notes.search")}
            aria-label={t("notes.search")}
          />
        </div>
        <div className="notes-scroll" aria-busy={!isLoaded}>
          {list.hasError ? (
            <div className="notes-message" role="alert">
              <p>{t("notes.loadError")}</p>
              <button
                type="button"
                className="notes-link"
                onClick={() => void refresh()}
              >
                {t("notes.retry")}
              </button>
            </div>
          ) : isLoaded && notes.length === 0 ? (
            <p className="notes-message">
              {t(list.query.trim() === "" ? "notes.empty" : "notes.noResults")}
            </p>
          ) : (
            <NotesList
              groups={groups}
              query={list.query}
              selectedId={current.selectedId}
              now={now}
              locale={i18n.language}
              onSelect={(id) => void select(id)}
            />
          )}
        </div>
      </div>
      {current.note ? (
        <NoteEditor
          note={current.note}
          isLeaving={current.selectedId !== current.note.id}
          locale={i18n.language}
          editorRef={editorRef}
          onEdit={current.edit}
          onLeave={() => void flush()}
          onBack={backToList}
          onTogglePin={() => void attempt("notes.saveError", togglePin)}
          onCopy={() => void copy(text())}
          onDelete={() => void attempt("notes.deleteError", deleteNote)}
        />
      ) : (
        <Welcome
          onNew={() => void newNote()}
          isVisible={isLoaded && !list.hasError && current.selectedId === null}
        />
      )}
    </main>
  );
};

const RECORD_LABELS: Readonly<Record<NoteRecording, string>> = {
  idle: "notes.record",
  recording: "notes.stop",
  processing: "notes.saving",
};

const RecordButton: React.FC<{
  recording: NoteRecording;
  onToggle: () => void;
}> = ({ recording, onToggle }) => {
  const { t } = useTranslation();
  const Icon = recording === "recording" ? Square : Mic;
  return (
    <button
      type="button"
      className="notes-record"
      data-recording={recording}
      disabled={recording === "processing"}
      onClick={onToggle}
    >
      <Icon width={15} height={15} aria-hidden="true" />
      {t(RECORD_LABELS[recording])}
    </button>
  );
};

/** Right side while no note is open: how to speak the first one. */
const Welcome: React.FC<{ isVisible: boolean; onNew: () => void }> = ({
  isVisible,
  onNew,
}) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const { settings } = useSettings();
  const shortcut = settings?.bindings?.voice_note?.current_binding ?? "";
  return (
    <section className="notes-editor notes-welcome">
      {isVisible ? (
        <>
          <h2>{t("notes.welcomeTitle")}</h2>
          <p>
            {shortcut === ""
              ? t("notes.welcomeNoShortcut")
              : t("notes.welcomeBody", {
                  shortcut: formatKeyCombination(shortcut, osType),
                })}
          </p>
          <button type="button" className="notes-link" onClick={onNew}>
            {t("notes.write")}
          </button>
        </>
      ) : null}
    </section>
  );
};
