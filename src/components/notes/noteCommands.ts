import {
  commands,
  type CommandError,
  type CommandErrorCode,
  type NoteDetail,
  type NoteDictationStatus,
  type NoteSummary,
  type Result,
} from "@/bindings";

/** A notes command the backend refused; `code` says why. */
export class NoteCommandError extends Error {
  constructor(
    readonly code: CommandErrorCode,
    message: string,
  ) {
    super(message);
  }
}

async function dataOf<T>(call: Promise<Result<T, CommandError>>): Promise<T> {
  const result = await call;
  if (result.status === "ok") return result.data;
  throw new NoteCommandError(result.error.code, result.error.message);
}

/** The backend's notes (F007). Every call rejects when it does not succeed. */
export const noteCommands = {
  list: (query: string): Promise<NoteSummary[]> =>
    dataOf(commands.notesList(query)),
  get: (id: string): Promise<NoteDetail> => dataOf(commands.noteGet(id)),
  create: (body: string): Promise<NoteSummary> =>
    dataOf(commands.noteCreate(body)),
  save: (id: string, body: string): Promise<NoteSummary> =>
    dataOf(commands.noteSave(id, body)),
  setPinned: (id: string, pinned: boolean): Promise<NoteSummary> =>
    dataOf(commands.noteSetPinned(id, pinned)),
  delete: (id: string): Promise<NoteDetail> => dataOf(commands.noteDelete(id)),
  restore: (note: NoteDetail): Promise<NoteSummary> =>
    dataOf(commands.noteRestore(note)),
  dictationStatus: (): Promise<NoteDictationStatus> =>
    dataOf(commands.noteDictationStatus()),
  toggleDictation: (): Promise<null> => dataOf(commands.noteToggleDictation()),
};
