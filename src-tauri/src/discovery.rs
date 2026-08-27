use crate::models::{AgentInfo, ProviderId, ScanIssue, ScanResult, SessionSummary};
use anyhow::{bail, Context, Result};
use chrono::DateTime;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;
use std::cmp::Reverse;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

const MAX_SESSIONS_PER_PROVIDER: usize = 500;
const MAX_METADATA_LINES: usize = 160;
const MAX_METADATA_LINE_BYTES: usize = 512 * 1024;
const MAX_PROVIDER_METADATA_BYTES: u64 = 4 * 1024 * 1024;

pub fn scan_all() -> ScanResult {
    let agents = agent_registry();
    let mut sessions = Vec::new();
    let mut issues = Vec::new();

    for (provider, result) in [
        (ProviderId::Codex, scan_codex()),
        (ProviderId::Claude, scan_claude()),
        (ProviderId::Pi, scan_pi()),
        (ProviderId::Opencode, scan_opencode()),
        (ProviderId::Kiro, scan_kiro()),
        (ProviderId::Cursor, scan_cursor()),
        (ProviderId::Devin, scan_devin()),
        (ProviderId::Agy, scan_agy()),
    ] {
        match result {
            Ok(mut found) => sessions.append(&mut found),
            Err(error) => issues.push(ScanIssue {
                provider,
                message: concise_error(&error),
            }),
        }
    }

    sessions.sort_by_key(|session| Reverse(session.updated_at_ms));

    ScanResult {
        agents,
        sessions,
        issues,
        scanned_at_ms: now_ms(),
    }
}

pub fn find_session(source_key: &str) -> Result<SessionSummary> {
    if source_key.len() > 512 || source_key.contains(['\r', '\n', '\0']) {
        bail!("无效的源会话标识");
    }
    let (provider, native_id) = source_key.split_once(':').context("无效的源会话标识")?;
    if native_id.trim().is_empty() {
        bail!("无效的源会话标识");
    }

    let sessions = match provider {
        "codex" => scan_codex(),
        "claude" => scan_claude(),
        "pi" => scan_pi(),
        "opencode" => scan_opencode(),
        "kiro" => scan_kiro(),
        "cursor" => scan_cursor(),
        "devin" => scan_devin(),
        "agy" => scan_agy(),
        _ => bail!("不支持的源 Agent"),
    }?;
    let mut summary = sessions
        .into_iter()
        .find(|session| session.key == source_key)
        .context("源会话已移动、删除或不再可读，请重新扫描")?;
    validate_source_path(&mut summary)?;
    Ok(summary)
}

fn validate_source_path(summary: &mut SessionSummary) -> Result<()> {
    if summary.provider == ProviderId::Opencode {
        return Ok(());
    }
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let root = match summary.provider {
        ProviderId::Codex => home.join(".codex"),
        ProviderId::Claude => home.join(".claude/projects"),
        ProviderId::Pi => home.join(".pi/agent/sessions"),
        ProviderId::Kiro => home.join(".kiro/sessions/cli"),
        ProviderId::Cursor => home.join(".cursor/chats"),
        ProviderId::Devin => home.join(".local/share/devin"),
        ProviderId::Agy => home.join(".gemini/antigravity-cli"),
        ProviderId::Opencode => unreachable!(),
    };
    let root = root.canonicalize().context("源 Agent 的会话目录已不可用")?;
    let candidate = Path::new(&summary.locator)
        .canonicalize()
        .context("源会话已移动、删除或不再可读")?;
    if !candidate.starts_with(&root) {
        bail!("拒绝读取源 Agent 会话目录之外的路径");
    }
    summary.locator = candidate.to_string_lossy().into_owned();
    Ok(())
}

