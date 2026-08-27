//! Baton conversation metadata store.
//!
//! A small SQLite database in the app data directory holds Baton's own
//! conversation metadata (id, agent, native session id, title, working
//! directory, status). The actual transcripts live in each agent's native
//! session store; Baton only keeps this pointer + UI state.

use crate::models::{BatonConversation, ConversationOrigin, ConversationStatus, ProviderId};
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const SCHEMA: &str = "\
CREATE TABLE IF NOT EXISTS conversations (\
    id TEXT PRIMARY KEY,\
    agent TEXT NOT NULL,\
    native_session_id TEXT,\
    title TEXT NOT NULL,\
    working_directory TEXT NOT NULL,\
    created_at_ms INTEGER NOT NULL,\
    updated_at_ms INTEGER NOT NULL,\
    status TEXT NOT NULL,\
    origin TEXT NOT NULL,\
    source_key TEXT\
);\
CREATE INDEX IF NOT EXISTS idx_conversations_updated \
    ON conversations(updated_at_ms DESC);\
";

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("无法创建会话存储目录")?;
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .context("无法打开会话存储")?;
        conn.execute_batch(SCHEMA).context("无法初始化会话存储")?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn insert(&self, conversation: &BatonConversation) -> Result<()> {
        let conn = self.conn.lock().expect("store poisoned");
        conn.execute(
            "INSERT OR REPLACE INTO conversations \
             (id, agent, native_session_id, title, working_directory, \
              created_at_ms, updated_at_ms, status, origin, source_key) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                conversation.id,
                conversation.agent.as_str(),
                conversation.native_session_id,
                conversation.title,
                conversation.working_directory,
                conversation.created_at_ms,
                conversation.updated_at_ms,
                status_str(conversation.status),
                origin_str(conversation.origin),
                conversation.source_key,
            ],
        )?;
        Ok(())
    }

    pub fn update_native_session(
        &self,
        id: &str,
        native_session_id: &str,
        title: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().expect("store poisoned");
        let now = now_ms();
        if let Some(title) = title {
            conn.execute(
                "UPDATE conversations SET native_session_id = ?1, title = ?2, updated_at_ms = ?3 WHERE id = ?4",
                params![native_session_id, title, now, id],
            )?;
        } else {
            conn.execute(
                "UPDATE conversations SET native_session_id = ?1, updated_at_ms = ?2 WHERE id = ?3",
                params![native_session_id, now, id],
            )?;
        }
        Ok(())
    }

    pub fn update_status(&self, id: &str, status: ConversationStatus) -> Result<()> {
        let conn = self.conn.lock().expect("store poisoned");
        conn.execute(
            "UPDATE conversations SET status = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![status_str(status), now_ms(), id],
        )?;
        Ok(())
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let conn = self.conn.lock().expect("store poisoned");
        conn.execute(
            "UPDATE conversations SET title = ?1, updated_at_ms = ?2 WHERE id = ?3",
            params![title, now_ms(), id],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("store poisoned");
        conn.execute("DELETE FROM conversations WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Option<BatonConversation>> {
        let conn = self.conn.lock().expect("store poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, agent, native_session_id, title, working_directory, \
                    created_at_ms, updated_at_ms, status, origin, source_key \
             FROM conversations WHERE id = ?1",
        )?;
        let row = stmt
            .query_row(params![id], row_to_conversation)
            .ok();
        Ok(row)
    }

    pub fn list(&self) -> Result<Vec<BatonConversation>> {
        let conn = self.conn.lock().expect("store poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, agent, native_session_id, title, working_directory, \
                    created_at_ms, updated_at_ms, status, origin, source_key \
             FROM conversations ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], row_to_conversation)?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }
}

/// Shared, thread-safe handle to the store. Cloning is cheap (Arc bump).
pub type SharedStore = Arc<Store>;

fn row_to_conversation(row: &rusqlite::Row) -> rusqlite::Result<BatonConversation> {
    let agent_str: String = row.get(1)?;
    let agent = parse_provider(&agent_str).unwrap_or(ProviderId::Codex);
    let status_str: String = row.get(7)?;
    let origin_str: String = row.get(8)?;
    Ok(BatonConversation {
        id: row.get(0)?,
        agent,
        native_session_id: row.get(2)?,
        title: row.get(3)?,
        working_directory: row.get(4)?,
        created_at_ms: row.get(5)?,
        updated_at_ms: row.get(6)?,
        status: parse_status(&status_str).unwrap_or(ConversationStatus::Idle),
        origin: parse_origin(&origin_str).unwrap_or(ConversationOrigin::BatonCreated),
        source_key: row.get(9)?,
    })
}

fn status_str(status: ConversationStatus) -> &'static str {
    match status {
        ConversationStatus::Idle => "idle",
        ConversationStatus::Running => "running",
        ConversationStatus::WaitingForUser => "waiting_for_user",
        ConversationStatus::Error => "error",
        ConversationStatus::Completed => "completed",
    }
}

fn parse_status(s: &str) -> Option<ConversationStatus> {
    match s {
        "idle" => Some(ConversationStatus::Idle),
        "running" => Some(ConversationStatus::Running),
        "waiting_for_user" => Some(ConversationStatus::WaitingForUser),
        "error" => Some(ConversationStatus::Error),
        "completed" => Some(ConversationStatus::Completed),
        _ => None,
    }
}

fn origin_str(origin: ConversationOrigin) -> &'static str {
    match origin {
        ConversationOrigin::BatonCreated => "baton_created",
        ConversationOrigin::Discovered => "discovered",
    }
}

fn parse_origin(s: &str) -> Option<ConversationOrigin> {
    match s {
        "baton_created" => Some(ConversationOrigin::BatonCreated),
        "discovered" => Some(ConversationOrigin::Discovered),
        _ => None,
    }
}

fn parse_provider(s: &str) -> Option<ProviderId> {
    match s {
        "codex" => Some(ProviderId::Codex),
        "claude" => Some(ProviderId::Claude),
        "pi" => Some(ProviderId::Pi),
        "opencode" => Some(ProviderId::Opencode),
        "kiro" => Some(ProviderId::Kiro),
        "cursor" => Some(ProviderId::Cursor),
        "devin" => Some(ProviderId::Devin),
        "agy" => Some(ProviderId::Agy),
        _ => None,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Generate a new Baton conversation id.
pub fn new_id() -> String {
    Uuid::new_v4().hyphenated().to_string()
}

/// Resolve the store path inside the app data directory.
pub fn store_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("baton.db")
}
