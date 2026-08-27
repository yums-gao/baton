//! Codex CLI adapter.
//!
//! Drives `codex exec --json` (non-interactive, JSONL events on stdout) and
//! `codex exec resume <id> --json` for continuation.
//!
//! Observed event shape (codex-cli 0.145.0):
//!   {"type":"thread.started","thread_id":"01a04374-..."}
//!   {"type":"turn.started"}
//!   {"type":"item.completed","item":{"id":"...","type":"agent_message","text":"..."}}
//!   {"type":"item.completed","item":{"id":"...","type":"error","message":"..."}}
//!   {"type":"item.completed","item":{"id":"...","type":"shell_command_call","command":[...],"action":{"command":"..."},"aggregate":{"exit_code":...}}}
//!   {"type":"item.completed","item":{"id":"...","type":"file_change","changes":[{"path":"...","status":"..."}]}}
//!   {"type":"turn.completed","usage":{"input_tokens":...,"output_tokens":...}}

use super::{AdapterRequest, AgentAdapter, Invocation};
use crate::models::{AgentCapabilities, NormalizedEvent, ProviderId};
use serde_json::Value;

pub struct CodexAdapter;

impl AgentAdapter for CodexAdapter {
    fn id(&self) -> ProviderId {
        ProviderId::Codex
    }

    fn capabilities(&self) -> AgentCapabilities {
        AgentCapabilities {
            structured_stream: true,
            native_sessions: true,
            resume: true,
            tool_events: true,
            usage: true,
            approvals: true,
        }
    }

    fn invocation(&self, req: AdapterRequest, executable: &std::path::Path) -> Invocation {
        let mut args = Vec::with_capacity(8);
        match &req.native_session_id {
            Some(id) => {
                // codex exec resume <SESSION_ID> --json [PROMPT]
                args.push("exec".into());
                args.push("resume".into());
                args.push(id.clone());
                args.push("--json".into());
                args.push(req.prompt.clone());
            }
            None => {
                // codex exec --json -C <cwd> [PROMPT]
                args.push("exec".into());
                args.push("--json".into());
                args.push("-C".into());
                args.push(
                    req.working_directory
                        .to_string_lossy()
                        .into_owned(),
                );
                args.push(req.prompt.clone());
            }
        }
        Invocation {
            executable: executable.to_path_buf(),
            args,
            working_directory: req.working_directory.clone(),
        }
    }

    fn parse_line(&self, line: &str) -> Vec<NormalizedEvent> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        let outer = value.get("type").and_then(Value::as_str).unwrap_or("");
        match outer {
            "thread.started" => {
                let id = value
                    .get("thread_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                vec![NormalizedEvent::SessionCreated {
                    native_session_id: id,
                }]
            }
            "turn.started" => Vec::new(),
            "turn.completed" => {
                let usage = value.get("usage");
                let input = usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(Value::as_u64);
                let output = usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(Value::as_u64);
                // Codex doesn't report cost in the event stream.
                let mut events = vec![NormalizedEvent::TurnCompleted];
                if input.is_some() || output.is_some() {
                    events.push(NormalizedEvent::Usage {
                        input_tokens: input,
                        output_tokens: output,
                        cost_usd: None,
                    });
                }
                events
            }
            "item.completed" => parse_item(value.get("item").unwrap_or(&Value::Null)),
            // Codex also emits "event_msg" lines in some modes; we already
            // handle agent_message via item.completed, so ignore the rest.
            _ => Vec::new(),
        }
    }
}

fn parse_item(item: &Value) -> Vec<NormalizedEvent> {
    let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "agent_message" => {
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![NormalizedEvent::AssistantMessage { content: text }]
            }
        }
        "error" => {
            let msg = item
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Codex 报告了一个错误")
                .to_string();
            vec![NormalizedEvent::Error {
                message: msg,
                recoverable: true,
            }]
        }
        "shell_command_call" => parse_shell_command(item),
        "file_change" => parse_file_change(item),
        "reasoning" => {
            // Codex reasoning items carry raw thinking text; we surface a brief
            // status only, not the full chain, to keep the chat clean.
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .map(|t| truncate(t, 80))
                .unwrap_or_default();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![NormalizedEvent::ReasoningStatus { text }]
            }
        }
        _ => Vec::new(),
    }
}

