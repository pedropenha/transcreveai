import React from "react";
import { X } from "lucide-react";

type PressableProps = React.ButtonHTMLAttributes<HTMLButtonElement>;

type CountdownDismissProps = {
  /** Accessible name of the ✕ ("Dispensar"). */
  label: string;
  /** Tooltip explaining the countdown. */
  title?: string;
  /** Ring duration — the toast closes (or collapses) when it drains. */
  durationMs: number;
  /** False while hovered, focused or with the ▾ menu open. */
  isRunning: boolean;
  /** Restarts the ring when it changes (new toast, failed collapse). */
  resetKey: string;
  /** The ring drained. */
  onExpire: () => void;
  /** Press handlers for the ✕ itself (pointerdown/click dedupe). */
  pressProps: PressableProps;
};

/** The ✕ badge on the card's top-start corner, shared by every toast: its
 *  ring drains over `durationMs` (FR-008-10) and pauses while `isRunning` is
 *  false (WCAG 2.2.1 — the user can stop the time limit). */
export function CountdownDismiss({
  label,
  title,
  durationMs,
  isRunning,
  resetKey,
  onExpire,
  pressProps,
}: CountdownDismissProps) {
  return (
    <button
      type="button"
      className="tdismiss"
      aria-label={label}
      title={title}
      {...pressProps}
    >
      <svg className="tdismiss-ring" viewBox="0 0 24 24" aria-hidden="true">
        <circle className="tdismiss-track" cx="12" cy="12" r="10.5" />
        <circle
          key={resetKey}
          className="tdismiss-time"
          cx="12"
          cy="12"
          r="10.5"
          pathLength={100}
          style={{
            animationDuration: `${durationMs}ms`,
            animationPlayState: isRunning ? "running" : "paused",
          }}
          onAnimationEnd={(e) => {
            if (e.animationName === "tdismiss-drain") onExpire();
          }}
        />
      </svg>
      <X size={10} aria-hidden="true" />
    </button>
  );
}
