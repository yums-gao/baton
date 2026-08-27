//! Agent adapters: translate between Baton's normalized event model and each
//! coding-agent CLI's specific invocation + structured output format.
//!
//! Each adapter knows how to:
//! - build the CLI argument vector for a new or resumed turn;
//! - parse one line of the CLI's JSONL/JSON stdout into a [`NormalizedEvent`].
//!
//! The adapter does NOT own the subprocess — [`crate::runtime`] handles spawn,
//! line-by-line reading, cancellation, and event emission. This keeps adapters
//! pure and testable: given a line, produce an event.

pub mod codex;

use crate::models::{AgentCapabilities, ProviderId};

/// Description of a CLI invocation an adapter wants [`runtime`] to run.
pub struct Invocation {
    /// Resolved executable path.
    pub executable: std::path::PathBuf,
    /// Arguments to pass.
    pub args: Vec<String>,
    /// Working directory for the child process.
    pub working_directory: std::path::PathBuf,
}

/// A request the runtime hands to an adapter to build an invocation.
pub struct AdapterRequest {
    pub prompt: String,
    pub working_directory: std::path::PathBuf,
    /// If set, resume this native session instead of starting fresh.
    pub native_session_id: Option<String>,
}

/// The trait every agent adapter implements.
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> ProviderId;
    fn capabilities(&self) -> AgentCapabilities;
    /// Build the CLI invocation for a turn (new or resumed).
    fn invocation(&self, req: AdapterRequest, executable: &std::path::Path) -> Invocation;
    /// Parse one stdout line into zero or more normalized events.
    /// A single CLI line may map to multiple events (rare) or none (noise).
    fn parse_line(&self, line: &str) -> Vec<crate::models::NormalizedEvent>;
}

/// Look up the adapter for a provider. Returns `None` for agents we have not
/// wired yet (Pi, Kiro, Cursor, Devin, AGY) — the UI treats them as
/// chat-unsupported but still shows their discovered sessions.
pub fn for_provider(provider: ProviderId) -> Option<Box<dyn AgentAdapter>> {
    match provider {
        ProviderId::Codex => Some(Box::new(codex::CodexAdapter)),
        // Phase 2/3/6 adapters land here later.
        _ => None,
    }
}
