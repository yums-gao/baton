use crate::discovery::open_opencode_db;
use crate::models::{MessageRole, NormalizedMessage, ProviderId, SessionSummary};
use anyhow::{Context, Result};
use chrono::DateTime;
use regex::Regex;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

const MAX_MESSAGES: usize = 2_000;
const MAX_MESSAGE_CHARS: usize = 120_000;
const MAX_TOTAL_CHARS: usize = 1_800_000;
const MAX_JSONL_BYTES: u64 = 96 * 1024 * 1024;
const JSONL_HEAD_BYTES: u64 = 4 * 1024 * 1024;
const MAX_JSONL_LINE_BYTES: usize = 2 * 1024 * 1024;
const MAX_JSONL_RECORDS: usize = 120_000;
const JSONL_HEAD_RECORDS: usize = 4_096;
const MAX_OPENCODE_MESSAGES: usize = 2_000;
const MAX_OPENCODE_PARTS: usize = 12_000;
const MAX_OPENCODE_FIRST_USER_PARTS: usize = 512;
const MAX_OPENCODE_MESSAGE_JSON_BYTES: usize = 256 * 1024;
const MAX_OPENCODE_PART_JSON_BYTES: usize = 2 * 1024 * 1024;

static NAMED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(api[_ -]?key|access[_ -]?token|auth[_ -]?token|password|secret)\s*[:=]\s*[\"']?([A-Za-z0-9_./+=-]{8,})"#,
    )
    .expect("valid secret regex")
});
static TOKEN_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(sk-(?:ant-|proj-)?[A-Za-z0-9_-]{12,}|github_pat_[A-Za-z0-9_]{12,}|gh[pousr]_[A-Za-z0-9]{12,}|xox[baprs]-[A-Za-z0-9-]{12,}|AKIA[A-Z0-9]{12,})\b",
    )
    .expect("valid token regex")
});
static AUTHORIZATION_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(authorization\s*:\s*(?:bearer|basic)\s+)[^\s"'<>]+"#)
        .expect("valid authorization regex")
});
static GENERIC_TOKEN_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(token|bearer[_ -]?token|refresh[_ -]?token|id[_ -]?token)\b\s*[:=]\s*[\"']?([^\s\"'&,;]{8,})"#,
    )
    .expect("valid generic token regex")
});
static JWT_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\beyJ[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}\b")
        .expect("valid jwt regex")
});
static PEM_PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)-----BEGIN (?:[A-Z0-9]+ )?PRIVATE KEY-----.*?-----END (?:[A-Z0-9]+ )?PRIVATE KEY-----",
    )
    .expect("valid private key regex")
});
static URL_QUERY_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)([?&](?:api[_-]?key|access[_-]?token|auth[_-]?token|refresh[_-]?token|token|password|secret)=)[^&#\s]+",
    )
    .expect("valid URL query regex")
});
static URL_USERINFO_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(https?://)[^/@\s:]+:[^/@\s]+@").expect("valid URL userinfo regex")
});

pub struct LoadedTranscript {
    pub messages: Vec<NormalizedMessage>,
    pub warnings: Vec<String>,
    pub git_status: Option<String>,
}

pub fn load(summary: &SessionSummary) -> Result<LoadedTranscript> {
    let (messages, mut warnings) = match summary.provider {
        ProviderId::Codex => parse_codex(Path::new(&summary.locator))?,
        ProviderId::Claude => {
            parse_parented_jsonl(Path::new(&summary.locator), ParentedKind::Claude)?
        }
        ProviderId::Pi => parse_parented_jsonl(Path::new(&summary.locator), ParentedKind::Pi)?,
        ProviderId::Opencode => parse_opencode(&summary.session_id)?,
        ProviderId::Kiro => parse_kiro(Path::new(&summary.locator))?,
        ProviderId::Cursor => parse_cursor(Path::new(&summary.locator))?,
        // Devin and AGY transcript parsing is not wired yet; their sessions are
        // still listed by discovery, but handoff from them is not supported.
        ProviderId::Devin | ProviderId::Agy => {
            return Ok(LoadedTranscript {
                messages: Vec::new(),
                warnings: vec![format!(
                    "{} 的会话正文解析尚未实现，接力包仅包含元数据。",
                    summary.provider.display_name()
                )],
                git_status: None,
            });
        }
    };

    let messages = bounded_and_redacted(messages, &mut warnings);
    if messages.is_empty() {
        warnings
            .push("没有读取到可移植的用户或助手文本；接力包仍包含会话和工作区元数据。".to_string());
    }

    Ok(LoadedTranscript {
        messages,
        warnings,
        git_status: summary.workspace.as_deref().and_then(read_git_status),
    })
}

fn parse_codex(path: &Path) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let mut response_messages = Vec::new();
    let mut event_messages = Vec::new();
    let stats = visit_jsonl(path, |value| {
        let timestamp = value
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_timestamp_ms);
        let outer_type = value.get("type").and_then(Value::as_str);
        let payload = value.get("payload").unwrap_or(&Value::Null);
        if outer_type == Some("response_item")
            && payload.get("type").and_then(Value::as_str) == Some("message")
        {
            let role = payload
                .get("role")
                .and_then(Value::as_str)
                .and_then(normalize_role);
            let content = payload.get("content").and_then(text_content);
            if let (Some(role), Some(content)) = (role, content) {
                response_messages.push(NormalizedMessage {
                    role,
                    content,
                    timestamp_ms: timestamp,
                });
            }
        } else if outer_type == Some("event_msg") {
            let event_type = payload.get("type").and_then(Value::as_str);
            let role = match event_type {
                Some("user_message") => Some(MessageRole::User),
                Some("agent_message") => Some(MessageRole::Assistant),
                _ => None,
            };
            let content = payload
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let (Some(role), Some(content)) = (role, content) {
                event_messages.push(NormalizedMessage {
                    role,
                    content,
                    timestamp_ms: timestamp,
                });
            }
        }
    })
    .with_context(|| format!("无法打开 Codex 会话 {}", path.display()))?;

    let messages = if response_messages.is_empty() {
        event_messages
    } else {
        response_messages
    };
    let mut warnings = Vec::new();
    append_jsonl_warnings(&mut warnings, &stats, "Codex");
    Ok((messages, warnings))
}

