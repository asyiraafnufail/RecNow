import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppConfig,
  AudioLevels,
  LogicalRegion,
  SourceList,
  StatusSnapshot,
} from "./types";

export const STATUS_EVENT = "recnow://status";

export function listSources(): Promise<SourceList> {
  return invoke<SourceList>("list_sources");
}

export function getConfig(): Promise<AppConfig> {
  return invoke<AppConfig>("get_config");
}

export function saveConfig(newConfig: AppConfig): Promise<void> {
  return invoke<void>("save_config", { newConfig });
}

export function getStatus(): Promise<StatusSnapshot> {
  return invoke<StatusSnapshot>("get_status");
}

export function startPreview(onBytes: (bytes: Uint8Array) => void): Promise<void> {
  const channel = new Channel<number[] | Uint8Array>();
  channel.onmessage = (payload) => {
    const arr = payload instanceof Uint8Array ? payload : new Uint8Array(payload);
    if (arr.length > 0) {
      onBytes(arr);
    }
  };
  return invoke<void>("start_preview", { onFrame: channel });
}

export function stopPreview(): Promise<void> {
  return invoke<void>("stop_preview");
}

export function startAudioMonitor(): Promise<void> {
  return invoke<void>("start_audio_monitor");
}

export function stopAudioMonitor(): Promise<void> {
  return invoke<void>("stop_audio_monitor");
}

export function getAudioLevels(): Promise<AudioLevels> {
  return invoke<AudioLevels>("get_audio_levels");
}

export function openRegionSelector(monitorId: string | null): Promise<void> {
  return invoke<void>("open_region_selector", { monitorId });
}

export function confirmRegion(region: LogicalRegion): Promise<void> {
  return invoke<void>("confirm_region", { region });
}

export function cancelRegion(): Promise<void> {
  return invoke<void>("cancel_region");
}

export function startRecording(): Promise<void> {
  return invoke<void>("start_recording");
}

export function stopRecording(): Promise<void> {
  return invoke<void>("stop_recording");
}

export function togglePause(): Promise<void> {
  return invoke<void>("toggle_pause");
}

export function cancelCountdown(): Promise<void> {
  return invoke<void>("cancel_countdown");
}

export function resetFinished(): Promise<void> {
  return invoke<void>("reset_finished");
}

export function openOutputFolder(): Promise<void> {
  return invoke<void>("open_output_folder");
}

export function openLogFolder(): Promise<void> {
  return invoke<void>("open_log_folder");
}

export function playFile(path: string): Promise<void> {
  return invoke<void>("play_file", { path });
}

export function revealFile(path: string): Promise<void> {
  return invoke<void>("reveal_file", { path });
}

export function deleteFile(path: string): Promise<void> {
  return invoke<void>("delete_file", { path });
}

export async function pickOutputDirectory(defaultPath?: string): Promise<string | null> {
  const result = await open({
    directory: true,
    multiple: false,
    defaultPath: defaultPath && defaultPath.trim().length > 0 ? defaultPath : undefined,
    title: "Select Output Folder",
  });
  return typeof result === "string" ? result : null;
}

export function onStatusChanged(
  handler: (snapshot: StatusSnapshot) => void,
): Promise<UnlistenFn> {
  return listen<StatusSnapshot>(STATUS_EVENT, (event) => {
    handler(event.payload);
  });
}
