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
import { NotesList } from "./NotesList";
import { groupNotes, noteAt, type NoteRecording } from "./notesView";
import { useNoteRecording } from "./useNoteRecording";
import { useNotesList } from "./useNotesList";
import { useOpenNote } from "./useOpenNote";
import "./notes.css";

/** Short: the search itself takes a few milliseconds (AC-007-02). */
const SEARCH_DEBOUNCE_MS = 80;
/** FR-007-08: how long a deletion can be undone. */
const UNDO_MS = 5_000;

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

  const copy = useCallback(
    async (text: string) => {
      if (await copyToClipboard(text)) toast.success(t("notes.copied"));
      else toast.error(t("notes.copyError"));
    },
    [t],
  );
  const current = useOpenNote({
    onSaved: list.put,
    onSaveError: (body) =>
      toast.error(t("notes.saveError"), {
        id: "note-save-error",
        action: { label: t("notes.copy"), onClick: () => void copy(body) },
      }),
    onOpenError: () => toast.error(t("notes.openError")),
  });
  const { open, startDraft, close, flush, discard, patch, text } = current;
  const { notes, isLoaded, refresh, put, remove } = list;
  const groups = useMemo(() => groupNotes(notes, now), [notes, now]);

  // The page opens on the newest note.
  useEffect(() => {
    if (!isLoaded || wasOpenedRef.current) return;
    wasOpenedRef.current = true;
    if (notes[0]) void open(notes[0].id);
  }, [isLoaded, notes, open]);

  // A voice note was saved. Whoever is typing here keeps their note open.
  useEffect(() => {
    const unlisten = listen<{ note_id: string }>(
      "notes://changed",
      ({ payload }) => {
        const isTyping =
          document.hasFocus() && document.activeElement === editorRef.current;
        if (!isTyping) {
          wasOpenedRef.current = true;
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
    (id: string) => {
      setPane("note");
      void open(id);
    },
    [open],
  );

  const newNote = () => {
    const isBlankDraft =
      current.note !== null &&
      current.selectedId === null &&
      text().trim() === "";
    if (!isBlankDraft) startDraft();
    wasOpenedRef.current = true;
    setSearch("");
    setPane("note");
    requestAnimationFrame(() => editorRef.current?.focus());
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
    const id = current.selectedId;
    if (id === null || current.note === null) return;
    await flush();
    const saved = await noteCommands.setPinned(id, !current.note.pinned);
    patch(saved);
    put(saved);
  };

  const restore = async (note: NoteDetail) => {
    await noteCommands.restore(note);
    await refresh();
    await open(note.id);
  };

  const deleteNote = async () => {
    const id = current.selectedId;
    if (id === null) return;
    const neighbour = noteAt(groups, id, 1) ?? noteAt(groups, id, -1);
    // The undo gives back the text on the screen, so save it first.
    await flush();
    const deleted = await noteCommands.delete(id);
    await discard();
    remove(id);
    setPane("list");
    if (neighbour === null) {
      close();
      newNoteRef.current?.focus();
    } else {
      void open(neighbour);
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
            onClick={newNote}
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
              onSelect={select}
            />
          )}
        </div>
      </div>
      {current.note ? (
        <NoteEditor
          note={current.note}
          isStored={current.selectedId !== null}
          locale={i18n.language}
          editorRef={editorRef}
          onEdit={current.edit}
          onLeave={() => void flush()}
          onBack={() => setPane("list")}
          onTogglePin={() => void attempt("notes.saveError", togglePin)}
          onCopy={() => void copy(text())}
          onDelete={() => void attempt("notes.deleteError", deleteNote)}
        />
      ) : (
        <Welcome onNew={newNote} isVisible={isLoaded && !list.hasError} />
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