#[derive(Clone, Copy)]
enum ParentedKind {
    Claude,
    Pi,
}

struct MessageNode {
    id: String,
    parent_id: Option<String>,
    message: Option<NormalizedMessage>,
}

fn parse_parented_jsonl(
    path: &Path,
    kind: ParentedKind,
) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let mut nodes = HashMap::<String, MessageNode>::new();
    let mut leaf_id = None;
    let mut first_user = None::<(String, NormalizedMessage)>;
    let stats = visit_jsonl(path, |value| {
        let node = match kind {
            ParentedKind::Claude => claude_node(&value),
            ParentedKind::Pi => pi_node(&value),
        };
        if let Some(node) = node {
            if first_user.is_none()
                && node
                    .message
                    .as_ref()
                    .is_some_and(|message| message.role == MessageRole::User)
            {
                first_user = node
                    .message
                    .clone()
                    .map(|message| (node.id.clone(), message));
            }
            leaf_id = Some(node.id.clone());
            nodes.insert(node.id.clone(), node);
        }
    })
    .with_context(|| format!("无法打开会话 {}", path.display()))?;

    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    let mut current = leaf_id;
    while let Some(id) = current {
        if !seen.insert(id.clone()) {
            break;
        }
        let Some(node) = nodes.remove(&id) else { break };
        current = node.parent_id.clone();
        if let Some(message) = node.message {
            ordered.push(message);
        }
    }
    ordered.reverse();
    if stats.limited {
        if let Some((id, message)) = first_user {
            if !seen.contains(&id) {
                ordered.insert(0, message);
            }
        }
    }

    let mut warnings = Vec::new();
    append_jsonl_warnings(&mut warnings, &stats, "JSONL");
    Ok((ordered, warnings))
}

fn claude_node(value: &Value) -> Option<MessageNode> {
    if value
        .get("isSidechain")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || value
            .get("isMeta")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return None;
    }
    let record_type = value.get("type").and_then(Value::as_str)?;
    if !matches!(record_type, "user" | "assistant") {
        return None;
    }
    let message = value.get("message");
    let role = message
        .and_then(|message| message.get("role"))
        .and_then(Value::as_str)
        .and_then(normalize_role);
    let content = message
        .and_then(|message| message.get("content"))
        .and_then(text_content);
    let normalized = role.zip(content).map(|(role, content)| NormalizedMessage {
        role,
        content,
        timestamp_ms: value
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_timestamp_ms),
    });
    Some(MessageNode {
        id: value.get("uuid")?.as_str()?.to_string(),
        parent_id: value
            .get("parentUuid")
            .and_then(Value::as_str)
            .map(str::to_string),
        message: normalized,
    })
}

fn pi_node(value: &Value) -> Option<MessageNode> {
    if value.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }
    let message = value.get("message");
    let role = message
        .and_then(|message| message.get("role"))
        .and_then(Value::as_str)
        .and_then(normalize_role);
    let content = message
        .and_then(|message| message.get("content"))
        .and_then(text_content);
    let normalized = role.zip(content).map(|(role, content)| NormalizedMessage {
        role,
        content,
        timestamp_ms: message
            .and_then(|message| message.get("timestamp"))
            .and_then(Value::as_i64)
            .or_else(|| {
                value
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_timestamp_ms)
            }),
    });
    Some(MessageNode {
        id: value.get("id")?.as_str()?.to_string(),
        parent_id: value
            .get("parentId")
            .and_then(Value::as_str)
            .map(str::to_string),
        message: normalized,
    })
}

fn parse_opencode(session_id: &str) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let connection = open_opencode_db()?;
    parse_opencode_connection(&connection, session_id)
}