pub fn agent_registry() -> Vec<AgentInfo> {
    let home = dirs::home_dir();
    let definitions = [
        (
            ProviderId::Codex,
            ProviderId::Codex.binary(),
            home_path(&home, ".codex/sessions"),
            "上下文启动",
        ),
        (
            ProviderId::Claude,
            ProviderId::Claude.binary(),
            home_path(&home, ".claude/projects"),
            "上下文启动",
        ),
        (
            ProviderId::Pi,
            ProviderId::Pi.binary(),
            home_path(&home, ".pi/agent/sessions"),
            "上下文启动",
        ),
        (
            ProviderId::Opencode,
            ProviderId::Opencode.binary(),
            home_path(&home, ".local/share/opencode/opencode.db"),
            "上下文启动",
        ),
        (
            ProviderId::Kiro,
            ProviderId::Kiro.binary(),
            home_path(&home, ".kiro/sessions/cli"),
            "上下文启动",
        ),
        (
            ProviderId::Cursor,
            ProviderId::Cursor.binary(),
            home_path(&home, ".cursor/chats"),
            "工作区接力",
        ),
        (
            ProviderId::Devin,
            ProviderId::Devin.binary(),
            home_path(&home, ".local/share/devin/sessions.db"),
            "上下文启动",
        ),
        (
            ProviderId::Agy,
            ProviderId::Agy.binary(),
            home_path(&home, ".gemini/antigravity-cli/conversation_summaries.db"),
            "上下文启动",
        ),
    ];

    definitions
        .into_iter()
        .map(|(id, binary, session_path, handoff_kind)| {
            let executable = resolve_executable(binary);
            AgentInfo {
                id,
                name: id.display_name().to_string(),
                installed: executable.is_some(),
                executable: executable.map(|path| path.to_string_lossy().into_owned()),
                session_path: session_path
                    .filter(|path| path.exists())
                    .map(|path| path.to_string_lossy().into_owned()),
                handoff_kind: handoff_kind.to_string(),
            }
        })
        .collect()
}

pub fn resolve_executable(binary: &str) -> Option<PathBuf> {
    if let Ok(path) = which::which(binary) {
        if let Some(path) = verified_executable(&path) {
            return Some(path);
        }
    }

    let home = dirs::home_dir()?;
    [
        home.join(".local/bin").join(binary),
        home.join(".cargo/bin").join(binary),
        home.join(".opencode/bin").join(binary),
        home.join(".gemini/antigravity-cli/bin").join(binary),
        PathBuf::from("/opt/homebrew/bin").join(binary),
        PathBuf::from("/usr/local/bin").join(binary),
        PathBuf::from("/usr/bin").join(binary),
    ]
    .into_iter()
    .find_map(|path| verified_executable(&path))
}

fn verified_executable(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let metadata = fs::metadata(&path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(path)
}

fn scan_codex() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let Some(db) = first_existing(&[
        home.join(".codex/state_5.sqlite"),
        home.join(".codex/sqlite/state_5.sqlite"),
    ]) else {
        return Ok(Vec::new());
    };
    let connection = open_read_only(&db)?;
    scan_codex_connection(&connection)
}

