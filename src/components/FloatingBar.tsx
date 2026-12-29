import { useEffect, useState } from "react";
import {
  cancelCountdown,
  getStatus,
  onStatusChanged,
  stopRecording,
  togglePause,
} from "../lib/ipc";
import type { StatusSnapshot } from "../lib/types";

function formatHms(sec: number): string {
  const total = Math.max(0, Math.floor(sec));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function FloatingBar() {
  const [status, setStatus] = useState<StatusSnapshot | null>(null);

  useEffect(() => {
    getStatus().then(setStatus).catch(() => {});
    const unlistenPromise = onStatusChanged(setStatus);
    return () => {
      unlistenPromise.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && status?.phase === "countdown") {
        void cancelCountdown();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [status?.phase]);

  const phase = status?.phase ?? "recording";
  const isPaused = phase === "paused";
  const isCountdown = phase === "countdown";
  const isFinalizing = phase === "finalizing";

  return (
    <div
      data-tauri-drag-region
      className="w-full h-full px-3 rounded-[10px] flex items-center justify-between gap-2"
      style={{
        backgroundColor: "var(--bg-surface)",
        border: "1px solid var(--border)",
        color: "var(--text-primary)",
      }}
    >
      {isCountdown ? (
        <>
          <span
            data-tauri-drag-region
            className="tabular-nums text-[15px] font-semibold"
          >
            Starting in {status?.countdown_remaining ?? 0}
          </span>
          <button
            type="button"
            onClick={() => void cancelCountdown()}
            className="h-7 px-3 rounded-[6px] text-[12px] font-medium"
            style={{
              backgroundColor: "var(--bg-base)",
              border: "1px solid var(--border)",
              color: "var(--text-primary)",
            }}
          >
            Cancel
          </button>
        </>
      ) : isFinalizing ? (
        <span
          data-tauri-drag-region
          className="text-[12px] font-medium mx-auto"
          style={{ color: "var(--text-secondary)" }}
        >
          Saving...
        </span>
      ) : (
        <>
          <div
            data-tauri-drag-region
            className="flex items-center gap-2 shrink-0"
          >
            <span
              className="w-2.5 h-2.5 rounded-full"
              style={{
                backgroundColor: isPaused
                  ? "var(--accent-warn)"
                  : "var(--accent-rec)",
              }}
              aria-hidden="true"
            />
            <span className="tabular-nums text-[13px] font-semibold">
              {formatHms(status?.elapsed_sec ?? 0)}
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            {status?.warning && (
              <span
                title={status.warning}
                aria-label={status.warning}
                className="text-[12px] font-bold px-1"
                style={{ color: "var(--accent-warn)" }}
              >
                !
              </span>
            )}
            <button
              type="button"
              onClick={() => void togglePause()}
              className="h-7 px-2.5 rounded-[6px] text-[12px] font-medium"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              {isPaused ? "Resume" : "Pause"}
            </button>
            <button
              type="button"
              onClick={() => void stopRecording()}
              className="h-7 px-2.5 rounded-[6px] text-[12px] font-medium"
              style={{
                backgroundColor: "var(--accent-rec)",
                color: "#FFFFFF",
              }}
            >
              Stop
            </button>
          </div>
        </>
      )}
    </div>
  );
}