fn parse_shell_command(item: &Value) -> Vec<NormalizedEvent> {
    // Codex shell_command_call items carry an aggregate with exit_code once
    // the command finishes. We emit a started event; if the aggregate already
    // has an exit_code we also emit completed in the same line.
    let command = item
        .pointer("/action/command")
        .and_then(Value::as_str)
        .or_else(|| item.get("command").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let exit_code = item
        .pointer("/aggregate/exit_code")
        .and_then(Value::as_i64)
        .map(|c| c as i32);

    let mut events = Vec::new();
    if !command.is_empty() {
        events.push(NormalizedEvent::CommandStarted {
            command: command.clone(),
        });
        if let Some(code) = exit_code {
            events.push(NormalizedEvent::CommandCompleted {
                command,
                exit_code: Some(code),
                summary: format!("exit {}", code),
            });
        }
    }
    events
}

fn parse_file_change(item: &Value) -> Vec<NormalizedEvent> {
    let changes = item.get("changes").and_then(Value::as_array);
    let mut events = Vec::new();
    if let Some(changes) = changes {
        for change in changes {
            let path = change
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if path.is_empty() {
                continue;
            }
            events.push(NormalizedEvent::FileChanged {
                path,
                added: None,
                removed: None,
            });
        }
    }
    if events.is_empty() {
        // Some versions put a single path at top level.
        if let Some(path) = item.get("path").and_then(Value::as_str) {
            if !path.is_empty() {
                events.push(NormalizedEvent::FileChanged {
                    path: path.to_string(),
                    added: None,
                    removed: None,
                });
            }
        }
    }
    events
}

fn truncate(value: &str, limit: usize) -> String {
    let chars: Vec<char> = value.chars().take(limit + 1).collect();
    if chars.len() <= limit {
        value.to_string()
    } else {
        let mut s: String = chars.into_iter().take(limit).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NormalizedEvent;

    fn parse(adapter: &CodexAdapter, line: &str) -> Vec<NormalizedEvent> {
        adapter.parse_line(line)
    }

    #[test]
    fn parses_thread_started() {
        let a = CodexAdapter;
        let events = parse(
            &a,
            r#"{"type":"thread.started","thread_id":"01a04374-916c-7cc2-b0f3-290b7cc3940d"}"#,
        );
        assert_eq!(events.len(), 1);
        match &events[0] {
            NormalizedEvent::SessionCreated {
                native_session_id,
            } => {
                assert_eq!(
                    native_session_id.as_deref(),
                    Some("01a04374-916c-7cc2-b0f3-290b7cc3940d")
                );
            }
            other => panic!("expected SessionCreated, got {other:?}"),
        }
    }

    #[test]
    fn parses_agent_message() {
        let a = CodexAdapter;
        let events = parse(
            &a,
            r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"PROBE OK"}}"#,
        );
        assert_eq!(events.len(), 1);
        match &events[0] {
            NormalizedEvent::AssistantMessage { content } => {
                assert_eq!(content, "PROBE OK");
            }
            other => panic!("expected AssistantMessage, got {other:?}"),
        }
    }

    #[test]
    fn parses_turn_completed_with_usage() {
        let a = CodexAdapter;
        let events = parse(
            &a,
            r#"{"type":"turn.completed","usage":{"input_tokens":19938,"cached_input_tokens":9984,"cache_write_input_tokens":0,"output_tokens":7,"reasoning_output_tokens":0}}"#,
        );
        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], NormalizedEvent::TurnCompleted));
        match &events[1] {
            NormalizedEvent::Usage {
                input_tokens,
                output_tokens,
                cost_usd,
            } => {
                assert_eq!(*input_tokens, Some(19938));
                assert_eq!(*output_tokens, Some(7));
                assert_eq!(*cost_usd, None);
            }
            other => panic!("expected Usage, got {other:?}"),
        }
    }

    #[test]
    fn ignores_malformed_line() {
        let a = CodexAdapter;
        assert!(parse(&a, "not json").is_empty());
        assert!(parse(&a, "").is_empty());
    }

    #[test]
    fn builds_new_session_invocation() {
        let a = CodexAdapter;
        let inv = a.invocation(
            AdapterRequest {
                prompt: "fix the bug".into(),
                working_directory: "/tmp/proj".into(),
                native_session_id: None,
            },
            std::path::Path::new("/opt/homebrew/bin/codex"),
        );
        assert_eq!(inv.args[0], "exec");
        assert_eq!(inv.args[1], "--json");
        assert_eq!(inv.args[2], "-C");
        assert_eq!(inv.args[3], "/tmp/proj");
        assert_eq!(inv.args[4], "fix the bug");
    }

    #[test]
    fn builds_resume_invocation() {
        let a = CodexAdapter;
        let inv = a.invocation(
            AdapterRequest {
                prompt: "continue".into(),
                working_directory: "/tmp/proj".into(),
                native_session_id: Some("01a04374".into()),
            },
            std::path::Path::new("/opt/homebrew/bin/codex"),
        );
        assert_eq!(inv.args[0], "exec");
        assert_eq!(inv.args[1], "resume");
        assert_eq!(inv.args[2], "01a04374");
        assert_eq!(inv.args[3], "--json");
        assert_eq!(inv.args[4], "continue");
    }
}