fn threads_has_column(connection: &Connection, column: &str) -> Result<bool> {
    let mut statement = connection.prepare("PRAGMA table_info(threads)")?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn scan_codex_connection(connection: &Connection) -> Result<Vec<SessionSummary>> {
    let exclude_subagents = threads_has_column(connection, "thread_source")?;
    let sql = if exclude_subagents {
        "SELECT id, rollout_path, created_at_ms, updated_at_ms, cwd, title, git_branch, model, preview \
         FROM threads WHERE archived = 0 AND rollout_path <> '' \
         AND COALESCE(thread_source, '') <> 'subagent' \
         ORDER BY updated_at_ms DESC LIMIT ?1"
    } else {
        "SELECT id, rollout_path, created_at_ms, updated_at_ms, cwd, title, git_branch, model, preview \
         FROM threads WHERE archived = 0 AND rollout_path <> '' \
         ORDER BY updated_at_ms DESC LIMIT ?1"
    };
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([MAX_SESSIONS_PER_PROVIDER as i64], |row| {
        let id: String = row.get(0)?;
        let locator: String = row.get(1)?;
        let title: String = row.get(5)?;
        let preview: String = row.get(8)?;
        Ok(SessionSummary {
            key: format!("codex:{id}"),
            provider: ProviderId::Codex,
            session_id: id,
            title: usable_title(&title, &preview, "未命名 Codex 会话"),
            workspace: non_empty(row.get::<_, String>(4)?),
            created_at_ms: row.get(2)?,
            updated_at_ms: row.get::<_, Option<i64>>(3)?.unwrap_or_default(),
            locator: locator.clone(),
            size_bytes: fs::metadata(&locator).ok().map(|meta| meta.len()),
            message_count: None,
            branch: row.get(6)?,
            model: row.get(7)?,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn scan_opencode() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let db = home.join(".local/share/opencode/opencode.db");
    if !db.exists() {
        return Ok(Vec::new());
    }
    let connection = open_read_only(&db)?;
    let mut statement = connection.prepare(
        "SELECT s.id, s.title, s.directory, s.time_created, s.time_updated, s.model, \
         (SELECT COUNT(*) FROM message m WHERE m.session_id = s.id) \
         FROM session s WHERE s.parent_id IS NULL AND s.time_archived IS NULL \
         ORDER BY s.time_updated DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([MAX_SESSIONS_PER_PROVIDER as i64], |row| {
        let id: String = row.get(0)?;
        let title: String = row.get(1)?;
        Ok(SessionSummary {
            key: format!("opencode:{id}"),
            provider: ProviderId::Opencode,
            session_id: id.clone(),
            title: usable_title(&title, "", "未命名 OpenCode 会话"),
            workspace: non_empty(row.get::<_, String>(2)?),
            created_at_ms: Some(row.get(3)?),
            updated_at_ms: row.get(4)?,
            locator: id,
            size_bytes: None,
            message_count: row.get::<_, Option<i64>>(6)?.map(|count| count as u64),
            branch: None,
            model: row.get(5)?,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn scan_claude() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let root = home.join(".claude/projects");
    let paths = recent_files(&root, "jsonl", 3, |path| {
        !path
            .components()
            .any(|component| component.as_os_str() == "subagents")
    });
    Ok(paths
        .into_iter()
        .filter_map(|path| parse_jsonl_summary(&path, ProviderId::Claude).ok())
        .collect())
}

fn scan_pi() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let root = home.join(".pi/agent/sessions");
    let paths = recent_files(&root, "jsonl", 4, |_| true);
    Ok(paths
        .into_iter()
        .filter_map(|path| parse_jsonl_summary(&path, ProviderId::Pi).ok())
        .collect())
}

#[derive(Deserialize)]
struct KiroMetadata {
    session_id: String,
    cwd: Option<String>,
    created_at: Option<String>,
    updated_at: Option<String>,
    title: Option<String>,
}

fn scan_kiro() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let root = home.join(".kiro/sessions/cli");
    let paths = recent_files(&root, "json", 1, |_| true);
    Ok(paths
        .into_iter()
        .filter_map(|path| {
            if fs::metadata(&path).ok()?.len() > MAX_PROVIDER_METADATA_BYTES {
                return None;
            }
            let metadata: KiroMetadata = serde_json::from_reader(File::open(&path).ok()?).ok()?;
            let updated = metadata
                .updated_at
                .as_deref()
                .and_then(parse_timestamp_ms)
                .unwrap_or_else(|| file_mtime_ms(&path));
            let created = metadata.created_at.as_deref().and_then(parse_timestamp_ms);
            let jsonl = path.with_extension("jsonl");
            if !jsonl.is_file() {
                return None;
            }
            Some(SessionSummary {
                key: format!("kiro:{}", metadata.session_id),
                provider: ProviderId::Kiro,
                session_id: metadata.session_id,
                title: usable_title(
                    metadata.title.as_deref().unwrap_or(""),
                    "",
                    "未命名 Kiro 会话",
                ),
                workspace: metadata.cwd.and_then(non_empty),
                created_at_ms: created,
                updated_at_ms: updated,
                locator: jsonl.to_string_lossy().into_owned(),
                size_bytes: fs::metadata(jsonl).ok().map(|meta| meta.len()),
                message_count: None,
                branch: None,
                model: None,
            })
        })
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorMetadata {
    created_at_ms: Option<i64>,
    updated_at_ms: Option<i64>,
    cwd: Option<String>,
    title: Option<String>,
    has_conversation: Option<bool>,
    is_subagent: Option<bool>,
}

fn scan_cursor() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let root = home.join(".cursor/chats");
    let paths = recent_named_files(&root, "meta.json", 4);
    Ok(paths
        .into_iter()
        .filter_map(|path| {
            if fs::metadata(&path).ok()?.len() > MAX_PROVIDER_METADATA_BYTES {
                return None;
            }
            let metadata: CursorMetadata = serde_json::from_reader(File::open(&path).ok()?).ok()?;
            if !metadata.has_conversation.unwrap_or(false)
                || metadata.is_subagent.unwrap_or(false)
                || metadata
                    .cwd
                    .as_deref()
                    .is_none_or(|cwd| cwd.trim().is_empty())
            {
                return None;
            }
            let session_dir = path.parent()?.to_path_buf();
            let id = session_dir.file_name()?.to_string_lossy().into_owned();
            let prompt_history = session_dir.join("prompt_history.json");
            Some(SessionSummary {
                key: format!("cursor:{id}"),
                provider: ProviderId::Cursor,
                session_id: id,
                title: usable_title(
                    metadata.title.as_deref().unwrap_or(""),
                    "",
                    "未命名 Cursor 会话",
                ),
                workspace: metadata.cwd.and_then(non_empty),
                created_at_ms: metadata.created_at_ms,
                updated_at_ms: metadata
                    .updated_at_ms
                    .unwrap_or_else(|| file_mtime_ms(&path)),
                locator: session_dir.to_string_lossy().into_owned(),
                size_bytes: fs::metadata(prompt_history).ok().map(|meta| meta.len()),
                message_count: None,
                branch: None,
                model: None,
            })
        })
        .collect())
}

/// Discover Devin CLI sessions from its local SQLite database.
/// The schema is not officially documented; we read defensively and fall back
/// to an empty list on any error rather than crashing the scan.
fn scan_devin() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let db = home.join(".local/share/devin/sessions.db");
    if !db.exists() {
        return Ok(Vec::new());
    }
    let connection = open_read_only(&db)?;
    let mut stmt = match connection.prepare(
        "SELECT id, COALESCE(working_directory, ''), COALESCE(title, ''), \
         COALESCE(last_activity_at, 0) \
         FROM sessions ORDER BY last_activity_at DESC LIMIT ?1",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Ok(Vec::new()),
    };
    let rows = stmt.query_map([MAX_SESSIONS_PER_PROVIDER as i64], |row| {
        let id: String = row.get(0)?;
        let workspace: String = row.get(1)?;
        let title: String = row.get(2)?;
        let updated: i64 = row.get(3)?;
        Ok(SessionSummary {
            key: format!("devin:{id}"),
            provider: ProviderId::Devin,
            session_id: id.clone(),
            title: usable_title(&title, "", "未命名 Devin 会话"),
            workspace: non_empty(workspace),
            created_at_ms: None,
            updated_at_ms: updated,
            locator: id,
            size_bytes: None,
            message_count: None,
            branch: None,
            model: None,
        })
    });
    match rows {
        Ok(mapped) => Ok(mapped.filter_map(Result::ok).collect()),
        Err(_) => Ok(Vec::new()),
    }
}

/// Discover AGY (Antigravity CLI) sessions from its local summary database.
/// The full conversation store is partly cloud-backed; we only read the local
/// summary index for the session list.
fn scan_agy() -> Result<Vec<SessionSummary>> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    let db = home.join(".gemini/antigravity-cli/conversation_summaries.db");
    if !db.exists() {
        return Ok(Vec::new());
    }
    let connection = open_read_only(&db)?;
    let mut stmt = match connection.prepare(
        "SELECT id, COALESCE(title, ''), COALESCE(cwd, ''), \
         COALESCE(updated_at, 0) \
         FROM conversation_summaries ORDER BY updated_at DESC LIMIT ?1",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Ok(Vec::new()),
    };
    let rows = stmt.query_map([MAX_SESSIONS_PER_PROVIDER as i64], |row| {
        let id: String = row.get(0)?;
        let title: String = row.get(1)?;
        let workspace: String = row.get(2)?;
        let updated: i64 = row.get(3)?;
        Ok(SessionSummary {
            key: format!("agy:{id}"),
            provider: ProviderId::Agy,
            session_id: id.clone(),
            title: usable_title(&title, "", "未命名 AGY 会话"),
            workspace: non_empty(workspace),
            created_at_ms: None,
            updated_at_ms: updated,
            locator: id,
            size_bytes: None,
            message_count: None,
            branch: None,
            model: None,
        })
    });
    match rows {
        Ok(mapped) => Ok(mapped.filter_map(Result::ok).collect()),
        Err(_) => Ok(Vec::new()),
    }
}

fn parse_jsonl_summary(path: &Path, provider: ProviderId) -> Result<SessionSummary> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    let mut reader = BufReader::new(file);
    let mut session_id = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut workspace = None;
    let mut title = None;
    let mut created_at = None;
    let mut model = None;
    let mut branch = None;

    for _ in 0..MAX_METADATA_LINES {
        let Some(line) = next_bounded_line(&mut reader, MAX_METADATA_LINE_BYTES)? else {
            break;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if created_at.is_none() {
            created_at = value
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(parse_timestamp_ms);
        }
        match provider {
            ProviderId::Claude => {
                session_id = value
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or(&session_id)
                    .to_string();
                workspace = workspace.or_else(|| string_field(&value, "cwd"));
                branch = branch.or_else(|| string_field(&value, "gitBranch"));
                if value.get("type").and_then(Value::as_str) == Some("ai-title") {
                    title = string_field(&value, "title")
                        .or_else(|| string_field(&value, "text"))
                        .or_else(|| string_field(&value, "message"));
                }
                if title.is_none() && value.get("type").and_then(Value::as_str) == Some("user") {
                    title = value
                        .get("message")
                        .and_then(|message| message.get("content"))
                        .and_then(extract_text);
                }
            }
            ProviderId::Pi => {
                if value.get("type").and_then(Value::as_str) == Some("session") {
                    session_id = string_field(&value, "id").unwrap_or(session_id);
                    workspace = string_field(&value, "cwd");
                }
                if value.get("type").and_then(Value::as_str) == Some("model_change") {
                    model = string_field(&value, "modelId");
                }
                if title.is_none()
                    && value.get("type").and_then(Value::as_str) == Some("message")
                    && value.pointer("/message/role").and_then(Value::as_str) == Some("user")
                {
                    title = value.pointer("/message/content").and_then(extract_text);
                }
            }
            _ => {}
        }
        if title.is_some() && workspace.is_some() && created_at.is_some() {
            break;
        }
    }

    let fallback = format!("未命名 {} 会话", provider.display_name());
    Ok(SessionSummary {
        key: format!("{}:{session_id}", provider.as_str()),
        provider,
        session_id,
        title: usable_title(title.as_deref().unwrap_or(""), "", &fallback),
        workspace,
        created_at_ms: created_at,
        updated_at_ms: system_time_ms(metadata.modified().ok()).unwrap_or_default(),
        locator: path.to_string_lossy().into_owned(),
        size_bytes: Some(metadata.len()),
        message_count: None,
        branch,
        model,
    })
}

fn next_bounded_line<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::with_capacity(8 * 1024);
    let mut oversized = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if line.is_empty() && !oversized {
                Ok(None)
            } else if oversized {
                Ok(Some(Vec::new()))
            } else {
                Ok(Some(line))
            };
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(available.len(), |position| position + 1);
        if !oversized {
            if line.len().saturating_add(take) <= limit {
                line.extend_from_slice(&available[..take]);
            } else {
                line.clear();
                oversized = true;
            }
        }
        reader.consume(take);
        if newline.is_some() {
            while line
                .last()
                .is_some_and(|byte| matches!(*byte, b'\n' | b'\r'))
            {
                line.pop();
            }
            return Ok(Some(line));
        }
    }
}

fn extract_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => non_empty(text.clone()),
        Value::Array(items) => {
            let joined = items
                .iter()
                .filter_map(|item| {
                    let kind = item
                        .get("type")
                        .or_else(|| item.get("kind"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(kind.as_str(), "text" | "input_text" | "output_text") {
                        item.get("text")
                            .or_else(|| item.get("data"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            non_empty(joined)
        }
        _ => None,
    }
}

fn recent_files<F>(root: &Path, extension: &str, max_depth: usize, include: F) -> Vec<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    recent_matching_files(root, max_depth, |path| {
        path.extension().and_then(|value| value.to_str()) == Some(extension) && include(path)
    })
}

fn recent_named_files(root: &Path, name: &str, max_depth: usize) -> Vec<PathBuf> {
    recent_matching_files(root, max_depth, |path| {
        path.file_name().and_then(|value| value.to_str()) == Some(name)
    })
}

fn recent_matching_files<F>(root: &Path, max_depth: usize, include: F) -> Vec<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    if !root.exists() {
        return Vec::new();
    }
    let mut paths = WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && include(entry.path()))
        .map(|entry| entry.into_path())
        .collect::<Vec<_>>();
    paths.sort_by_key(|path| Reverse(file_mtime_ms(path)));
    paths.truncate(MAX_SESSIONS_PER_PROVIDER);
    paths
}

fn open_read_only(path: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("无法只读打开 {}", path.display()))?;
    connection.busy_timeout(Duration::from_millis(350))?;
    Ok(connection)
}

pub fn open_opencode_db() -> Result<Connection> {
    let home = dirs::home_dir().context("无法定位用户目录")?;
    open_read_only(&home.join(".local/share/opencode/opencode.db"))
}

fn usable_title(primary: &str, preview: &str, fallback: &str) -> String {
    let candidate = if primary.trim().is_empty() {
        preview
    } else {
        primary
    };
    let compact = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return fallback.to_string();
    }
    compact.chars().take(88).collect()
}

fn non_empty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

fn string_field(value: &Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .and_then(non_empty)
}

fn parse_timestamp_ms(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|timestamp| timestamp.timestamp_millis())
}

fn file_mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|metadata| system_time_ms(metadata.modified().ok()))
        .unwrap_or_default()
}

