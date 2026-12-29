export interface MonitorInfo {
  id: string;
  name: string;
  hmonitor: number;
  x: number;
  y: number;
  width: number;
  height: number;
  scale_factor: number;
  is_primary: boolean;
}

export interface WindowInfo {
  hwnd: number;
  title: string;
  process_id: number;
  is_minimized: boolean;
}

export interface AudioInputDevice {
  id: string;
  name: string;
  is_default: boolean;
}

export interface SourceList {
  monitors: MonitorInfo[];
  windows: WindowInfo[];
  audio_inputs: AudioInputDevice[];
}

export interface LogicalRegion {
  monitor_id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scale_factor: number;
}

export type CaptureMode = "screen" | "window" | "region";
export type PresetId = "light" | "balanced" | "high" | "custom";
export type ContainerId = "fmp4" | "mp4";

export interface CustomQualityConfig {
  width: number;
  height: number;
  fps: number;
  bitrate_mbps: number;
}

export interface SourceConfig {
  mode: CaptureMode;
  monitor_id: string | null;
  window_hwnd: number | null;
  last_region: LogicalRegion | null;
}

export interface AudioConfig {
  system_enabled: boolean;
  system_gain: number;
  mic_enabled: boolean;
  mic_device_id: string | null;
  mic_gain: number;
}

export interface HotkeyConfig {
  toggle_record: string;
  toggle_pause: string;
}

export interface AppConfig {
  version: number;
  output_dir: string;
  preset: PresetId;
  custom_quality: CustomQualityConfig;
  show_cursor: boolean;
  countdown_sec: number;
  close_to_tray: boolean;
  container_mode: ContainerId;
  source: SourceConfig;
  audio: AudioConfig;
  hotkeys: HotkeyConfig;
}

export interface AudioLevels {
  system_rms: number;
  system_peak: number;
  mic_rms: number;
  mic_peak: number;
  system_disconnected: boolean;
  mic_disconnected: boolean;
}

export type RecorderPhase =
  | "idle"
  | "selecting_region"
  | "countdown"
  | "recording"
  | "paused"
  | "finalizing"
  | "finished";

export interface FinishedInfo {
  file_path: string;
  file_name: string;
  duration_sec: number;
  file_size_bytes: number;
  backend: string;
  container: string;
}

export interface StatusSnapshot {
  phase: RecorderPhase;
  countdown_remaining: number;
  elapsed_sec: number;
  warning: string | null;
  error: string | null;
  finished: FinishedInfo | null;
  audio_levels: AudioLevels;
}
