use serde::Serialize;
use std::collections::{HashMap, HashSet};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

use crate::CliState;

#[derive(Debug, Serialize)]
pub struct SessionResourceStat {
    pub id: String,
    pub name: String,
    pub cli_type: String,
    pub pid: u32,
    pub memory_bytes: u64,
    pub output_buffer_bytes: usize,
}

#[derive(Debug, Serialize)]
pub struct ResourceStats {
    pub app_pid: u32,
    pub app_memory_bytes: u64,
    pub webview_memory_bytes: u64,
    pub process_memory_bytes: u64,
    pub sessions_memory_bytes: u64,
    pub sessions: Vec<SessionResourceStat>,
}

#[tauri::command]
pub async fn get_resource_stats(
    state: tauri::State<'_, CliState>,
) -> Result<ResourceStats, String> {
    let app_pid = std::process::id();
    let sessions = state.manager.resource_sessions().await;
    let mut pids = Vec::with_capacity(sessions.len() + 1);
    pids.push(app_pid);
    pids.extend(sessions.iter().filter_map(|session| {
        if session.pid > 0 {
            Some(session.pid)
        } else {
            None
        }
    }));

    let memory_snapshot =
        tokio::task::spawn_blocking(move || process_memory_snapshot(&pids, app_pid))
            .await
            .unwrap_or_default();
    let app_memory_bytes = memory_snapshot
        .by_pid
        .get(&app_pid)
        .copied()
        .unwrap_or_default();
    let session_stats = sessions
        .into_iter()
        .map(|session| SessionResourceStat {
            memory_bytes: memory_snapshot
                .by_pid
                .get(&session.pid)
                .copied()
                .unwrap_or_default(),
            id: session.id,
            name: session.name,
            cli_type: session.cli_type,
            pid: session.pid,
            output_buffer_bytes: session.output_buffer_bytes,
        })
        .collect::<Vec<_>>();
    let sessions_memory_bytes = session_stats
        .iter()
        .map(|session| session.memory_bytes + session.output_buffer_bytes as u64)
        .sum();

    Ok(ResourceStats {
        app_pid,
        app_memory_bytes,
        webview_memory_bytes: app_memory_bytes + memory_snapshot.webview_children_bytes,
        process_memory_bytes: app_memory_bytes
            + memory_snapshot.webview_children_bytes
            + sessions_memory_bytes,
        sessions_memory_bytes,
        sessions: session_stats,
    })
}

#[derive(Default)]
struct MemorySnapshot {
    by_pid: HashMap<u32, u64>,
    webview_children_bytes: u64,
}

fn process_memory_snapshot(pids: &[u32], app_pid: u32) -> MemorySnapshot {
    let process_kind = ProcessRefreshKind::new().with_memory();
    let refresh_kind = RefreshKind::new().with_processes(process_kind);
    let mut system = System::new_with_specifics(refresh_kind);
    system.refresh_processes();

    let requested = pids.iter().copied().collect::<HashSet<_>>();
    let mut snapshot = MemorySnapshot::default();

    for (pid, process) in system.processes() {
        let pid_u32 = pid.as_u32();
        if requested.contains(&pid_u32) {
            snapshot.by_pid.insert(pid_u32, process.memory());
        }

        let is_app_child = process
            .parent()
            .map(Pid::as_u32)
            .is_some_and(|parent| parent == app_pid);
        let name = process.name().to_ascii_lowercase();
        if is_app_child && name.contains("webview") {
            snapshot.webview_children_bytes += process.memory();
        }
    }

    snapshot
}
