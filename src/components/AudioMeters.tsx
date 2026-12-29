import { useEffect, useState } from "react";
import { getAudioLevels } from "../lib/ipc";
import type { AudioConfig, AudioInputDevice, AudioLevels } from "../lib/types";

interface AudioMetersProps {
  audio: AudioConfig;
  audioInputs: AudioInputDevice[];
  monitoringActive: boolean;
  onChange: (next: AudioConfig) => void;
}

const ZERO_LEVELS: AudioLevels = {
  system_rms: 0,
  system_peak: 0,
  mic_rms: 0,
  mic_peak: 0,
  system_disconnected: false,
  mic_disconnected: false,
};

function MeterBar({ level, active }: { level: number; active: boolean }) {
  const pct = active ? Math.min(100, Math.max(0, Math.round(level * 100))) : 0;
  const barColor = level >= 0.85 ? "var(--accent-warn)" : "var(--accent-ok)";
  return (
    <div
      className="w-full h-1.5 rounded-[3px] overflow-hidden"
      style={{ backgroundColor: "#121316" }}
      aria-hidden="true"
    >
      <div
        className="h-full"
        style={{
          width: `${pct}%`,
          backgroundColor: barColor,
        }}
      />
    </div>
  );
}

export function AudioMeters({
  audio,
  audioInputs,
  monitoringActive,
  onChange,
}: AudioMetersProps) {
  const [levels, setLevels] = useState<AudioLevels>(ZERO_LEVELS);

  useEffect(() => {
    if (!monitoringActive) {
      setLevels(ZERO_LEVELS);
      return;
    }
    const timer = window.setInterval(() => {
      getAudioLevels()
        .then(setLevels)
        .catch(() => {
          // Keep last meter value on transient IPC errors.
        });
    }, 66);
    return () => window.clearInterval(timer);
  }, [monitoringActive]);

  return (
    <section
      className="w-full rounded-[8px] px-3 py-2.5 flex flex-col gap-2.5"
      style={{
        backgroundColor: "var(--bg-surface)",
        border: "1px solid var(--border)",
      }}
      aria-label="Audio controls"
    >
      {/* System Audio Row */}
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <label
            htmlFor="toggle-system-audio"
            className="flex items-center gap-2 text-[12px] font-medium"
            style={{ color: "var(--text-primary)" }}
          >
            <input
              id="toggle-system-audio"
              type="checkbox"
              checked={audio.system_enabled}
              onChange={(e) =>
                onChange({ ...audio, system_enabled: e.target.checked })
              }
              className="accent-[#4C8BF5]"
            />
            System Audio
          </label>
          <div className="flex items-center gap-2 w-[150px]">
            <input
              type="range"
              min={0}
              max={150}
              step={5}
              aria-label="System audio volume"
              disabled={!audio.system_enabled}
              value={Math.round(audio.system_gain * 100)}
              onChange={(e) =>
                onChange({
                  ...audio,
                  system_gain: Number(e.target.value) / 100,
                })
              }
              className="w-full accent-[#4C8BF5]"
            />
            <span
              className="tabular-nums text-[11px] w-8 text-right"
              style={{ color: "var(--text-secondary)" }}
            >
              {Math.round(audio.system_gain * 100)}%
            </span>
          </div>
        </div>
        <MeterBar level={levels.system_peak} active={audio.system_enabled} />
      </div>

      <div style={{ height: 1, backgroundColor: "var(--border)" }} />

      {/* Microphone Row */}
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <label
            htmlFor="toggle-mic-audio"
            className="flex items-center gap-2 text-[12px] font-medium"
            style={{ color: "var(--text-primary)" }}
          >
            <input
              id="toggle-mic-audio"
              type="checkbox"
              checked={audio.mic_enabled}
              onChange={(e) =>
                onChange({ ...audio, mic_enabled: e.target.checked })
              }
              className="accent-[#4C8BF5]"
            />
            Microphone
          </label>
          <div className="flex items-center gap-2 w-[150px]">
            <input
              type="range"
              min={0}
              max={150}
              step={5}
              aria-label="Microphone volume"
              disabled={!audio.mic_enabled}
              value={Math.round(audio.mic_gain * 100)}
              onChange={(e) =>
                onChange({
                  ...audio,
                  mic_gain: Number(e.target.value) / 100,
                })
              }
              className="w-full accent-[#4C8BF5]"
            />
            <span
              className="tabular-nums text-[11px] w-8 text-right"
              style={{ color: "var(--text-secondary)" }}
            >
              {Math.round(audio.mic_gain * 100)}%
            </span>
          </div>
        </div>

        <select
          aria-label="Microphone device"
          disabled={!audio.mic_enabled || audioInputs.length === 0}
          value={audio.mic_device_id ?? ""}
          onChange={(e) =>
            onChange({
              ...audio,
              mic_device_id: e.target.value || null,
            })
          }
          className="w-full h-7 px-2 rounded-[5px] text-[12px] truncate"
          style={{
            backgroundColor: "var(--bg-base)",
            border: "1px solid var(--border)",
            color: "var(--text-primary)",
          }}
        >
          {audioInputs.length === 0 ? (
            <option value="">No microphone detected</option>
          ) : (
            audioInputs.map((dev) => (
              <option key={dev.id} value={dev.id}>
                {dev.name}
                {dev.is_default ? " (Default)" : ""}
              </option>
            ))
          )}
        </select>

        <MeterBar level={levels.mic_peak} active={audio.mic_enabled} />
      </div>
    </section>
  );
}
