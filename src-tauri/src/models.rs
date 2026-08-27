use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Codex,
    Claude,
    Pi,
    Opencode,
    Kiro,
    Cursor,
    Devin,
    Agy,
}

impl ProviderId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Pi => "pi",
            Self::Opencode => "opencode",
            Self::Kiro => "kiro",
            Self::Cursor => "cursor",
            Self::Devin => "devin",
            Self::Agy => "agy",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Pi => "Pi",
            Self::Opencode => "OpenCode",
            Self::Kiro => "Kiro CLI",
            Self::Cursor => "Cursor Agent",
            Self::Devin => "Devin",
            Self::Agy => "AGY",
        }
    }

    /// Binary name used to detect the CLI on PATH.
    pub fn binary(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Pi => "pi",
            Self::Opencode => "opencode",
            Self::Kiro => "kiro-cli",
            Self::Cursor => "agent",
            Self::Devin => "devin",
            Self::Agy => "agy",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: ProviderId,
    pub name: String,
    pub installed: bool,
    pub executable: Option<String>,
    pub session_path: Option<String>,
    pub handoff_kind: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub key: String,
    pub provider: ProviderId,
    pub session_id: String,
    pub title: String,
    pub workspace: Option<String>,
    pub created_at_ms: Option<i64>,
    pub updated_at_ms: i64,
    #[serde(skip_serializing)]
    pub locator: String,
    pub size_bytes: Option<u64>,
    pub message_count: Option<u64>,
    pub branch: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanIssue {
    pub provider: ProviderId,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub agents: Vec<AgentInfo>,
    pub sessions: Vec<SessionSummary>,
    pub issues: Vec<ScanIssue>,
    pub scanned_at_ms: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HandoffMode {
    Compact,
    Full,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffRequest {
    pub source_key: String,
    pub target: ProviderId,
    pub mode: HandoffMode,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedMessage {
    pub role: MessageRole,
    pub content: String,
    pub timestamp_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffBundle {
    pub format: String,
    pub schema_version: u8,
    pub id: String,
    pub created_at: String,
    pub created_at_ms: i64,
    pub source: SessionSummary,
    pub target: ProviderId,
    pub mode: HandoffMode,
    pub messages: Vec<NormalizedMessage>,
    pub git_status: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffResult {
    pub handoff_id: String,
    pub json_path: String,
    pub markdown_path: String,
    pub launcher_path: String,
    pub launch_command: String,
    pub message_count: usize,
    pub size_bytes: u64,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub opened: bool,
    pub message: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// Chat Hub: normalized events, adapter capabilities, conversation store
// ─────────────────────────────────────────────────────────────────────────────

/// What an agent adapter can do. Capabilities are explicit, not inferred from
/// failures, so the UI can hide unsupported actions instead of guessing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub structured_stream: bool,
    pub native_sessions: bool,
    pub resume: bool,
    pub tool_events: bool,
    pub usage: bool,
    pub approvals: bool,
}

impl AgentCapabilities {
    /// Conservative defaults for an adapter we have not fully wired yet.
    pub fn minimal() -> Self {
        Self {
            structured_stream: false,
            native_sessions: false,
            resume: false,
            tool_events: false,
            usage: false,
            approvals: false,
        }
    }
}

/// Where a Baton conversation came from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConversationOrigin {
    /// Created inside Baton by sending a message.
    BatonCreated,
    /// Discovered from the agent's own session directory (read-only pointer).
    Discovered,
}

/// Baton's own conversation metadata. The actual transcript lives in the
/// agent's native session store; Baton only keeps this pointer + UI state.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatonConversation {
    pub id: String,
    pub agent: ProviderId,
    pub native_session_id: Option<String>,
    pub title: String,
    pub working_directory: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub status: ConversationStatus,
    pub origin: ConversationOrigin,
    /// For discovered sessions, the key used by discovery::find_session.
    pub source_key: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConversationStatus {
    Idle,
    Running,
    WaitingForUser,
    Error,
    Completed,
}

/// A single normalized event streamed from an agent CLI to the UI.
///
/// Agent-specific raw JSON may be attached via `raw` for debugging, but the UI
/// must only depend on the structured fields.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum NormalizedEvent {
    /// Emitted once when the agent creates/opens a native session.
    SessionCreated {
        native_session_id: Option<String>,
    },
    /// A user message echo (for confirmation when the CLI doesn't echo stdin).
    UserMessage {
        content: String,
    },
    /// Assistant text. May arrive in multiple chunks for the same message.
    AssistantMessage {
        content: String,
    },
    /// Brief reasoning/thinking status line (not full reasoning text).
    ReasoningStatus {
        text: String,
    },
    ToolCallStarted {
        tool: String,
        summary: String,
    },
    ToolCallCompleted {
        tool: String,
        summary: String,
        detail: Option<String>,
    },
    FileRead {
        path: String,
    },
    FileChanged {
        path: String,
        added: Option<u32>,
        removed: Option<u32>,
    },
    CommandStarted {
        command: String,
    },
    CommandCompleted {
        command: String,
        exit_code: Option<i32>,
        summary: String,
    },
    Search {
        query: String,
    },
    ApprovalRequired {
        tool: String,
        command: String,
        request_id: String,
    },
    Usage {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cost_usd: Option<f64>,
    },
    Error {
        message: String,
        recoverable: bool,
    },
    /// The current turn finished (agent is done responding).
    TurnCompleted,
}

/// Request to start a new conversation turn.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    pub agent: ProviderId,
    pub working_directory: String,
    pub prompt: String,
    /// If set, resume this native session instead of creating a new one.
    pub native_session_id: Option<String>,
}

/// Request to send a follow-up message to an existing conversation.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub conversation_id: String,
    pub prompt: String,
}

/// Result of starting/sending a message: the Baton conversation that was
/// created or updated. Events stream separately via the Tauri event channel.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationHandle {
    pub conversation: BatonConversation,
    /// A unique run id for this turn; used to scope emitted events.
    pub run_id: String,
}