fn parse_opencode_connection(
    connection: &Connection,
    session_id: &str,
) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let mut message_statement = connection.prepare(
        "SELECT id, CASE WHEN length(CAST(data AS BLOB)) <= ?2 THEN data END, \
                length(CAST(data AS BLOB)), time_created \
         FROM message WHERE session_id = ?1 \
         ORDER BY time_created DESC, id DESC LIMIT ?3",
    )?;
    let mut message_rows = message_statement.query(params![
        session_id,
        MAX_OPENCODE_MESSAGE_JSON_BYTES as i64,
        (MAX_OPENCODE_MESSAGES + 1) as i64,
    ])?;
    let mut recent = Vec::<(String, Option<MessageRole>, i64)>::new();
    let mut oversized_messages = HashSet::new();
    let mut has_older_messages = false;
    while let Some(row) = message_rows.next()? {
        if recent.len() == MAX_OPENCODE_MESSAGES {
            has_older_messages = true;
            break;
        }
        let id: String = row.get(0)?;
        let data: Option<String> = row.get(1)?;
        let size: i64 = row.get(2)?;
        let timestamp: i64 = row.get(3)?;
        if size > MAX_OPENCODE_MESSAGE_JSON_BYTES as i64 {
            oversized_messages.insert(id.clone());
        }
        let role = data
            .as_deref()
            .and_then(|data| serde_json::from_str::<Value>(data).ok())
            .and_then(|value| {
                value
                    .get("role")
                    .and_then(Value::as_str)
                    .and_then(normalize_role)
            });
        recent.push((id, role, timestamp));
    }

    let mut part_statement = connection.prepare(
        "WITH latest AS (\
             SELECT id, time_created FROM message WHERE session_id = ?1 \
             ORDER BY time_created DESC, id DESC LIMIT ?2\
         ) \
         SELECT m.id, CASE WHEN length(CAST(p.data AS BLOB)) <= ?3 THEN p.data END, \
                length(CAST(p.data AS BLOB)) \
         FROM latest m JOIN part p ON p.message_id = m.id \
         ORDER BY m.time_created DESC, m.id DESC, p.id ASC LIMIT ?4",
    )?;
    let mut part_rows = part_statement.query(params![
        session_id,
        MAX_OPENCODE_MESSAGES as i64,
        MAX_OPENCODE_PART_JSON_BYTES as i64,
        (MAX_OPENCODE_PARTS + 1) as i64,
    ])?;
    let mut text_by_message = HashMap::<String, Vec<String>>::new();
    let mut oversized_parts = 0usize;
    let mut parts_limited = false;
    let mut part_count = 0usize;
    while let Some(row) = part_rows.next()? {
        if part_count == MAX_OPENCODE_PARTS {
            parts_limited = true;
            break;
        }
        part_count += 1;
        let message_id: String = row.get(0)?;
        let part_data: Option<String> = row.get(1)?;
        let part_size: i64 = row.get(2)?;
        if part_size > MAX_OPENCODE_PART_JSON_BYTES as i64 {
            oversized_parts += 1;
        }
        let part_value = part_data
            .as_deref()
            .and_then(|data| serde_json::from_str::<Value>(data).ok())
            .unwrap_or(Value::Null);
        if part_value.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(text) = part_value.get("text").and_then(Value::as_str) {
                text_by_message
                    .entry(message_id)
                    .or_default()
                    .push(text.to_string());
            }
        }
    }
    let latest_ids = recent
        .iter()
        .map(|(id, _, _)| id.clone())
        .collect::<HashSet<_>>();
    let mut messages = recent
        .into_iter()
        .rev()
        .filter_map(|(id, role, timestamp)| {
            let content = text_by_message.remove(&id)?.join("\n");
            let role = role?;
            (!content.trim().is_empty()).then_some(NormalizedMessage {
                role,
                content,
                timestamp_ms: Some(timestamp),
            })
        })
        .collect::<Vec<_>>();

    if let Some((
        first_id,
        first_message,
        first_oversized_messages,
        first_oversized_parts,
        limited,
    )) = load_opencode_first_user(connection, session_id)?
    {
        oversized_messages.extend(first_oversized_messages);
        oversized_parts += first_oversized_parts;
        parts_limited |= limited;
        if !latest_ids.contains(&first_id) {
            if let Some(message) = first_message {
                messages.insert(0, message);
            }
        }
    }

    let mut warnings = Vec::new();
    if has_older_messages {
        warnings.push("OpenCode 会话过长，仅保留了最初任务与最新消息。".to_string());
    }
    if parts_limited {
        warnings.push("OpenCode 消息分片过多，已按本地安全上限裁剪。".to_string());
    }
    if !oversized_messages.is_empty() || oversized_parts > 0 {
        warnings.push(format!(
            "跳过了 {} 条超大 OpenCode 消息元数据和 {oversized_parts} 个超大文本分片。",
            oversized_messages.len()
        ));
    }
    Ok((messages, warnings))
}

type OpenCodeFirstUser = (
    String,
    Option<NormalizedMessage>,
    HashSet<String>,
    usize,
    bool,
);

fn load_opencode_first_user(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<OpenCodeFirstUser>> {
    let mut statement = connection.prepare(
        "WITH first_user AS (\
             SELECT id, data, time_created FROM message \
             WHERE session_id = ?1 AND json_valid(data) \
               AND json_extract(data, '$.role') = 'user' \
             ORDER BY time_created ASC, id ASC LIMIT 1\
         ) \
         SELECT m.id, \
                CASE WHEN length(CAST(m.data AS BLOB)) <= ?2 THEN m.data END, \
                length(CAST(m.data AS BLOB)), m.time_created, \
                CASE WHEN length(CAST(p.data AS BLOB)) <= ?3 THEN p.data END, \
                length(CAST(p.data AS BLOB)) \
         FROM first_user m LEFT JOIN part p ON p.message_id = m.id \
         ORDER BY p.id ASC LIMIT ?4",
    )?;
    let mut rows = statement.query(params![
        session_id,
        MAX_OPENCODE_MESSAGE_JSON_BYTES as i64,
        MAX_OPENCODE_PART_JSON_BYTES as i64,
        (MAX_OPENCODE_FIRST_USER_PARTS + 1) as i64,
    ])?;
    let mut id = None::<String>;
    let mut role = None::<MessageRole>;
    let mut timestamp = None::<i64>;
    let mut text = Vec::new();
    let mut oversized_messages = HashSet::new();
    let mut oversized_parts = 0usize;
    let mut row_count = 0usize;
    let mut limited = false;

    while let Some(row) = rows.next()? {
        if row_count >= MAX_OPENCODE_FIRST_USER_PARTS {
            limited = true;
            break;
        }
        row_count += 1;
        let message_id: String = row.get(0)?;
        id.get_or_insert_with(|| message_id.clone());
        let message_data: Option<String> = row.get(1)?;
        let message_size: i64 = row.get(2)?;
        timestamp = Some(row.get(3)?);
        let part_data: Option<String> = row.get(4)?;
        let part_size: Option<i64> = row.get(5)?;
        if message_size > MAX_OPENCODE_MESSAGE_JSON_BYTES as i64 {
            oversized_messages.insert(message_id);
        }
        if part_size.is_some_and(|size| size > MAX_OPENCODE_PART_JSON_BYTES as i64) {
            oversized_parts += 1;
        }
        if role.is_none() {
            role = message_data
                .as_deref()
                .and_then(|data| serde_json::from_str::<Value>(data).ok())
                .and_then(|value| {
                    value
                        .get("role")
                        .and_then(Value::as_str)
                        .and_then(normalize_role)
                });
        }
        let part_value = part_data
            .as_deref()
            .and_then(|data| serde_json::from_str::<Value>(data).ok())
            .unwrap_or(Value::Null);
        if part_value.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(value) = part_value.get("text").and_then(Value::as_str) {
                text.push(value.to_string());
            }
        }
    }

    let Some(id) = id else { return Ok(None) };
    let content = text.join("\n");
    let message = role
        .filter(|role| *role == MessageRole::User)
        .filter(|_| !content.trim().is_empty())
        .map(|role| NormalizedMessage {
            role,
            content,
            timestamp_ms: timestamp,
        });
    Ok(Some((
        id,
        message,
        oversized_messages,
        oversized_parts,
        limited,
    )))
}

