//! Process runtime: spawns an agent CLI subprocess, reads its stdout
//! line-by-line, parses each line via the adapter, and emits normalized events
//! to the frontend through the Tauri event channel.
//!
//! Cancellation is handled by killing the child process. One run = one child.

use crate::adapters::{self, AdapterRequest, AgentAdapter, Invocation};
use crate::models::{NormalizedEvent, ProviderId};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

/// Event name pattern: `agent_event:<run_id>`.
const EVENT_PREFIX: &str = "agent_event:";

/// Holds the active child processes so we can cancel them by run id.
#[derive(Default)]
pub struct RunRegistry {
    children: Arc<Mutex<HashMap<String, Child>>>,
}

impl RunRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Kill the child for `run_id`, if any. Returns true if a process was
    /// cancelled.
    pub fn cancel(&self, run_id: &str) -> bool {
        let mut children = self.children.lock().expect("run registry poisoned");
        if let Some(mut child) = children.remove(run_id) {
            let _ = child.kill();
            let _ = child.wait();
            true
        } else {
            false
        }
    }
}

/// Payload emitted to the frontend for each normalized event.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct EventPayload {
    run_id: String,
    event: NormalizedEvent,
}

/// Start a run: resolve the adapter + executable, spawn the child, and read
/// stdout on a background thread, emitting events as they arrive.
///
/// Returns immediately after spawning. The caller gets events via the
/// `agent_event:<run_id>` Tauri event.
pub fn start_run(
    app: AppHandle,
    registry: Arc<RunRegistry>,
    run_id: String,
    provider: ProviderId,
    request: AdapterRequest,
) -> Result<(), String> {
    let adapter = adapters::for_provider(provider)
        .ok_or_else(|| format!("{} 暂不支持聊天，仅可查看历史会话", provider.display_name()))?;
    let executable = crate::discovery::resolve_executable(provider.binary())
        .ok_or_else(|| format!("未找到 {} 可执行程序", provider.display_name()))?;

    let invocation = adapter.invocation(request, &executable);
    let child = spawn(&invocation).map_err(|e| format!("无法启动 {}: {}", provider.display_name(), e))?;

    registry
        .children
        .lock()
        .expect("run registry poisoned")
        .insert(run_id.clone(), child);

    let app_clone = app.clone();
    let run_id_clone = run_id.clone();
    let registry_clone = registry.clone();
    let adapter: Box<dyn AgentAdapter> = adapter;
    let adapter: Arc<dyn AgentAdapter> = adapter.into();

    tauri::async_runtime::spawn_blocking(move || {
        read_and_emit(app_clone, registry_clone, run_id_clone, adapter);
    });

    Ok(())
}

fn spawn(invocation: &Invocation) -> anyhow::Result<Child> {
    Command::new(&invocation.executable)
        .args(&invocation.args)
        .current_dir(&invocation.working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(anyhow::Error::from)
}

fn read_and_emit(
    app: AppHandle,
    registry: Arc<RunRegistry>,
    run_id: String,
    adapter: Arc<dyn AgentAdapter>,
) {
    // Take the child out of the registry so we own it for reading.
    let child = {
        let mut children = registry.children.lock().expect("run registry poisoned");
        children.remove(&run_id)
    };
    let Some(mut child) = child else {
        // Already cancelled before we could read.
        return;
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Read stderr on a separate thread for diagnostics (not surfaced to UI
    // directly, but logged).
    if let Some(stderr) = stderr {
        let run_id_for_err = run_id.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().flatten() {
                eprintln!("[{}:stderr] {}", run_id_for_err, line);
            }
        });
    }

    let event_name = format!("{EVENT_PREFIX}{run_id}");

    if let Some(stdout) = stdout {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(text) => {
                    for event in adapter.parse_line(&text) {
                        let _ = app.emit(
                            &event_name,
                            EventPayload {
                                run_id: run_id.clone(),
                                event,
                            },
                        );
                    }
                }
                Err(error) => {
                    let _ = app.emit(
                        &event_name,
                        EventPayload {
                            run_id: run_id.clone(),
                            event: NormalizedEvent::Error {
                                message: format!("读取输出失败：{error}"),
                                recoverable: false,
                            },
                        },
                    );
                    break;
                }
            }
        }
    }

    // Wait for the process to exit and emit a final status.
    let status = child.wait();
    let exit_ok = status.as_ref().is_ok_and(|s| s.success());
    let _ = app.emit(
        &event_name,
        EventPayload {
            run_id: run_id.clone(),
            event: NormalizedEvent::TurnCompleted,
        },
    );
    if !exit_ok {
        let code = status.as_ref().ok().and_then(|s| s.code());
        let _ = app.emit(
            &event_name,
            EventPayload {
                run_id: run_id.clone(),
                event: NormalizedEvent::Error {
                    message: format!(
                        "进程退出{}",
                        code.map(|c| format!("，状态码 {c}")).unwrap_or_default()
                    ),
                    recoverable: false,
                },
            },
        );
    }
}

/// Resolve whether an agent is chat-capable (has an adapter) vs. read-only.
pub fn is_chat_supported(provider: ProviderId) -> bool {
    adapters::for_provider(provider).is_some()
}
