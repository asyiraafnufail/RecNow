import { useState } from "react";
import { deleteFile, playFile, revealFile } from "../lib/ipc";
import type { FinishedInfo } from "../lib/types";

interface FinishedCardProps {
  info: FinishedInfo;
  onNewRecording: () => void;
  onError: (msg: string) => void;
}

function formatDuration(sec: number): string {
  const total = Math.max(0, Math.floor(sec));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function formatSizeMb(bytes: number): string {
  return `${(bytes / 1_048_576).toFixed(2)} MB`;
}

export function FinishedCard({
  info,
  onNewRecording,
  onError,
}: FinishedCardProps) {
  const [copied, setCopied] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const handlePlay = () => {
    playFile(info.file_path).catch((e) => onError(String(e)));
  };

  const handleReveal = () => {
    revealFile(info.file_path).catch((e) => onError(String(e)));
  };

  const handleCopy = () => {
    navigator.clipboard
      .writeText(info.file_path)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1600);
      })
      .catch((e) => onError(String(e)));
  };

  const handleDelete = () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    deleteFile(info.file_path)
      .then(() => onNewRecording())
      .catch((e) => onError(String(e)));
  };

  return (
    <section
      className="w-full aspect-video rounded-[8px] p-4 flex flex-col justify-between"
      style={{
        backgroundColor: "var(--bg-surface)",
        border: "1px solid var(--border)",
      }}
      aria-label="Recording finished"
    >
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center gap-2">
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{ backgroundColor: "var(--accent-ok)" }}
            aria-hidden="true"
          />
          <span
            className="text-[11px] font-medium uppercase tracking-wide"
            style={{ color: "var(--accent-ok)" }}
          >
            Saved
          </span>
        </div>

        <h2
          className="text-[14px] font-semibold truncate"
          style={{ color: "var(--text-primary)" }}
          title={info.file_name}
        >
          {info.file_name}
        </h2>

        <p
          className="tabular-nums text-[12px]"
          style={{ color: "var(--text-secondary)" }}
        >
          {formatDuration(info.duration_sec)} | {formatSizeMb(info.file_size_bytes)} |{" "}
          {info.container}
        </p>

        <p
          className="text-[11px] truncate"
          style={{ color: "var(--text-secondary)" }}
          title={info.file_path}
        >
          {info.file_path}
        </p>
      </div>

      <div className="grid grid-cols-4 gap-2">
        <button
          type="button"
          onClick={handlePlay}
          className="h-8 rounded-[6px] text-[12px] font-medium"
          style={{
            backgroundColor: "var(--accent-blue)",
            color: "#FFFFFF",
          }}
        >
          Play
        </button>

        <button
          type="button"
          onClick={handleReveal}
          className="h-8 rounded-[6px] text-[12px] font-medium"
          style={{
            backgroundColor: "var(--bg-base)",
            border: "1px solid var(--border)",
            color: "var(--text-primary)",
          }}
        >
          Folder
        </button>

        <button
          type="button"
          onClick={handleCopy}
          className="h-8 rounded-[6px] text-[12px] font-medium"
          style={{
            backgroundColor: "var(--bg-base)",
            border: "1px solid var(--border)",
            color: "var(--text-primary)",
          }}
        >
          {copied ? "Copied" : "Copy Path"}
        </button>

        <button
          type="button"
          onClick={handleDelete}
          onBlur={() => setConfirmDelete(false)}
          className="h-8 rounded-[6px] text-[12px] font-medium"
          style={{
            backgroundColor: confirmDelete ? "var(--accent-rec)" : "var(--bg-base)",
            border: `1px solid ${confirmDelete ? "var(--accent-rec)" : "var(--border)"}`,
            color: confirmDelete ? "#FFFFFF" : "var(--text-primary)",
          }}
        >
          {confirmDelete ? "Confirm?" : "Delete"}
        </button>
      </div>
    </section>
  );
}
