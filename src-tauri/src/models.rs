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
