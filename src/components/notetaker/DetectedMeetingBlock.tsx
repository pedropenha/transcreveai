import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { commands, type PendingDetection } from "@/bindings";
import type { ToastStateEvent } from "@/toast/toastView";
import { AppLogo } from "./AppLogo";
import { detectedMeeting } from "./notetakerView";

interface DetectedMeetingBlockProps {
  /** A meeting is already recording: the live block shows it instead. */
  hasLive: boolean;
}

type Answer = "start" | "dismiss";

/**
 * "Reunião detectada" (FR-008-10): when the meeting toast collapses without
 * an answer, the Notetaker screen offers the detection again with the app's
 * logo. It goes away when the call ends (the detector clears the toast
 * state), recording starts, or the user dismisses it.
 */
export const DetectedMeetingBlock: React.FC<DetectedMeetingBlockProps> = ({
  hasLive,
}) => {
  const { t } = useTranslation();
  const [toastState, setToastState] = useState<ToastStateEvent | null>(null);
  const [initial, setInitial] = useState<PendingDetection | null>(null);
  const [busy, setBusy] = useState(false);
  // Answered here: hidden at once, even if the backend's clearing broadcast
  // is late or lost (and when recording ends, it must not come back).
  const [answeredId, setAnsweredId] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    // The toast may have collapsed before this screen mounted. Read it only
    // once the listener is live, so no broadcast can fall in between and
    // leave a stale snapshot on screen.
    const readPending = () => {
      commands
        .toastPendingDetection()
        .then((result) => {
          if (cancelled) return;
          if (result.status === "ok") setInitial(result.data);
          else console.warn("toast_pending_detection refused:", result.error);
        })
        .catch((e) => console.warn("toast_pending_detection failed:", e));
    };
    listen<ToastStateEvent>("toast://state", (event) => {
      setToastState(event.payload);
    })
      .then((fn) => {
        if (cancelled) {
          fn();
          return;
        }
        unlisten = fn;
        readPending();
      })
      .catch((e) => {
        console.warn("toast://state listen failed:", e);
        readPending();
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // A broadcast always wins over the mount-time read (it is newer).
  const pending =
    toastState !== null
      ? detectedMeeting(toastState, hasLive)
      : hasLive
        ? null
        : initial;
  if (pending === null || pending.detection_id === answeredId) return null;

  const answer = async (action: Answer) => {
    const detectionId = pending.detection_id;
    setBusy(true);
    let answered = false;
    try {
      const result = await commands.detectorRespond(detectionId, action);
      // Refused = the detection is gone (call ended): nothing to answer.
      answered = true;
      if (result.status !== "ok") {
        console.warn("detector_respond refused:", result.error);
        if (action === "start") toast.error(t("notetaker.detected.error"));
      }
    } catch (e) {
      // IPC failure: keep the card so the user can try again.
      console.warn("detector_respond failed:", e);
      if (action === "start") toast.error(t("notetaker.detected.error"));
    }
    if (answered) {
      setAnsweredId(detectionId);
      // The collapsed toast and the Flow Bar's amber dot are done too.
      try {
        const dismissed = await commands.toastDismiss();
        if (dismissed.status !== "ok") {
          console.warn("toast_dismiss refused:", dismissed.error);
        }
      } catch (e) {
        console.warn("toast_dismiss failed:", e);
      }
    }
    setBusy(false);
  };

  return (
    <section className="nt-detected" aria-label={t("notetaker.detected.title")}>
      {/* No exe: the extracted-icon lookup is keyed by meeting id, which a
          detection doesn't have yet; the name resolves the bundled logo
          (Meet, Teams, Zoom…) and anything else gets the monogram. */}
      <AppLogo
        meetingId={pending.detection_id}
        app={{ name: pending.app_label, exe: null }}
        size="lg"
      />
      <div className="nt-detected-body">
        <span className="nt-detected-title">
          {t("notetaker.detected.title")}
        </span>
        <span className="nt-detected-meta">
          <i className="nt-detected-dot" aria-hidden="true" />
          {t("notetaker.detected.now", { app: pending.app_label })}
        </span>
      </div>
      <div className="nt-detected-actions">
        <button
          type="button"
          className="nt-btn nt-btn-rec nt-btn-sm"
          disabled={busy}
          onClick={() => void answer("start")}
        >
          <span className="nt-btn-dot" aria-hidden="true" />
          {t("notetaker.detected.start")}
        </button>
        <button
          type="button"
          className="icon-button"
          disabled={busy}
          aria-label={t("notetaker.detected.dismiss")}
          title={t("notetaker.detected.dismiss")}
          onClick={() => void answer("dismiss")}
        >
          <X width={16} height={16} aria-hidden="true" />
        </button>
      </div>
    </section>
  );
};