fn parse_kiro(path: &Path) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let mut messages = Vec::new();
    let stats = visit_jsonl(path, |value| {
        let kind = value.get("kind").and_then(Value::as_str);
        if kind == Some("Clear") {
            messages.clear();
            return;
        }
        let role = match kind {
            Some("Prompt") => Some(MessageRole::User),
            Some("AssistantMessage") => Some(MessageRole::Assistant),
            _ => None,
        };
        let content = value.pointer("/data/content").and_then(text_content);
        if let (Some(role), Some(content)) = (role, content) {
            let timestamp = value
                .pointer("/data/meta/timestamp")
                .and_then(Value::as_i64)
                .map(seconds_or_ms);
            messages.push(NormalizedMessage {
                role,
                content,
                timestamp_ms: timestamp,
            });
        }
    })
    .with_context(|| format!("无法打开 Kiro 会话 {}", path.display()))?;
    let mut warnings = Vec::new();
    append_jsonl_warnings(&mut warnings, &stats, "Kiro");
    Ok((messages, warnings))
}

fn parse_cursor(session_dir: &Path) -> Result<(Vec<NormalizedMessage>, Vec<String>)> {
    let prompt_path = session_dir.join("prompt_history.json");
    let prompts: Vec<String> = if prompt_path.exists() {
        if fs::metadata(&prompt_path)?.len() > 16 * 1024 * 1024 {
            anyhow::bail!("Cursor 提示历史超过本地安全读取上限");
        }
        let session_root = session_dir
            .canonicalize()
            .context("Cursor 会话目录已不可用")?;
        let canonical_prompt = prompt_path
            .canonicalize()
            .context("Cursor 提示历史已不可用")?;
        if !canonical_prompt.starts_with(&session_root) {
            anyhow::bail!("拒绝读取 Cursor 会话目录之外的提示历史");
        }
        serde_json::from_reader(open_read_only_no_follow(&canonical_prompt)?)
            .with_context(|| format!("无法解析 Cursor 提示历史 {}", prompt_path.display()))?
    } else {
        Vec::new()
    };
    let messages = prompts
        .into_iter()
        .filter(|prompt| !prompt.trim().is_empty())
        .map(|content| NormalizedMessage {
            role: MessageRole::User,
            content,
            timestamp_ms: None,
        })
        .collect();
    Ok((
        messages,
        vec!["Cursor 当前格式未公开；接力包包含可安全读取的用户提示，但不伪造或写入其私有会话数据库。".to_string()],
    ))
}

#[derive(Default)]
struct JsonlStats {
    malformed: usize,
    oversized_lines: usize,
    limited: bool,
}

fn visit_jsonl(path: &Path, mut visitor: impl FnMut(Value)) -> Result<JsonlStats> {
    let size = fs::metadata(path)?.len();
    let mut malformed = 0usize;
    let mut oversized_lines = 0usize;
    let mut limited = false;
    let mut head_records = 0usize;
    let mut tail_overflowed = false;
    let tail_capacity = MAX_JSONL_RECORDS.saturating_sub(JSONL_HEAD_RECORDS);
    let mut tail_lines = VecDeque::<Vec<u8>>::with_capacity(tail_capacity.min(8_192));
    {
        let mut collect_line = |line: Vec<u8>| {
            if head_records < JSONL_HEAD_RECORDS {
                head_records += 1;
                visit_jsonl_line(line, &mut malformed, &mut visitor);
            } else {
                if tail_lines.len() == tail_capacity {
                    tail_lines.pop_front();
                    tail_overflowed = true;
                }
                tail_lines.push_back(line);
            }
        };
        if size <= MAX_JSONL_BYTES {
            visit_jsonl_range(
                path,
                0,
                size,
                false,
                &mut oversized_lines,
                &mut limited,
                &mut collect_line,
            )?;
        } else {
            limited = true;
            visit_jsonl_range(
                path,
                0,
                JSONL_HEAD_BYTES,
                false,
                &mut oversized_lines,
                &mut limited,
                &mut collect_line,
            )?;
            let tail_bytes = MAX_JSONL_BYTES - JSONL_HEAD_BYTES;
            visit_jsonl_range(
                path,
                size - tail_bytes,
                tail_bytes,
                true,
                &mut oversized_lines,
                &mut limited,
                &mut collect_line,
            )?;
        }
    }
    limited |= tail_overflowed;
    for line in tail_lines {
        visit_jsonl_line(line, &mut malformed, &mut visitor);
    }
    Ok(JsonlStats {
        malformed,
        oversized_lines,
        limited,
    })
}

