import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { SessionPhase } from "@/overlay/flowbarView";
import { noteRecording, type NoteRecording } from "./notesView";

/** Whether a voice note is being recorded or written, however it started. */
export function useNoteRecording(): NoteRecording {
  const [recording, setRecording] = useState<NoteRecording>("idle");
  useEffect(() => {
    const unlisten = listen<{ state: SessionPhase; mode: string }>(
      "session://state",
      ({ payload }) => setRecording(noteRecording(payload.mode, payload.state)),
    );
    return () => void unlisten.then((stop) => stop());
  }, []);
  return recording;
}
