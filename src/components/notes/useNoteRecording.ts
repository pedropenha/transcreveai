import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { SessionPhase } from "@/overlay/flowbarView";
import { noteCommands } from "./noteCommands";
import { noteRecording, type NoteRecording } from "./notesView";

/** Whether a voice note is being recorded or written, however it started. */
export function useNoteRecording(): NoteRecording {
  const [recording, setRecording] = useState<NoteRecording>("idle");
  useEffect(() => {
    let hasNews = false;
    const unlisten = listen<{ state: SessionPhase; mode: string }>(
      "session://state",
      ({ payload }) => {
        hasNews = true;
        setRecording(noteRecording(payload.mode, payload.state));
      },
    );
    // The page may open in the middle of a voice note.
    noteCommands
      .dictationStatus()
      .then((status) => {
        if (!hasNews && status) setRecording(status);
      })
      .catch((error) => console.warn("Reading the dictation failed:", error));
    return () => {
      hasNews = true;
      void unlisten.then((stop) => stop());
    };
  }, []);
  return recording;
}