fn visit_jsonl_line(line: Vec<u8>, malformed: &mut usize, visitor: &mut impl FnMut(Value)) {
    match serde_json::from_slice::<Value>(&line) {
        Ok(value) => {
            visitor(value);
        }
        Err(_) => *malformed += 1,
    }
}

fn visit_jsonl_range(
    path: &Path,
    start: u64,
    length: u64,
    skip_partial_first_line: bool,
    oversized_lines: &mut usize,
    limited: &mut bool,
    visitor: &mut impl FnMut(Vec<u8>),
) -> Result<()> {
    let mut file = open_read_only_no_follow(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut reader = BufReader::new(file);
    let mut consumed = 0u64;

    if skip_partial_first_line && start > 0 {
        discard_through_newline(&mut reader, &mut consumed, length)?;
    }

    let mut line = Vec::with_capacity(8 * 1024);
    while consumed < length {
        line.clear();
        let mut oversized = false;
        let mut complete = false;
        let mut reached_eof = false;

        while consumed < length {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                reached_eof = true;
                complete = !line.is_empty() || oversized;
                break;
            }
            let remaining = (length - consumed) as usize;
            let slice = &available[..available.len().min(remaining)];
            let newline = slice.iter().position(|byte| *byte == b'\n');
            let take = newline.map_or(slice.len(), |position| position + 1);
            if !oversized {
                if line.len().saturating_add(take) <= MAX_JSONL_LINE_BYTES {
                    line.extend_from_slice(&slice[..take]);
                } else {
                    oversized = true;
                    line.clear();
                }
            }
            reader.consume(take);
            consumed += take as u64;
            if newline.is_some() {
                complete = true;
                break;
            }
        }

        if !complete {
            *limited = true;
            break;
        }
        if oversized {
            *oversized_lines += 1;
            if reached_eof {
                break;
            }
            continue;
        }
        while line
            .last()
            .is_some_and(|byte| matches!(*byte, b'\n' | b'\r'))
        {
            line.pop();
        }
        if line.is_empty() {
            if reached_eof {
                break;
            }
            continue;
        }
        visitor(std::mem::take(&mut line));
        if reached_eof {
            break;
        }
    }
    Ok(())
}

fn open_read_only_no_follow(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options
        .open(path)
        .with_context(|| format!("无法只读打开 {}", path.display()))
}

fn discard_through_newline(
    reader: &mut BufReader<File>,
    consumed: &mut u64,
    length: u64,
) -> Result<()> {
    while *consumed < length {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        let remaining = (length - *consumed) as usize;
        let slice = &available[..available.len().min(remaining)];
        let newline = slice.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(slice.len(), |position| position + 1);
        reader.consume(take);
        *consumed += take as u64;
        if newline.is_some() {
            break;
        }
    }
    Ok(())
}

fn append_jsonl_warnings(warnings: &mut Vec<String>, stats: &JsonlStats, provider: &str) {
    if stats.malformed > 0 {
        warnings.push(format!(
            "跳过了 {} 条未完成或无法识别的 {provider} 记录。",
            stats.malformed
        ));
    }
    if stats.oversized_lines > 0 {
        warnings.push(format!(
            "跳过了 {} 条超过单行安全上限的 {provider} 记录。",
            stats.oversized_lines
        ));
    }
    if stats.limited {
        warnings.push(format!(
            "{provider} 会话超过解析预算，仅提取了最初任务与最新记录。"
        ));
    }
}

