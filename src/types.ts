export type ProviderId =
  | "codex"
  | "claude"
  | "pi"
  | "opencode"
  | "kiro"
  | "cursor";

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
