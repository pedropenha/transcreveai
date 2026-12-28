import assert from "node:assert/strict";
import type { NoteSummary } from "@/bindings";
import {
  fromEditorText,
  groupNotes,
  highlightParts,
  noteAt,
  noteRecording,
  noteStamp,
  rowDate,
  rowDateStyle,
  takeNotes,
  toEditorText,
  upsertNote,
} from "./notesView";

const NOW = new Date(2026, 11, 24, 10, 42);
const at = (year: number, month: number, day: number, hour = 9) =>
  Math.floor(new Date(year, month - 1, day, hour, 5).getTime() / 1000);

const note = (
  id: string,
  created_at: number,
  over: Partial<NoteSummary> = {},
): NoteSummary => ({
  id,
  title: id,
  preview: "",
  pinned: false,
  created_at,
  updated_at: created_at,
  ...over,
});

// FR-007-06: the groups of Apple Notes, by creation date.
const notes = [
  note("hoje", at(2026, 12, 24)),
  note("ontem", at(2026, 12, 23, 23)),
  note("semana", at(2026, 12, 17)),
  note("fixada", at(2026, 12, 10), { pinned: true }),
  note("mes", at(2026, 11, 24)),
  note("novembro", at(2026, 11, 23)),
  note("marco", at(2026, 3, 1)),
  note("antiga", at(2025, 12, 31)),
  note("antiga-2", at(2025, 1, 1)),
];
const groups = groupNotes(notes, NOW);
assert.deepEqual(
  groups.map((g) => [g.kind, g.notes.map((n) => n.id)]),
  [
    ["pinned", ["fixada"]],
    ["today", ["hoje"]],
    ["yesterday", ["ontem"]],
    ["last7", ["semana"]],
    ["last30", ["mes"]],
    ["month", ["novembro"]],
    ["month", ["marco"]],
    ["year", ["antiga", "antiga-2"]],
  ],
);
assert.equal(new Set(groups.map((g) => g.key)).size, groups.length);
assert.equal(groups[5]?.date?.getMonth(), 10);
assert.equal(groups[7]?.date?.getFullYear(), 2025);
assert.deepEqual(groupNotes([], NOW), []);

// AC-007-05: editing today does not move yesterday's note.
const edited = note("ontem", at(2026, 12, 23), {
  updated_at: at(2026, 12, 24),
});
assert.equal(groupNotes([edited], NOW)[0]?.kind, "yesterday");
// A clock that went back never hides a note "in the future".
assert.equal(groupNotes([note("x", at(2026, 12, 25))], NOW)[0]?.kind, "today");

// Long lists render in slices, without empty groups.
assert.deepEqual(
  takeNotes(groups, 3).map((g) => g.notes.length),
  [1, 1, 1],
);
assert.deepEqual(takeNotes(groups, 100), groups);

// FR-007-13: hour, weekday, then the date.
assert.equal(rowDateStyle(at(2026, 12, 24), NOW), "time");
assert.equal(rowDateStyle(at(2026, 12, 23), NOW), "weekday");
assert.equal(rowDateStyle(at(2026, 12, 18), NOW), "weekday");
assert.equal(rowDateStyle(at(2026, 12, 17), NOW), "date");
assert.equal(rowDate(at(2026, 12, 24), NOW, "pt-BR"), "09:05");
assert.equal(rowDate(at(2026, 12, 23), NOW, "pt-BR"), "quarta-feira");
assert.equal(rowDate(at(2026, 12, 2), NOW, "pt-BR"), "02/12/2026");

// FR-007-15: the full creation date, and the edition only when it differs.
const stamp = noteStamp(at(2026, 12, 24), at(2026, 12, 24), "pt-BR");
assert.match(stamp.created, /24 de dezembro de 2026/);
assert.match(stamp.created, /09:05/);
assert.equal(stamp.edited, null);
assert.match(
  noteStamp(at(2026, 12, 23), at(2026, 12, 24), "pt-BR").edited ?? "",
  /24 de dezembro de 2026/,
);

// FR-007-14: highlight ignores case and accents, at the start of words.
const marked = (text: string, query: string) =>
  highlightParts(text, query)
    .map((part) => (part.isMatch ? `[${part.text}]` : part.text))
    .join("");
assert.equal(marked("Comprar café.", "cafe"), "Comprar [café].");
assert.equal(marked("CAFÉ e cafeteira", "café"), "[CAFÉ] e [cafe]teira");
assert.equal(marked("Reunião às 10h", "reun 10"), "[Reun]ião às [10]h");
assert.equal(marked("descafeinado", "cafe"), "descafeinado");
assert.equal(marked("ação", "acao acaba"), "[ação]");
assert.equal(marked("cafe\u0301", "café"), "[café]");
assert.equal(marked("Comprar café.", ' "- '), "Comprar café.");
assert.equal(marked("", "cafe"), "");

// Saving changes the row in place; a new note goes on top.
const saved = note("ontem", at(2026, 12, 23, 23), { title: "Nova" });
assert.equal(upsertNote(notes, saved)[1]?.title, "Nova");
assert.equal(upsertNote(notes, saved).length, notes.length);
assert.equal(upsertNote(notes, note("z", at(2026, 12, 24)))[0]?.id, "z");

// Neighbours follow the order on the screen, not the database's.
assert.equal(noteAt(groups, "fixada", 1), "hoje");
assert.equal(noteAt(groups, "hoje", -1), "fixada");
assert.equal(noteAt(groups, "antiga-2", 1), null);
assert.equal(noteAt(groups, "fixada", -1), null);
assert.equal(noteAt(groups, null, 1), null);

// The microphone follows voice notes only, never an ordinary dictation.
assert.equal(noteRecording("note", "recording"), "recording");
assert.equal(noteRecording("note", "transcribing"), "processing");
assert.equal(noteRecording("note", "done"), "idle");
assert.equal(noteRecording("dictation", "recording"), "idle");

// The browser's extra line break never reaches the note.
for (const body of ["", "a", "a\n", "a\n\n", "\n", "a\nb"]) {
  assert.equal(fromEditorText(toEditorText(body)), body);
}
assert.equal(fromEditorText("a\nb\n"), "a\nb");

console.log("notesView tests passed");
