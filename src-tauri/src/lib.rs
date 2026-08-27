mod adapters;
mod discovery;
mod handoff;
mod models;
mod runtime;
mod store;
mod transcripts;

use models::{
    BatonConversation, ConversationHandle, ConversationOrigin, ConversationStatus,
    HandoffRequest, HandoffResult, LaunchResult, ProviderId, ScanResult, SendMessageRequest,
    StartRequest,
};
use runtime::RunRegistry;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use store::{SharedStore, Store};
use tauri::Manager;

fn handoff_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|path| path.join("handoffs"))
        .map_err(|error| error.to_string())
}

/// Managed app state: the conversation store + the live run registry.
pub struct AppState {
    pub store: SharedStore,
    pub runs: Arc<RunRegistry>,
}

fn app_state(app: &tauri::AppHandle) -> Result<tauri::State<'_, AppState>, String> {
    app.try_state::<AppState>()
        .ok_or_else(|| "应用状态未初始化".to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// Existing handoff commands (preserved)
// ─────────────────────────────────────────────────────────────────────────────

#[tauri::command]
async fn scan_sessions() -> Result<ScanResult, String> {
    tauri::async_runtime::spawn_blocking(discovery::scan_all)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn create_handoff(
    app: tauri::AppHandle,
    request: HandoffRequest,
) -> Result<HandoffResult, String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || handoff::create(request, &root))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn launch_handoff(
    app: tauri::AppHandle,
    launcher_path: String,
) -> Result<LaunchResult, String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        handoff::launch(Path::new(&launcher_path), &root).map(|_| LaunchResult {
            opened: true,
            message: "目标 Agent 已在终端中打开".to_string(),
        })
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn reveal_handoff(app: tauri::AppHandle, markdown_path: String) -> Result<(), String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || handoff::reveal(Path::new(&markdown_path), &root))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// Chat Hub commands
// ─────────────────────────────────────────────────────────────────────────────

/// List all Baton conversations (Baton-created + discovered pointers).
#[tauri::command]
async fn list_conversations(app: tauri::AppHandle) -> Result<Vec<BatonConversation>, String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.list())
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Start a new conversation: creates a Baton conversation record, spawns the
/// agent CLI, and streams events back on `agent_event:<run_id>`.
#[tauri::command]
async fn start_conversation(
    app: tauri::AppHandle,
    request: StartRequest,
) -> Result<ConversationHandle, String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    let runs = state.runs.clone();

    // Validate working directory.
    let cwd = PathBuf::from(&request.working_directory);
    if !cwd.is_dir() {
        return Err(format!("工作目录不存在：{}", request.working_directory));
    }

    // Create the Baton conversation record.
    let now = now_ms();
    let conversation_id = store::new_id();
    let run_id = store::new_id();
    let title = title_from_prompt(&request.prompt);
    let conversation = BatonConversation {
        id: conversation_id.clone(),
        agent: request.agent,
        native_session_id: request.native_session_id.clone(),
        title,
        working_directory: request.working_directory.clone(),
        created_at_ms: now,
        updated_at_ms: now,
        status: ConversationStatus::Running,
        origin: ConversationOrigin::BatonCreated,
        source_key: None,
    };
    store
        .insert(&conversation)
        .map_err(|e| format!("无法保存会话：{e}"))?;

    // Spawn the agent run.
    let adapter_request = adapters::AdapterRequest {
        prompt: request.prompt,
        working_directory: cwd,
        native_session_id: request.native_session_id,
    };
    runtime::start_run(app.clone(), runs, run_id.clone(), request.agent, adapter_request)?;

    Ok(ConversationHandle {
        conversation,
        run_id,
    })
}

/// Send a follow-up message to an existing conversation (resumes the native
/// session if we have one).
#[tauri::command]
async fn send_message(
    app: tauri::AppHandle,
    request: SendMessageRequest,
) -> Result<ConversationHandle, String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    let runs = state.runs.clone();

    let conversation = store
        .get(&request.conversation_id)
        .map_err(|e| format!("无法读取会话：{e}"))?
        .ok_or_else(|| "会话不存在".to_string())?;

    store
        .update_status(&conversation.id, ConversationStatus::Running)
        .map_err(|e| format!("无法更新会话状态：{e}"))?;

    let run_id = store::new_id();
    let adapter_request = adapters::AdapterRequest {
        prompt: request.prompt,
        working_directory: PathBuf::from(&conversation.working_directory),
        native_session_id: conversation.native_session_id.clone(),
    };

    runtime::start_run(
        app.clone(),
        runs,
        run_id.clone(),
        conversation.agent,
        adapter_request,
    )?;

    Ok(ConversationHandle {
        conversation,
        run_id,
    })
}

/// Cancel an in-flight run by killing the agent subprocess.
#[tauri::command]
async fn cancel_run(app: tauri::AppHandle, run_id: String) -> Result<bool, String> {
    let state = app_state(&app)?;
    let runs = state.runs.clone();
    let cancelled = tauri::async_runtime::spawn_blocking(move || runs.cancel(&run_id))
        .await
        .map_err(|error| error.to_string())?;
    Ok(cancelled)
}

/// Update a conversation's native session id (called by the frontend after
/// receiving a SessionCreated event so we can resume later).
#[tauri::command]
async fn update_native_session(
    app: tauri::AppHandle,
    conversation_id: String,
    native_session_id: String,
    title: Option<String>,
) -> Result<(), String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        store.update_native_session(&conversation_id, &native_session_id, title.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// Mark a conversation as idle/error (turn finished).
#[tauri::command]
async fn finish_run(
    app: tauri::AppHandle,
    conversation_id: String,
    status: String,
) -> Result<(), String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let parsed = match status.as_str() {
            "error" => ConversationStatus::Error,
            "waiting" => ConversationStatus::WaitingForUser,
            _ => ConversationStatus::Idle,
        };
        store.update_status(&conversation_id, parsed)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// Rename a conversation.
#[tauri::command]
async fn rename_conversation(
    app: tauri::AppHandle,
    conversation_id: String,
    title: String,
) -> Result<(), String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.rename(&conversation_id, &title))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Delete a conversation record (Baton metadata only; native sessions are
/// untouched).
#[tauri::command]
async fn delete_conversation(
    app: tauri::AppHandle,
    conversation_id: String,
) -> Result<(), String> {
    let state = app_state(&app)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.delete(&conversation_id))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Check which agents are chat-capable (have an adapter wired).
#[tauri::command]
async fn chat_supported_agents() -> Result<Vec<ProviderId>, String> {
    let all = [
        ProviderId::Codex,
        ProviderId::Claude,
        ProviderId::Opencode,
        ProviderId::Devin,
        ProviderId::Agy,
        ProviderId::Pi,
        ProviderId::Kiro,
        ProviderId::Cursor,
    ];
    Ok(all
        .into_iter()
        .filter(|p| runtime::is_chat_supported(*p))
        .collect())
}

fn title_from_prompt(prompt: &str) -> String {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return "新会话".to_string();
    }
    let compact: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(60).collect()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("无法定位应用数据目录");
            let db_path = store::store_path(&data_dir);
            let store = Store::open(&db_path).expect("无法打开会话存储");
            let runs = Arc::new(RunRegistry::new());
            app.manage(AppState {
                store: Arc::new(store),
                runs,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            scan_sessions,
            create_handoff,
            launch_handoff,
            reveal_handoff,
            list_conversations,
            start_conversation,
            send_message,
            cancel_run,
            update_native_session,
            finish_run,
            rename_conversation,
            delete_conversation,
            chat_supported_agents,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
