import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  BatonConversation,
  ConversationHandle,
  EventPayload,
  HandoffMode,
  HandoffResult,
  LaunchResult,
  ProviderId,
  ScanResult,
  SendMessageRequest,
  StartRequest,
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

// ── Chat Hub ──────────────────────────────────────────────────────────────────

export async function listConversations(): Promise<BatonConversation[]> {
  assertDesktopRuntime();
  return invoke<BatonConversation[]>("list_conversations");
}

export async function startConversation(
  request: StartRequest,
): Promise<ConversationHandle> {
  assertDesktopRuntime();
  return invoke<ConversationHandle>("start_conversation", { request });
}

export async function sendMessage(
  request: SendMessageRequest,
): Promise<ConversationHandle> {
  assertDesktopRuntime();
  return invoke<ConversationHandle>("send_message", { request });
}

export async function cancelRun(runId: string): Promise<boolean> {
  assertDesktopRuntime();
  return invoke<boolean>("cancel_run", { runId });
}

export async function updateNativeSession(
  conversationId: string,
  nativeSessionId: string,
  title?: string,
): Promise<void> {
  assertDesktopRuntime();
  return invoke<void>("update_native_session", {
    conversationId,
    nativeSessionId,
    title: title ?? null,
  });
}

export async function finishRun(
  conversationId: string,
  status: "idle" | "error" | "waiting",
): Promise<void> {
  assertDesktopRuntime();
  return invoke<void>("finish_run", { conversationId, status });
}

export async function renameConversation(
  conversationId: string,
  title: string,
): Promise<void> {
  assertDesktopRuntime();
  return invoke<void>("rename_conversation", { conversationId, title });
}

export async function deleteConversation(
  conversationId: string,
): Promise<void> {
  assertDesktopRuntime();
  return invoke<void>("delete_conversation", { conversationId });
}

export async function chatSupportedAgents(): Promise<ProviderId[]> {
  assertDesktopRuntime();
  return invoke<ProviderId[]>("chat_supported_agents");
}

/// Subscribe to agent events for a specific run. Returns an unlisten function.
export function subscribeToRun(
  runId: string,
  handler: (payload: EventPayload) => void,
): Promise<UnlistenFn> {
  assertDesktopRuntime();
  return listen<EventPayload>(`agent_event:${runId}`, (event) => {
    handler(event.payload);
  });
}
