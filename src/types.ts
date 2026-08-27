export type ProviderId =
  | "codex"
  | "claude"
  | "pi"
  | "opencode"
  | "kiro"
  | "cursor"
  | "devin"
  | "agy";

export interface AgentInfo {
  id: ProviderId;
  name: string;
  installed: boolean;
  executable: string | null;
  sessionPath: string | null;
  handoffKind: string;
}

export interface SessionSummary {
  key: string;
  provider: ProviderId;
  sessionId: string;
  title: string;
  workspace: string | null;
  createdAtMs: number | null;
  updatedAtMs: number;
  sizeBytes: number | null;
  messageCount: number | null;
  branch: string | null;
  model: string | null;
}

export interface ScanIssue {
  provider: ProviderId;
  message: string;
}

export interface ScanResult {
  agents: AgentInfo[];
  sessions: SessionSummary[];
  issues: ScanIssue[];
  scannedAtMs: number;
}

export type HandoffMode = "compact" | "full";

export interface HandoffResult {
  handoffId: string;
  jsonPath: string;
  markdownPath: string;
  launcherPath: string;
  launchCommand: string;
  messageCount: number;
  sizeBytes: number;
  warnings: string[];
}

export interface LaunchResult {
  opened: boolean;
  message: string;
}

// ─────────────────────────────────────────────────────────────────────────────
// Chat Hub types
// ─────────────────────────────────────────────────────────────────────────────

export type ConversationStatus =
  | "idle"
  | "running"
  | "waitingForUser"
  | "error"
  | "completed";

export type ConversationOrigin = "batonCreated" | "discovered";

export interface BatonConversation {
  id: string;
  agent: ProviderId;
  nativeSessionId: string | null;
  title: string;
  workingDirectory: string;
  createdAtMs: number;
  updatedAtMs: number;
  status: ConversationStatus;
  origin: ConversationOrigin;
  sourceKey: string | null;
}

export interface ConversationHandle {
  conversation: BatonConversation;
  runId: string;
}

export interface StartRequest {
  agent: ProviderId;
  workingDirectory: string;
  prompt: string;
  nativeSessionId?: string | null;
}

export interface SendMessageRequest {
  conversationId: string;
  prompt: string;
}

export type NormalizedEvent =
  | { type: "sessionCreated"; nativeSessionId: string | null }
  | { type: "userMessage"; content: string }
  | { type: "assistantMessage"; content: string }
  | { type: "reasoningStatus"; text: string }
  | { type: "toolCallStarted"; tool: string; summary: string }
  | { type: "toolCallCompleted"; tool: string; summary: string; detail: string | null }
  | { type: "fileRead"; path: string }
  | { type: "fileChanged"; path: string; added: number | null; removed: number | null }
  | { type: "commandStarted"; command: string }
  | { type: "commandCompleted"; command: string; exitCode: number | null; summary: string }
  | { type: "search"; query: string }
  | { type: "approvalRequired"; tool: string; command: string; requestId: string }
  | { type: "usage"; inputTokens: number | null; outputTokens: number | null; costUsd: number | null }
  | { type: "error"; message: string; recoverable: boolean }
  | { type: "turnCompleted" };

export interface EventPayload {
  runId: string;
  event: NormalizedEvent;
}
