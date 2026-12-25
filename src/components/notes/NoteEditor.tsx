import React, { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeft, Copy, Pin, PinOff, Trash2 } from "lucide-react";
import { fromEditorText, noteStamp, toEditorText } from "./notesView";

/** The note on the right side of the page. */
export interface OpenNote {
  /** Changes with every note opened, saved or not. */
  key: string;
  /** Null for a new note that has no text yet: nothing to pin or delete. */
  id: string | null;
  /** Text the editor starts with; later edits live in the editor. */
  body: string;
  pinned: boolean;
  /** Unix epoch seconds. */
  createdAt: number;
  updatedAt: number;
}

interface NoteEditorProps {
  note: OpenNote;
  /** Another note is on its way: this one can no longer be pinned or deleted. */
  isLeaving: boolean;
  locale: string;
  editorRef: React.RefObject<HTMLDivElement>;
  onEdit: (body: string) => void;
  onLeave: () => void;
  onBack: () => void;
  onTogglePin: () => void;
  onCopy: () => void;
  onDelete: () => void;
}

/**
 * One text field for the whole note, whose first line looks like a title
 * (FR-007-05/07). `plaintext-only` keeps pasted and dictated text free of
 * formatting. React never re-renders the text: that would move the caret.
 */
export const NoteEditor: React.FC<NoteEditorProps> = ({
  note,
  isLeaving,
  locale,
  editorRef,
  onEdit,
  onLeave,
  onBack,
  onTogglePin,
  onCopy,
  onDelete,
}) => {
  const { t } = useTranslation();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [isEmpty, setIsEmpty] = useState(note.body === "");

  useLayoutEffect(() => {
    if (editorRef.current) {
      editorRef.current.textContent = toEditorText(note.body);
    }
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
    setIsEmpty(note.body === "");
    // Only when another note opens: `body` is just the starting text.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [note.key, editorRef]);

  const canChange = note.id !== null && !isLeaving;
  const stamp = noteStamp(note.createdAt, note.updatedAt, locale);
  const pinLabel = t(note.pinned ? "notes.unpin" : "notes.pin");
  const PinIcon = note.pinned ? PinOff : Pin;

  return (
    <section className="notes-editor" aria-label={t("notes.openNote")}>
      <div className="notes-toolbar">
        <button
          type="button"
          className="icon-button notes-back"
          aria-label={t("notes.back")}
          title={t("notes.back")}
          onClick={onBack}
        >
          <ArrowLeft width={17} height={17} aria-hidden="true" />
        </button>
        <span className="notes-grow" />
        <button
          type="button"
          className="icon-button"
          aria-label={pinLabel}
          title={pinLabel}
          disabled={!canChange}
          onClick={onTogglePin}
        >
          <PinIcon width={16} height={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("notes.copy")}
          title={t("notes.copy")}
          disabled={isEmpty}
          onClick={onCopy}
        >
          <Copy width={16} height={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("notes.delete")}
          title={t("notes.delete")}
          disabled={!canChange}
          onClick={onDelete}
        >
          <Trash2 width={16} height={16} aria-hidden="true" />
        </button>
      </div>
      <div className="notes-sheet" ref={scrollRef}>
        <p className="notes-stamp" data-testid="note-stamp">
          <span>{stamp.created}</span>
          {stamp.edited ? (
            <span>{t("notes.editedAt", { date: stamp.edited })}</span>
          ) : null}
        </p>
        <div
          ref={editorRef}
          className="notes-text"
          role="textbox"
          aria-multiline="true"
          aria-label={t("notes.text")}
          tabIndex={0}
          contentEditable="plaintext-only"
          suppressContentEditableWarning
          data-empty={isEmpty}
          data-placeholder={t("notes.placeholder")}
          onInput={(event) => {
            const body = fromEditorText(event.currentTarget.textContent ?? "");
            setIsEmpty(body === "");
            onEdit(body);
          }}
          onBlur={onLeave}
        />
      </div>
    </section>
  );
};
