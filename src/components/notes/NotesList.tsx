import React, { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { NoteSummary } from "@/bindings";
import {
  highlightParts,
  noteAt,
  rowDate,
  takeNotes,
  type NoteGroup,
} from "./notesView";

/** Rows drawn at a time: thousands of notes would freeze the page. */
const ROWS_PER_PAGE = 200;

export const noteRowId = (id: string) => `note-${id}`;

interface NotesListProps {
  groups: readonly NoteGroup[];
  query: string;
  selectedId: string | null;
  now: Date;
  locale: string;
  onSelect: (id: string) => void;
}

/** The notes on the left, grouped by creation day (FR-007-06/13/14). */
export const NotesList: React.FC<NotesListProps> = ({
  groups,
  query,
  selectedId,
  now,
  locale,
  onSelect,
}) => {
  const [limit, setLimit] = useState(ROWS_PER_PAGE);
  const endRef = useRef<HTMLDivElement>(null);
  const total = groups.reduce((sum, group) => sum + group.notes.length, 0);
  const hasMore = total > limit;

  useEffect(() => setLimit(ROWS_PER_PAGE), [query]);
  useEffect(() => {
    if (!hasMore || !endRef.current) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) {
        setLimit((current) => current + ROWS_PER_PAGE);
      }
    });
    observer.observe(endRef.current);
    return () => observer.disconnect();
  }, [hasMore, limit]);

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const next = noteAt(groups, selectedId, event.key === "ArrowDown" ? 1 : -1);
    if (next === null) return;
    onSelect(next);
    document.getElementById(noteRowId(next))?.focus();
  };

  return (
    <div onKeyDown={onKeyDown}>
      {takeNotes(groups, limit).map((group) => (
        <section className="notes-group" key={group.key}>
          <h2 className="caps">
            <GroupLabel group={group} locale={locale} />
          </h2>
          <ul>
            {group.notes.map((note) => (
              <li key={note.id}>
                <NoteRow
                  note={note}
                  query={query}
                  date={rowDate(note.created_at, now, locale)}
                  isSelected={note.id === selectedId}
                  onSelect={onSelect}
                />
              </li>
            ))}
          </ul>
        </section>
      ))}
      {hasMore ? <div ref={endRef} className="notes-more" /> : null}
    </div>
  );
};

const GroupLabel: React.FC<{ group: NoteGroup; locale: string }> = ({
  group,
  locale,
}) => {
  const { t } = useTranslation();
  if (group.date === null) return t(`notes.group.${group.kind}`);
  return new Intl.DateTimeFormat(
    locale,
    group.kind === "month" ? { month: "long" } : { year: "numeric" },
  ).format(group.date);
};

const Highlighted: React.FC<{ text: string; query: string }> = ({
  text,
  query,
}) => {
  const parts = useMemo(() => highlightParts(text, query), [text, query]);
  return parts.map((part, index) =>
    part.isMatch ? (
      <mark key={index}>{part.text}</mark>
    ) : (
      <React.Fragment key={index}>{part.text}</React.Fragment>
    ),
  );
};

interface NoteRowProps {
  note: NoteSummary;
  query: string;
  date: string;
  isSelected: boolean;
  onSelect: (id: string) => void;
}

const NoteRow = React.memo(function NoteRow({
  note,
  query,
  date,
  isSelected,
  onSelect,
}: NoteRowProps) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      id={noteRowId(note.id)}
      className="note-row"
      aria-current={isSelected ? "true" : undefined}
      onClick={() => onSelect(note.id)}
    >
      <span className="note-title" data-alone={note.preview === ""}>
        {note.title === "" ? (
          t("notes.untitled")
        ) : (
          <Highlighted text={note.title} query={query} />
        )}
      </span>
      <span className="note-meta">
        <span className="note-date">{date}</span>
        <span className="note-preview">
          <Highlighted text={note.preview} query={query} />
        </span>
      </span>
    </button>
  );
});
