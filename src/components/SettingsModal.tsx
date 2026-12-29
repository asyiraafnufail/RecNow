import { useEffect } from "react";
import { openLogFolder, openOutputFolder, pickOutputDirectory } from "../lib/ipc";
import type { AppConfig, ContainerId } from "../lib/types";

interface SettingsModalProps {
  open: boolean;
  config: AppConfig;
  onSave: (next: AppConfig) => void;
  onClose: () => void;
}

export function SettingsModal({
  open,
  config,
  onSave,
  onClose,
}: SettingsModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const handleBrowse = () => {
    pickOutputDirectory(config.output_dir).then((dir) => {
      if (dir) {
        onSave({ ...config, output_dir: dir });
      }
    });
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.6)" }}
      role="dialog"
      aria-modal="true"
      aria-label="Settings"
    >
      <div
        className="w-full rounded-[8px] p-4 flex flex-col gap-3"
        style={{
          backgroundColor: "var(--bg-surface)",
          border: "1px solid var(--border)",
        }}
      >
        <div className="flex items-center justify-between">
          <h2
            className="text-[14px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            Settings
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close settings"
            className="px-2 py-0.5 rounded-[5px] text-[12px]"
            style={{
              backgroundColor: "var(--bg-base)",
              border: "1px solid var(--border)",
              color: "var(--text-secondary)",
            }}
          >
            Close
          </button>
        </div>

        {/* Output Folder */}
        <div className="flex flex-col gap-1">
          <label
            htmlFor="output-dir-input"
            className="text-[12px]"
            style={{ color: "var(--text-secondary)" }}
          >
            Output folder
          </label>
          <div className="flex gap-1.5">
            <input
              id="output-dir-input"
              type="text"
              readOnly
              value={config.output_dir || "%USERPROFILE%\\Videos\\RecNow"}
              className="flex-1 h-8 px-2 rounded-[5px] text-[12px] truncate"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            />
            <button
              type="button"
              onClick={handleBrowse}
              className="h-8 px-2.5 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              Browse
            </button>
            <button
              type="button"
              onClick={() => void openOutputFolder()}
              className="h-8 px-2.5 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              Open
            </button>
          </div>
        </div>

        {/* Countdown & Container */}
        <div className="grid grid-cols-2 gap-2.5">
          <div className="flex flex-col gap-1">
            <label
              htmlFor="countdown-select"
              className="text-[12px]"
              style={{ color: "var(--text-secondary)" }}
            >
              Countdown
            </label>
            <select
              id="countdown-select"
              value={config.countdown_sec}
              onChange={(e) =>
                onSave({ ...config, countdown_sec: Number(e.target.value) })
              }
              className="h-8 px-2 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              <option value={0}>Off</option>
              <option value={3}>3 seconds</option>
            </select>
          </div>

          <div className="flex flex-col gap-1">
            <label
              htmlFor="container-select"
              className="text-[12px]"
              style={{ color: "var(--text-secondary)" }}
            >
              Container
            </label>
            <select
              id="container-select"
              value={config.container_mode}
              onChange={(e) =>
                onSave({
                  ...config,
                  container_mode: e.target.value as ContainerId,
                })
              }
              className="h-8 px-2 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              <option value="fmp4">Fragmented MP4</option>
              <option value="mp4">Standard MP4</option>
            </select>
          </div>
        </div>

        {/* Hotkeys */}
        <div className="grid grid-cols-2 gap-2.5">
          <div className="flex flex-col gap-1">
            <label
              htmlFor="hotkey-record"
              className="text-[12px]"
              style={{ color: "var(--text-secondary)" }}
            >
              Start / Stop hotkey
            </label>
            <input
              id="hotkey-record"
              type="text"
              value={config.hotkeys.toggle_record}
              onChange={(e) =>
                onSave({
                  ...config,
                  hotkeys: {
                    ...config.hotkeys,
                    toggle_record: e.target.value,
                  },
                })
              }
              className="h-8 px-2 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            />
          </div>

          <div className="flex flex-col gap-1">
            <label
              htmlFor="hotkey-pause"
              className="text-[12px]"
              style={{ color: "var(--text-secondary)" }}
            >
              Pause / Resume hotkey
            </label>
            <input
              id="hotkey-pause"
              type="text"
              value={config.hotkeys.toggle_pause}
              onChange={(e) =>
                onSave({
                  ...config,
                  hotkeys: {
                    ...config.hotkeys,
                    toggle_pause: e.target.value,
                  },
                })
              }
              className="h-8 px-2 rounded-[5px] text-[12px]"
              style={{
                backgroundColor: "var(--bg-base)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            />
          </div>
        </div>

        {/* Toggles */}
        <div className="flex items-center justify-between pt-1">
          <label
            htmlFor="toggle-cursor"
            className="flex items-center gap-2 text-[12px]"
            style={{ color: "var(--text-primary)" }}
          >
            <input
              id="toggle-cursor"
              type="checkbox"
              checked={config.show_cursor}
              onChange={(e) =>
                onSave({ ...config, show_cursor: e.target.checked })
              }
              className="accent-[#4C8BF5]"
            />
            Show mouse cursor
          </label>

          <label
            htmlFor="toggle-tray"
            className="flex items-center gap-2 text-[12px]"
            style={{ color: "var(--text-primary)" }}
          >
            <input
              id="toggle-tray"
              type="checkbox"
              checked={config.close_to_tray}
              onChange={(e) =>
                onSave({ ...config, close_to_tray: e.target.checked })
              }
              className="accent-[#4C8BF5]"
            />
            Close to tray
          </label>
        </div>

        <div
          className="pt-2 flex items-center justify-between"
          style={{ borderTop: "1px solid var(--border)" }}
        >
          <button
            type="button"
            onClick={() => void openLogFolder()}
            className="h-7 px-2.5 rounded-[5px] text-[11px]"
            style={{
              backgroundColor: "var(--bg-base)",
              border: "1px solid var(--border)",
              color: "var(--text-secondary)",
            }}
          >
            Open Log Folder
          </button>
          <span
            className="text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            RecNow v1.0.0
          </span>
        </div>
      </div>
    </div>
  );
}