fn text_content(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => non_blank(text.clone()),
        Value::Array(items) => {
            let texts = items
                .iter()
                .filter_map(|item| {
                    let kind = item
                        .get("type")
                        .or_else(|| item.get("kind"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !matches!(kind.as_str(), "text" | "input_text" | "output_text") {
                        return None;
                    }
                    item.get("text")
                        .or_else(|| item.get("data"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect::<Vec<_>>()
                .join("\n");
            non_blank(texts)
        }
        _ => None,
    }
}

fn normalize_role(value: &str) -> Option<MessageRole> {
    match value.to_ascii_lowercase().as_str() {
        "user" => Some(MessageRole::User),
        "assistant" => Some(MessageRole::Assistant),
        _ => None,
    }
}

fn bounded_and_redacted(
    messages: Vec<NormalizedMessage>,
    warnings: &mut Vec<String>,
) -> Vec<NormalizedMessage> {
    let message_count = messages.len();
    let first_user = messages
        .iter()
        .position(|message| message.role == MessageRole::User);
    let tail_capacity = MAX_MESSAGES.saturating_sub(usize::from(first_user.is_some()));
    let tail_start = message_count.saturating_sub(tail_capacity);
    let mut candidates = messages
        .into_iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) == first_user || *index >= tail_start)
        .map(|(index, mut message)| {
            let original = message.content;
            let cleaned = sanitize_text(&original);
            let redacted = cleaned != original;
            let (content, truncated) = truncate_chars(&cleaned, MAX_MESSAGE_CHARS);
            message.content = content;
            (index, message, redacted, truncated)
        })
        .collect::<Vec<_>>();

    let mut truncated = message_count > candidates.len();
    let mut redacted = false;
    for (_, _, was_redacted, was_truncated) in &candidates {
        redacted |= *was_redacted;
        truncated |= *was_truncated;
    }

    let first_candidate = first_user.and_then(|index| {
        candidates
            .iter()
            .position(|(candidate_index, _, _, _)| *candidate_index == index)
            .map(|position| candidates.remove(position))
    });
    let mut remaining = MAX_TOTAL_CHARS;
    let mut kept = Vec::new();
    if let Some((index, mut message, _, _)) = first_candidate {
        let (content, was_truncated) = truncate_chars(&message.content, remaining);
        truncated |= was_truncated;
        remaining = remaining.saturating_sub(content.chars().count());
        message.content = content;
        kept.push((index, message));
    }
    for (index, mut message, _, _) in candidates.into_iter().rev() {
        if remaining == 0 {
            truncated = true;
            break;
        }
        let content_len = message.content.chars().count();
        if content_len > remaining {
            let (content, _) = truncate_chars(&message.content, remaining);
            message.content = content;
            truncated = true;
        }
        remaining = remaining.saturating_sub(message.content.chars().count());
        kept.push((index, message));
    }
    kept.sort_by_key(|(index, _)| *index);
    let result = kept.into_iter().map(|(_, message)| message).collect();

    if truncated {
        warnings.push("会话过长，接力包已按本地安全上限裁剪。源会话未被修改。".to_string());
    }
    if redacted {
        warnings.push("检测到疑似密钥、令牌或控制字符，已在接力包中安全处理。".to_string());
    }
    result
}

pub(crate) fn sanitize_text(value: &str) -> String {
    let safe = value
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect::<String>();
    let private_keys = PEM_PRIVATE_KEY.replace_all(&safe, "[REDACTED_PRIVATE_KEY]");
    let authorization = AUTHORIZATION_SECRET.replace_all(&private_keys, "$1[REDACTED_CREDENTIAL]");
    let userinfo = URL_USERINFO_SECRET.replace_all(&authorization, "$1[REDACTED_USERINFO]@");
    let query = URL_QUERY_SECRET.replace_all(&userinfo, "$1[REDACTED]");
    let generic = GENERIC_TOKEN_SECRET.replace_all(&query, "$1=[REDACTED]");
    let named = NAMED_SECRET.replace_all(&generic, "$1=[REDACTED]");
    let jwt = JWT_SECRET.replace_all(&named, "[REDACTED_JWT]");
    TOKEN_SECRET
        .replace_all(&jwt, "[REDACTED_TOKEN]")
        .into_owned()
}

fn truncate_chars(value: &str, limit: usize) -> (String, bool) {
    if value.chars().count() <= limit {
        return (value.to_string(), false);
    }
    const MARKER: &str = "\n[…已裁剪…]";
    let marker_len = MARKER.chars().count();
    if limit <= marker_len {
        return (value.chars().take(limit).collect(), true);
    }
    let mut truncated = value.chars().take(limit - marker_len).collect::<String>();
    truncated.push_str(MARKER);
    (truncated, true)
}

fn parse_timestamp_ms(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|timestamp| timestamp.timestamp_millis())
}

fn seconds_or_ms(value: i64) -> i64 {
    if value.abs() < 10_000_000_000 {
        value * 1_000
    } else {
        value
    }
}

fn non_blank(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

fn read_git_status(workspace: &str) -> Option<String> {
    let path = PathBuf::from(workspace);
    if !path.is_dir() {
        return None;
    }
    let output = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-C",
            workspace,
            "status",
            "--short",
            "--branch",
            "--untracked-files=normal",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let status = String::from_utf8_lossy(&output.stdout).into_owned();
    non_blank(truncate_chars(&sanitize_text(&status), 24_000).0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{BufWriter, Write};
    use tempfile::TempDir;

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    fn copy_fixture(name: &str, temp: &TempDir) -> PathBuf {
        let destination = temp.path().join(name);
        fs::copy(fixture_path(name), &destination).expect("copy fictional parser fixture");
        destination
    }

    #[test]
    fn codex_prefers_response_items_and_tolerates_a_damaged_line() {
        let temp = TempDir::new().unwrap();
        let path = copy_fixture("codex.jsonl", &temp);

        let (messages, warnings) = parse_codex(&path).unwrap();

        assert_eq!(
            messages.len(),
            2,
            "event duplicates and reasoning stay excluded"
        );
        assert_eq!(messages[0].role, MessageRole::User);
        assert_eq!(messages[1].role, MessageRole::Assistant);
        assert!(messages
            .iter()
            .all(|message| message.content == "hello fixture"));
        assert_eq!(warnings, vec!["跳过了 1 条未完成或无法识别的 Codex 记录。"]);
    }

    #[test]
    fn claude_reconstructs_the_current_parent_chain_without_sidechains_or_tools() {
        let temp = TempDir::new().unwrap();
        let path = copy_fixture("claude.jsonl", &temp);

        let (messages, warnings) = parse_parented_jsonl(&path, ParentedKind::Claude).unwrap();

        assert!(warnings.is_empty());
        assert_eq!(
            messages.len(),
            2,
            "only the root and current leaf belong to the chain"
        );
        assert_eq!(messages[0].role, MessageRole::User);
        assert_eq!(messages[1].role, MessageRole::Assistant);
        assert!(messages
            .iter()
            .all(|message| message.content == "hello fixture"));
        assert_eq!(messages[1].timestamp_ms, Some(1_767_225_606_000));
    }

    #[test]
    fn pi_selects_the_last_fork_as_the_current_leaf_chain() {
        let temp = TempDir::new().unwrap();
        let path = copy_fixture("pi.jsonl", &temp);

        let (messages, warnings) = parse_parented_jsonl(&path, ParentedKind::Pi).unwrap();

        assert!(warnings.is_empty());
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, MessageRole::User);
        assert_eq!(messages[1].role, MessageRole::Assistant);
        assert_eq!(
            messages[1].timestamp_ms,
            Some(3000),
            "the later fork is current"
        );
        assert!(messages
            .iter()
            .all(|message| message.content == "hello fixture"));
    }

    #[test]
    fn kiro_keeps_prompt_and_assistant_text_only() {
        let temp = TempDir::new().unwrap();
        let path = copy_fixture("kiro.jsonl", &temp);

        let (messages, warnings) = parse_kiro(&path).unwrap();

        assert!(warnings.is_empty());
        assert_eq!(messages.len(), 2, "tool results and thinking stay excluded");
        assert_eq!(messages[0].role, MessageRole::User);
        assert_eq!(messages[1].role, MessageRole::Assistant);
        assert!(messages
            .iter()
            .all(|message| message.content == "hello fixture"));
        assert_eq!(messages[0].timestamp_ms, Some(4000));
        assert_eq!(messages[1].timestamp_ms, Some(5000));
    }

    #[test]
    fn redacts_common_secrets() {
        let input = "api_key=hellofixture123 access_token: hellofixture456 sk-hellofixture789012";
        let output = sanitize_text(input);
        assert_eq!(
            output,
            "api_key=[REDACTED] access_token=[REDACTED] [REDACTED_TOKEN]"
        );
    }

    #[test]
    fn redacts_authorization_jwt_private_keys_and_url_credentials() {
        let input = concat!(
            "Authorization: Bearer fixture-bearer-credential\n",
            "authorization: Basic Zml4dHVyZTpjcmVkZW50aWFs\n",
            "token=fixture-generic-token\n",
            "eyJmaXh0dXJl.e yJmaXh0dXJl.signature-placeholder\n",
            "eyJmaXh0dXJl.eyJmaXh0dXJl.c2lnbmF0dXJl\n",
            "-----BEGIN PRIVATE KEY-----\nfixture-private-material\n-----END PRIVATE KEY-----\n",
            "https://fixture-user:fixture-password@example.invalid/path?token=fixture-query-token&safe=yes\n",
        );

        let output = sanitize_text(input);

        for secret in [
            "fixture-bearer-credential",
            "Zml4dHVyZTpjcmVkZW50aWFs",
            "fixture-generic-token",
            "eyJmaXh0dXJl.eyJmaXh0dXJl.c2lnbmF0dXJl",
            "fixture-private-material",
            "fixture-user:fixture-password",
            "fixture-query-token",
        ] {
            assert!(!output.contains(secret), "secret fixture must be redacted");
        }
        assert!(output.contains("Authorization: Bearer [REDACTED_CREDENTIAL]"));
        assert!(output.contains("[REDACTED_JWT]"));
        assert!(output.contains("[REDACTED_PRIVATE_KEY]"));
        assert!(output.contains("https://[REDACTED_USERINFO]@example.invalid"));
        assert!(output.contains("?token=[REDACTED]&safe=yes"));
    }

    #[test]
    fn truncates_utf8_on_character_boundaries() {
        let input = "接力棒hello fixture";
        let (output, was_truncated) = truncate_chars(input, 12);

        assert!(was_truncated);
        assert!(output.starts_with("接力"));
        assert!(output.ends_with("\n[…已裁剪…]"));
        assert!(std::str::from_utf8(output.as_bytes()).is_ok());
    }

    #[test]
    fn parses_fixture_text_content() {
        let value: Value = serde_json::from_str(
            r#"[{"type":"text","text":"hello fixture"},{"type":"tool_use","name":"read"}]"#,
        )
        .unwrap();
        assert_eq!(text_content(&value).as_deref(), Some("hello fixture"));
    }

    #[test]
    fn long_history_keeps_the_first_task_and_latest_progress() {
        let mut warnings = Vec::new();
        let messages = (0..MAX_MESSAGES + 25)
            .map(|index| NormalizedMessage {
                role: if index == 0 {
                    MessageRole::User
                } else {
                    MessageRole::Assistant
                },
                content: format!("fixture message {index}"),
                timestamp_ms: None,
            })
            .collect();

        let bounded = bounded_and_redacted(messages, &mut warnings);

        assert_eq!(bounded.len(), MAX_MESSAGES);
        assert_eq!(bounded.first().unwrap().content, "fixture message 0");
        assert_eq!(
            bounded.last().unwrap().content,
            format!("fixture message {}", MAX_MESSAGES + 24)
        );
        assert!(!bounded
            .iter()
            .any(|message| message.content == "fixture message 1"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn opencode_does_not_merge_distinct_messages_with_the_same_timestamp() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);\
                 CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, data TEXT);",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO message VALUES (?1, 'fixture-session', 1000, ?2)",
                ("fixture-message-a", r#"{"role":"assistant"}"#),
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO message VALUES (?1, 'fixture-session', 1000, ?2)",
                ("fixture-message-b", r#"{"role":"assistant"}"#),
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO part VALUES ('fixture-part-a', 'fixture-message-a', ?1)",
                [r#"{"type":"text","text":"hello fixture a"}"#],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO part VALUES ('fixture-part-b', 'fixture-message-b', ?1)",
                [r#"{"type":"text","text":"hello fixture b"}"#],
            )
            .unwrap();

        let (messages, warnings) =
            parse_opencode_connection(&connection, "fixture-session").unwrap();

        assert!(warnings.is_empty());
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, "hello fixture a");
        assert_eq!(messages[1].content, "hello fixture b");
    }

    #[test]
    fn oversized_jsonl_line_is_skipped_without_losing_the_next_record() {
        let temporary = TempDir::new().unwrap();
        let path = temporary.path().join("oversized.jsonl");
        let oversized = format!(
            "{{\"payload\":\"{}\"}}\n",
            "x".repeat(MAX_JSONL_LINE_BYTES + 1)
        );
        let valid = r#"{"timestamp":"2026-01-01T00:00:03Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"hello fixture"}]}}"#;
        fs::write(&path, format!("{oversized}{valid}\n")).unwrap();

        let (messages, warnings) = parse_codex(&path).unwrap();

        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, "hello fixture");
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("超过单行安全上限")));
    }

    #[cfg(unix)]
    #[test]
    fn source_jsonl_symlink_is_not_followed() {
        use std::os::unix::fs::symlink;
        let temporary = TempDir::new().unwrap();
        let link = temporary.path().join("source.jsonl");
        symlink(fixture_path("codex.jsonl"), &link).unwrap();
        assert!(parse_codex(&link).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn git_snapshot_does_not_refresh_the_index() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let temporary = TempDir::new().unwrap();
        let workspace = temporary.path();
        assert!(Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(workspace)
            .status()
            .unwrap()
            .success());
        fs::write(workspace.join("fixture.txt"), "hello fixture\n").unwrap();
        assert!(Command::new("git")
            .args(["add", "fixture.txt"])
            .current_dir(workspace)
            .status()
            .unwrap()
            .success());
        let index = workspace.join(".git/index");
        let before = fs::read(&index).unwrap();
        fs::write(workspace.join("fixture.txt"), "changed fixture\n").unwrap();

        let status = read_git_status(&workspace.to_string_lossy()).unwrap();

        assert!(status.contains("fixture.txt"));
        assert_eq!(fs::read(index).unwrap(), before);
    }

    #[test]
    fn jsonl_record_budget_always_keeps_the_last_record() {
        let temporary = TempDir::new().unwrap();
        let path = temporary.path().join("many-records.jsonl");
        let file = File::create(&path).unwrap();
        let mut writer = BufWriter::new(file);
        for index in 0..MAX_JSONL_RECORDS + 32 {
            writeln!(writer, "{{\"index\":{index}}}").unwrap();
        }
        writeln!(writer, "{{\"marker\":\"latest fixture\"}}").unwrap();
        writer.flush().unwrap();

        let mut saw_latest = false;
        let stats = visit_jsonl(&path, |value| {
            saw_latest |= value.get("marker").and_then(Value::as_str) == Some("latest fixture");
        })
        .unwrap();

        assert!(stats.limited);
        assert!(
            saw_latest,
            "the latest record must survive the record budget"
        );
    }

    #[test]
    fn opencode_keeps_first_user_and_latest_messages_with_bounded_parts() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);\
                 CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, data TEXT);",
            )
            .unwrap();
        let transaction = connection.transaction().unwrap();
        transaction
            .execute(
                "INSERT INTO message VALUES ('first-user', 'fixture-session', 0, '{\"role\":\"user\"}')",
                [],
            )
            .unwrap();
        transaction
            .execute(
                "INSERT INTO part VALUES ('first-user-part', 'first-user', '{\"type\":\"text\",\"text\":\"first fixture task\"}')",
                [],
            )
            .unwrap();
        for index in 0..MAX_OPENCODE_MESSAGES + 5 {
            transaction
                .execute(
                    "INSERT INTO message VALUES (?1, 'fixture-session', ?2, '{\"role\":\"assistant\"}')",
                    params![format!("message-{index:05}"), index as i64 + 1],
                )
                .unwrap();
            transaction
                .execute(
                    "INSERT INTO part VALUES (?1, ?2, ?3)",
                    params![
                        format!("part-{index:05}"),
                        format!("message-{index:05}"),
                        format!(r#"{{"type":"text","text":"latest fixture {index}"}}"#),
                    ],
                )
                .unwrap();
        }
        transaction.commit().unwrap();

        let (messages, warnings) =
            parse_opencode_connection(&connection, "fixture-session").unwrap();

        assert_eq!(messages.first().unwrap().content, "first fixture task");
        assert_eq!(
            messages.last().unwrap().content,
            format!("latest fixture {}", MAX_OPENCODE_MESSAGES + 4)
        );
        assert!(messages
            .iter()
            .all(|message| message.content != "latest fixture 0"));
        assert!(warnings.iter().any(|warning| warning.contains("仅保留")));
    }

    #[test]
    fn opencode_skips_oversized_json_and_limits_part_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);\
                 CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, data TEXT);",
            )
            .unwrap();
        let oversized_message = format!(
            r#"{{"role":"assistant","padding":"{}"}}"#,
            "x".repeat(MAX_OPENCODE_MESSAGE_JSON_BYTES)
        );
        connection
            .execute(
                "INSERT INTO message VALUES ('oversized-message', 'fixture-session', 3, ?1)",
                [oversized_message],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO part VALUES ('oversized-message-part', 'oversized-message', '{\"type\":\"text\",\"text\":\"must not survive\"}')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO message VALUES ('many-parts', 'fixture-session', 2, '{\"role\":\"assistant\"}')",
                [],
            )
            .unwrap();
        let transaction = connection.transaction().unwrap();
        for index in 0..MAX_OPENCODE_PARTS + 2 {
            transaction
                .execute(
                    "INSERT INTO part VALUES (?1, 'many-parts', '{\"type\":\"text\",\"text\":\"part fixture\"}')",
                    [format!("many-part-{index:05}")],
                )
                .unwrap();
        }
        transaction.commit().unwrap();

        let (messages, warnings) =
            parse_opencode_connection(&connection, "fixture-session").unwrap();

        assert!(messages
            .iter()
            .all(|message| !message.content.contains("must not survive")));
        assert!(warnings.iter().any(|warning| warning.contains("分片过多")));
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("超大 OpenCode 消息元数据")));
    }
}
