import { useCallback, useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./App.css";
import { AudioMeters } from "./components/AudioMeters";
import { FinishedCard } from "./components/FinishedCard";
import { FloatingBar } from "./components/FloatingBar";
import { PreviewBox } from "./components/PreviewBox";
import { RegionOverlay } from "./components/RegionOverlay";
import { SettingsModal } from "./components/SettingsModal";
import {
  getConfig,
  getStatus,
  listSources,
  onStatusChanged,
  openRegionSelector,
  resetFinished,
  saveConfig,
  startAudioMonitor,
  startRecording,
  stopAudioMonitor,
  stopPreview,
} from "./lib/ipc";
import type {
  AppConfig,
  CaptureMode,
  PresetId,
  SourceList,
  StatusSnapshot,
} from "./lib/types";

function MainWindow() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [sources, setSources] = useState<SourceList>({
    monitors: [],
    windows: [],
    audio_inputs: [],
  });
  const [status, setStatus] = useState<StatusSnapshot | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [bannerError, setBannerError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const refreshSources = useCallback(async () => {
    try {
      const list = await listSources();
      setSources(list);
    } catch (e) {
      setBannerError(String(e));
    }
  }, []);

  useEffect(() => {
    let active = true;
    Promise.all([getConfig(), getStatus(), listSources()])
      .then(([cfg, st, src]) => {
        if (!active) return;
        setConfig(cfg);
        setStatus(st);
        setSources(src);
      })
      .catch((e) => {
        if (active) setBannerError(String(e));
      })
      .finally(() => {
        if (active) setLoading(false);
      });

    const unlistenPromise = onStatusChanged((st) => {
      setStatus(st);
      if (st.phase === "idle") {
        void getConfig().then(setConfig).catch(() => {});
      }
    });

    return () => {
      active = false;
      unlistenPromise.then((fn) => fn());
      void stopPreview();
      void stopAudioMonitor();
    };
  }, []);

  const phase = status?.phase ?? "idle";
  const isIdle = phase === "idle";
  const isFinished = phase === "finished" && Boolean(status?.finished);

  const hasConfig = config !== null;
  const sysEnabled = config?.audio.system_enabled ?? false;
  const micEnabled = config?.audio.mic_enabled ?? false;
  const micDeviceId = config?.audio.mic_device_id ?? null;

  useEffect(() => {
    if (!hasConfig) return;
    if (isIdle && (sysEnabled || micEnabled)) {
      void startAudioMonitor();
    } else {
      void stopAudioMonitor();
    }
  }, [hasConfig, isIdle, sysEnabled, micEnabled, micDeviceId]);

  const updateConfig = useCallback((next: AppConfig) => {
    setConfig(next);
    setBannerError(null);
    saveConfig(next).catch((e) => setBannerError(String(e)));
  }, []);

  const handleModeChange = (mode: CaptureMode) => {
    if (!config) return;
    const next: AppConfig = {
      ...config,
      source: { ...config.source, mode },
    };
    updateConfig(next);
  };

  const handleStart = () => {
    setBannerError(null);
    startRecording().catch((e) => setBannerError(String(e)));
  };

  const selectedMonitor = useMemo(() => {
    if (!config || sources.monitors.length === 0) return null;
    return (
      sources.monitors.find((m) => m.id === config.source.monitor_id) ??
      sources.monitors.find((m) => m.is_primary) ??
      sources.monitors[0]
    );
  }, [config, sources.monitors]);

  const selectedWindow = useMemo(() => {
    if (!config || sources.windows.length === 0) return null;
    return (
      sources.windows.find((w) => w.hwnd === config.source.window_hwnd) ??
      sources.windows[0]
    );
  }, [config, sources.windows]);

  const previewMeta = useMemo(() => {
    if (!config) {
      return { key: "", label: "", empty: "Loading..." };
    }
    if (config.source.mode === "window") {
      if (!selectedWindow) {
        return { key: "win-none", label: "", empty: "No active windows found." };
      }
      if (selectedWindow.is_minimized) {
        return {
          key: `win-${selectedWindow.hwnd}`,
          label: "",
          empty: "Window is minimized. Restore it to preview.",
        };
      }
      return {
        key: `win-${selectedWindow.hwnd}`,
        label: "Window",
        empty: null,
      };
    }
    if (config.source.mode === "region") {
      const r = config.source.last_region;
      if (!r) {
        return {
          key: "region-none",
          label: "",
          empty: "No region selected. Click Change Area.",
        };
      }
      const w = Math.floor(r.width * r.scale_factor) & ~1;
      const h = Math.floor(r.height * r.scale_factor) & ~1;
      return {
        key: `region-${r.monitor_id}-${r.x}-${r.y}-${r.width}-${r.height}`,
        label: `${w}x${h}`,
        empty: null,
      };
    }
    if (!selectedMonitor) {
      return { key: "mon-none", label: "", empty: "No monitors detected." };
    }
    return {
      key: `mon-${selectedMonitor.id}`,
      label: `${selectedMonitor.width}x${selectedMonitor.height}`,
      empty: null,
    };
  }, [config, selectedMonitor, selectedWindow]);

  if (loading || !config) {
    return (
      <main
        className="w-full h-full flex items-center justify-center p-4"
        style={{ backgroundColor: "var(--bg-base)", color: "var(--text-secondary)" }}
      >
        Loading RecNow...
      </main>
    );
  }

  const activeMessage = bannerError ?? status?.error ?? status?.warning ?? null;
  const isError = Boolean(bannerError || status?.error);

  return (
    <main
      className="w-full h-full p-4 grid grid-cols-[1.32fr_1fr] gap-4 overflow-hidden"
      style={{ backgroundColor: "var(--bg-base)", color: "var(--text-primary)" }}
    >
      {/* Left column: Mode, Source Selector, Preview / Finished */}
      <div className="flex flex-col gap-3 min-w-0 min-h-0">
        {activeMessage && (
          <div
            className="w-full px-3 py-1.5 rounded-[6px] text-[12px] flex items-center justify-between gap-2 shrink-0"
            style={{
              backgroundColor: isError
                ? "rgba(229, 72, 77, 0.14)"
                : "rgba(245, 165, 36, 0.14)",
              border: `1px solid ${isError ? "var(--accent-rec)" : "var(--accent-warn)"}`,
              color: "var(--text-primary)",
            }}
            role="alert"
          >
            <span className="truncate">{activeMessage}</span>
            {bannerError && (
              <button
                type="button"
                onClick={() => setBannerError(null)}
                className="text-[11px] shrink-0"
                style={{ color: "var(--text-secondary)" }}
              >
                Dismiss
              </button>
            )}
          </div>
        )}

        {/* 1. Mode Segmented Tabs */}
        <div
          className="w-full p-0.5 rounded-[7px] grid grid-cols-3 gap-1 shrink-0"
          style={{
            backgroundColor: "var(--bg-surface)",
            border: "1px solid var(--border)",
          }}
          role="tablist"
          aria-label="Capture mode"
        >
          {(
            [
              { id: "screen", label: "Screen" },
              { id: "window", label: "Window" },
              { id: "region", label: "Region" },
            ] as { id: CaptureMode; label: string }[]
          ).map((tab) => {
            const active = config.source.mode === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => handleModeChange(tab.id)}
                className="h-8 rounded-[5px] text-[12px] font-medium"
                style={{
                  backgroundColor: active ? "var(--accent-blue)" : "transparent",
                  color: active ? "#FFFFFF" : "var(--text-secondary)",
                }}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        {/* 2. Source Selector Row */}
        <div className="flex items-center gap-2 shrink-0 min-w-0">
          {config.source.mode === "screen" && (
            <select
              aria-label="Select monitor"
              value={selectedMonitor?.id ?? ""}
              onChange={(e) =>
                updateConfig({
                  ...config,
                  source: { ...config.source, monitor_id: e.target.value || null },
                })
              }
              className="flex-1 min-w-0 h-8 px-2.5 rounded-[6px] text-[12px] truncate"
              style={{
                backgroundColor: "var(--bg-surface)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              {sources.monitors.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name} ({m.width}x{m.height}
                  {m.is_primary ? ", Primary" : ""})
                </option>
              ))}
            </select>
          )}

          {config.source.mode === "window" && (
            <select
              aria-label="Select window"
              value={selectedWindow?.hwnd ?? ""}
              onChange={(e) =>
                updateConfig({
                  ...config,
                  source: {
                    ...config.source,
                    window_hwnd: Number(e.target.value) || null,
                  },
                })
              }
              className="flex-1 min-w-0 h-8 px-2.5 rounded-[6px] text-[12px] truncate"
              style={{
                backgroundColor: "var(--bg-surface)",
                border: "1px solid var(--border)",
                color: "var(--text-primary)",
              }}
            >
              {sources.windows.length === 0 ? (
                <option value="">No active windows</option>
              ) : (
                sources.windows.map((w) => (
                  <option key={w.hwnd} value={w.hwnd}>
                    {w.title}
                    {w.is_minimized ? " (Minimized)" : ""}
                  </option>
                ))
              )}
            </select>
          )}

          {config.source.mode === "region" && (
            <div className="flex-1 flex items-center gap-2 min-w-0">
              <div
                className="flex-1 h-8 px-2.5 rounded-[6px] text-[12px] tabular-nums flex items-center truncate"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  border: "1px solid var(--border)",
                  color: "var(--text-secondary)",
                }}
              >
                {config.source.last_region
                  ? `${Math.floor(config.source.last_region.width * config.source.last_region.scale_factor) & ~1} x ${Math.floor(config.source.last_region.height * config.source.last_region.scale_factor) & ~1} px`
                  : "No area selected"}
              </div>
              <button
                type="button"
                onClick={() =>
                  void openRegionSelector(selectedMonitor?.id ?? null).catch((e) =>
                    setBannerError(String(e)),
                  )
                }
                className="h-8 px-3 rounded-[6px] text-[12px] font-medium shrink-0"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  border: "1px solid var(--border)",
                  color: "var(--text-primary)",
                }}
              >
                Change Area
              </button>
            </div>
          )}

          <button
            type="button"
            onClick={() => void refreshSources()}
            aria-label="Refresh sources"
            title="Refresh sources"
            className="h-8 w-8 rounded-[6px] flex items-center justify-center shrink-0"
            style={{
              backgroundColor: "var(--bg-surface)",
              border: "1px solid var(--border)",
              color: "var(--text-secondary)",
            }}
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              aria-hidden="true"
            >
              <path d="M21 12a9 9 0 1 1-2.64-6.36" />
              <polyline points="21 3 21 9 15 9" />
            </svg>
          </button>
        </div>

        {/* 3. Smart Preview OR Finished Card */}
        <div className="flex-1 flex items-center min-h-0">
          {isFinished && status?.finished ? (
            <FinishedCard
              info={status.finished}
              onNewRecording={() => void resetFinished()}
              onError={setBannerError}
            />
          ) : (
            <PreviewBox
              active={isIdle}
              sourceKey={previewMeta.key}
              resolutionLabel={previewMeta.label}
              emptyMessage={previewMeta.empty}
            />
          )}
        </div>
      </div>

      {/* Right column: Audio, Quality/Custom, Settings, Primary CTA */}
      <div className="flex flex-col gap-3 min-w-0 min-h-0">
        {/* 4. Audio Control Card */}
        <AudioMeters
          audio={config.audio}
          audioInputs={sources.audio_inputs}
          monitoringActive={isIdle}
          onChange={(nextAudio) => updateConfig({ ...config, audio: nextAudio })}
        />

        {/* 5. Quality Preset & Settings */}
        <div className="flex items-center gap-2 shrink-0">
          <select
            aria-label="Quality preset"
            value={config.preset}
            onChange={(e) =>
              updateConfig({ ...config, preset: e.target.value as PresetId })
            }
            className="flex-1 h-8 px-2.5 rounded-[6px] text-[12px]"
            style={{
              backgroundColor: "var(--bg-surface)",
              border: "1px solid var(--border)",
              color: "var(--text-primary)",
            }}
          >
            <option value="light">Light (720p / 30 fps)</option>
            <option value="balanced">Balanced (1080p / 30 fps)</option>
            <option value="high">High (Native / 60 fps)</option>
            <option value="custom">Custom (Resolution / FPS)</option>
          </select>

          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            className="h-8 px-3 rounded-[6px] text-[12px] font-medium shrink-0"
            style={{
              backgroundColor: "var(--bg-surface)",
              border: "1px solid var(--border)",
              color: "var(--text-primary)",
            }}
          >
            Settings
          </button>
        </div>

        {/* Optional Custom Resolution / FPS / Bitrate Row */}
        {config.preset === "custom" && (
          <div
            className="grid grid-cols-4 gap-1.5 p-2 rounded-[6px] shrink-0"
            style={{
              backgroundColor: "var(--bg-surface)",
              border: "1px solid var(--border)",
            }}
            aria-label="Custom video quality"
          >
            <label className="flex flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-secondary)" }}>
              Width
              <input
                type="number"
                min={320}
                max={3840}
                step={2}
                value={config.custom_quality.width}
                onChange={(e) =>
                  updateConfig({
                    ...config,
                    custom_quality: {
                      ...config.custom_quality,
                      width: Number(e.target.value) || 1280,
                    },
                  })
                }
                className="h-7 px-1.5 rounded-[4px] text-[11px] tabular-nums"
                style={{
                  backgroundColor: "var(--bg-base)",
                  border: "1px solid var(--border)",
                  color: "var(--text-primary)",
                }}
              />
            </label>
            <label className="flex flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-secondary)" }}>
              Height
              <input
                type="number"
                min={240}
                max={2160}
                step={2}
                value={config.custom_quality.height}
                onChange={(e) =>
                  updateConfig({
                    ...config,
                    custom_quality: {
                      ...config.custom_quality,
                      height: Number(e.target.value) || 720,
                    },
                  })
                }
                className="h-7 px-1.5 rounded-[4px] text-[11px] tabular-nums"
                style={{
                  backgroundColor: "var(--bg-base)",
                  border: "1px solid var(--border)",
                  color: "var(--text-primary)",
                }}
              />
            </label>
            <label className="flex flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-secondary)" }}>
              FPS
              <select
                value={config.custom_quality.fps}
                onChange={(e) =>
                  updateConfig({
                    ...config,
                    custom_quality: {
                      ...config.custom_quality,
                      fps: Number(e.target.value) || 30,
                    },
                  })
                }
                className="h-7 px-1 rounded-[4px] text-[11px] tabular-nums"
                style={{
                  backgroundColor: "var(--bg-base)",
                  border: "1px solid var(--border)",
                  color: "var(--text-primary)",
                }}
              >
                <option value={15}>15</option>
                <option value={24}>24</option>
                <option value={30}>30</option>
                <option value={48}>48</option>
                <option value={60}>60</option>
              </select>
            </label>
            <label className="flex flex-col gap-0.5 text-[10px]" style={{ color: "var(--text-secondary)" }}>
              Mbps
              <input
                type="number"
                min={2}
                max={30}
                step={1}
                value={config.custom_quality.bitrate_mbps}
                onChange={(e) =>
                  updateConfig({
                    ...config,
                    custom_quality: {
                      ...config.custom_quality,
                      bitrate_mbps: Number(e.target.value) || 8,
                    },
                  })
                }
                className="h-7 px-1.5 rounded-[4px] text-[11px] tabular-nums"
                style={{
                  backgroundColor: "var(--bg-base)",
                  border: "1px solid var(--border)",
                  color: "var(--text-primary)",
                }}
              />
            </label>
          </div>
        )}

        {/* 6. Primary CTA Bar */}
        <div className="mt-auto flex flex-col gap-1.5 shrink-0">
          {isFinished ? (
            <button
              type="button"
              onClick={() => void resetFinished()}
              className="w-full h-[44px] rounded-[8px] text-[13px] font-semibold"
              style={{
                backgroundColor: "var(--accent-blue)",
                color: "#FFFFFF",
              }}
            >
              New Recording
            </button>
          ) : (
            <button
              type="button"
              disabled={!isIdle}
              onClick={handleStart}
              className="w-full h-[44px] rounded-[8px] text-[13px] font-semibold flex items-center justify-center gap-2"
              style={{
                backgroundColor: "var(--accent-rec)",
                color: "#FFFFFF",
              }}
            >
              <span
                className="w-2.5 h-2.5 rounded-full bg-white"
                aria-hidden="true"
              />
              Start Recording
            </button>
          )}
          <p
            className="text-[11px] text-center tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {config.hotkeys.toggle_record} | Pause: {config.hotkeys.toggle_pause}
          </p>
        </div>
      </div>

      <SettingsModal
        open={settingsOpen}
        config={config}
        onSave={updateConfig}
        onClose={() => setSettingsOpen(false)}
      />
    </main>
  );
}

export default function App() {
  const label = useMemo(() => {
    try {
      return getCurrentWindow().label;
    } catch {
      return "main";
    }
  }, []);

  if (label === "floating-bar") {
    return <FloatingBar />;
  }
  if (label === "region-overlay") {
    return <RegionOverlay />;
  }
  return <MainWindow />;
}
