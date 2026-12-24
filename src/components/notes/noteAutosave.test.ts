import assert from "node:assert/strict";
import type { NoteSummary } from "@/bindings";
import { createNoteAutosave, type NoteStore } from "./noteAutosave";

const summary = (id: string, body: string): NoteSummary => ({
  id,
  title: body,
  preview: "",
  pinned: false,
  created_at: 1,
  updated_at: 1,
});
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** A store that records the calls and can be slow or fail. */
function fakeStore(delayMs = 0) {
  const calls: string[] = [];
  const state = { failing: false };
  const answer = async (call: string, id: string, body: string) => {
    calls.push(call);
    await wait(delayMs);
    if (state.failing) throw new Error("disk full");
    return summary(id, body);
  };
  const store: NoteStore = {
    create: (body) => answer(`create:${body}`, "new", body),
    save: (id, body) => answer(`save:${id}:${body}`, id, body),
  };
  return { calls, state, store };
}

function open(id: string | null, body: string, delayMs = 0) {
  const { calls, state, store } = fakeStore(delayMs);
  const saved: string[] = [];
  const errors: string[] = [];
  const autosave = createNoteAutosave({
    id,
    body,
    store,
    onSaved: (note) => saved.push(note.id),
    onError: (text) => errors.push(text),
    delayMs: 5,
  });
  return { autosave, calls, state, saved, errors };
}

// Typing saves once, after the pause, with the last text.
{
  const { autosave, calls, saved } = open("a", "x");
  autosave.edit("xy");
  autosave.edit("xyz");
  assert.deepEqual(calls, []);
  await wait(30);
  assert.deepEqual(calls, ["save:a:xyz"]);
  assert.deepEqual(saved, ["a"]);
}

// Leaving saves at once; an unchanged note writes nothing.
{
  const { autosave, calls } = open("a", "x");
  await autosave.flush();
  assert.deepEqual(calls, []);
  autosave.edit("y");
  await autosave.flush();
  await wait(20);
  assert.deepEqual(calls, ["save:a:y"]);
}

// A new note exists only once it has text, and is created a single time even
// if the user keeps typing while it is being created.
{
  const { autosave, calls } = open(null, "", 20);
  autosave.edit("  \n");
  await autosave.flush();
  assert.deepEqual(calls, []);
  assert.equal(autosave.id(), null);
  autosave.edit("um");
  const first = autosave.flush();
  await wait(5);
  autosave.edit("um dois");
  await Promise.all([first, autosave.flush()]);
  assert.deepEqual(calls, ["create:um", "save:new:um dois"]);
  assert.equal(autosave.id(), "new");
}

// A failure keeps the text, reports it and the next save tries again.
{
  const { autosave, calls, state, errors } = open("a", "x");
  state.failing = true;
  autosave.edit("importante");
  await autosave.flush();
  assert.deepEqual(errors, ["importante"]);
  assert.equal(autosave.body(), "importante");
  state.failing = false;
  await autosave.flush();
  assert.equal(calls.length, 2);
}

// Deleting drops what was pending, after the write in progress ends.
{
  const { autosave, calls } = open("a", "x", 10);
  autosave.edit("y");
  void autosave.flush();
  await wait(5);
  autosave.edit("z");
  await autosave.discard();
  await wait(20);
  assert.deepEqual(calls, ["save:a:y"]);
}

console.log("noteAutosave tests passed");
