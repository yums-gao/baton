import { invoke } from "@tauri-apps/api/core";
import type {
  HandoffMode,
  HandoffResult,
  LaunchResult,
  ProviderId,
  ScanResult,
} from "./types";

function assertDesktopRuntime() {
  if (!("__TAURI_INTERNALS__" in window)) {
    throw new Error("本地服务不可用。请通过接力棒桌面应用打开，而不是浏览器。");
  }
}

export async function scanSessions(): Promise<ScanResult> {
  assertDesktopRuntime();
  return invoke<ScanResult>("scan_sessions");
}

export async function createHandoff(
  sourceKey: string,
  target: ProviderId,
  mode: HandoffMode,
): Promise<HandoffResult> {
  assertDesktopRuntime();
  return invoke<HandoffResult>("create_handoff", {
    request: { sourceKey, target, mode },
  });
}

export async function launchHandoff(
  launcherPath: string,
): Promise<LaunchResult> {
  assertDesktopRuntime();
  return invoke<LaunchResult>("launch_handoff", { launcherPath });
}

export async function revealHandoff(markdownPath: string): Promise<void> {
  assertDesktopRuntime();
  return invoke<void>("reveal_handoff", { markdownPath });
}