fn system_time_ms(time: Option<SystemTime>) -> Option<i64> {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
}

fn now_ms() -> i64 {
    system_time_ms(Some(SystemTime::now())).unwrap_or_default()
}

fn home_path(home: &Option<PathBuf>, relative: &str) -> Option<PathBuf> {
    home.as_ref().map(|home| home.join(relative))
}

fn first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|path| path.exists()).cloned()
}

fn concise_error(error: &anyhow::Error) -> String {
    error
        .chain()
        .next()
        .map(ToString::to_string)
        .unwrap_or_else(|| "读取失败".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn codex_scan_keeps_unarchived_sessions_when_has_user_event_is_zero() {
        let temporary = TempDir::new().unwrap();
        let database_path = temporary.path().join("state_5.sqlite");
        let rollout_path = temporary.path().join("rollout.jsonl");
        fs::write(&rollout_path, b"fixture").unwrap();

        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE threads (
                    id TEXT PRIMARY KEY,
                    rollout_path TEXT NOT NULL,
                    created_at_ms INTEGER,
                    updated_at_ms INTEGER,
                    cwd TEXT NOT NULL,
                    title TEXT NOT NULL,
                    git_branch TEXT,
                    model TEXT,
                    preview TEXT NOT NULL,
                    archived INTEGER NOT NULL,
                    has_user_event INTEGER NOT NULL
                );",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO threads VALUES (?1, ?2, 1000, 2000, ?3, ?4, NULL, NULL, '', 0, 0)",
                (
                    "fixture-current-schema",
                    rollout_path.to_string_lossy().as_ref(),
                    "/fixture/workspace",
                    "Fixture Codex session",
                ),
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO threads VALUES ('fixture-archived', ?1, 1000, 3000, '/fixture/workspace', 'Archived', NULL, NULL, '', 1, 1)",
                [rollout_path.to_string_lossy().as_ref()],
            )
            .unwrap();
        drop(connection);

        let connection = open_read_only(&database_path).unwrap();
        let sessions = scan_codex_connection(&connection).unwrap();

        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, "fixture-current-schema");
        assert_eq!(sessions[0].updated_at_ms, 2000);
        assert_eq!(sessions[0].size_bytes, Some(7));
    }


    #[test]
    fn codex_scan_excludes_subagent_threads_when_thread_source_exists() {
        let temporary = TempDir::new().unwrap();
        let database_path = temporary.path().join("state_5.sqlite");
        let rollout_path = temporary.path().join("rollout.jsonl");
        fs::write(&rollout_path, b"fixture").unwrap();

        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE threads (
                    id TEXT PRIMARY KEY,
                    rollout_path TEXT NOT NULL,
                    created_at_ms INTEGER,
                    updated_at_ms INTEGER,
                    cwd TEXT NOT NULL,
                    title TEXT NOT NULL,
                    git_branch TEXT,
                    model TEXT,
                    preview TEXT NOT NULL,
                    archived INTEGER NOT NULL,
                    has_user_event INTEGER NOT NULL,
                    thread_source TEXT
                );",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO threads VALUES (?1, ?2, 1000, 2000, ?3, ?4, NULL, NULL, '', 0, 1, 'user')",
                (
                    "fixture-user",
                    rollout_path.to_string_lossy().as_ref(),
                    "/fixture/workspace",
                    "Shared Codex title",
                ),
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO threads VALUES (?1, ?2, 1000, 2500, ?3, ?4, NULL, NULL, '', 0, 1, 'subagent')",
                (
                    "fixture-subagent",
                    rollout_path.to_string_lossy().as_ref(),
                    "/fixture/workspace",
                    "Shared Codex title",
                ),
            )
            .unwrap();
        drop(connection);

        let connection = open_read_only(&database_path).unwrap();
        let sessions = scan_codex_connection(&connection).unwrap();

        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, "fixture-user");
    }

    #[test]
    fn title_is_compact_and_bounded() {
        let title = usable_title("  hello\n fixture   world  ", "", "fallback");
        assert_eq!(title, "hello fixture world");
        assert!(
            usable_title(&"x".repeat(120), "", "fallback")
                .chars()
                .count()
                <= 88
        );
    }

    #[test]
    fn bounded_metadata_reader_recovers_after_an_oversized_line() {
        let input = format!("{}\nhello fixture\n", "x".repeat(48));
        let mut reader = BufReader::new(input.as_bytes());
        assert_eq!(
            next_bounded_line(&mut reader, 16).unwrap(),
            Some(Vec::new())
        );
        assert_eq!(
            next_bounded_line(&mut reader, 16).unwrap(),
            Some(b"hello fixture".to_vec())
        );
    }
}
