//! CLI 会话管理 Tauri Commands

use crate::CliState;
use tauri::{AppHandle, Emitter};
use tauri::ipc::Channel;

/// 创建会话，返回 session_id
#[tauri::command]
pub async fn create_session(
    _app: AppHandle,
    state: tauri::State<'_, CliState>,
    cli_type: String,
    working_dir: String,
    cols: u16,
    rows: u16,
    extra_args: Option<Vec<String>>,
    on_output: Channel<String>,
) -> Result<String, String> {
    let work_dir = if working_dir.is_empty() {
        None
    } else {
        Some(std::path::Path::new(&working_dir))
    };

    let (session_id, mut output_rx) = state
        .manager
        .create_with_args(&cli_type, work_dir, cols, rows, extra_args.unwrap_or_default())
        .await
        .map_err(|e| format!("创建会话失败: {}", e))?;

    // 后台转发 broadcast → Channel (Tauri IPC)
    let sid = session_id.clone();
    tokio::spawn(async move {
        loop {
            match output_rx.recv().await {
                Ok(text) => { let _ = on_output.send(text); }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("Session {} broadcast lagged by {} messages", sid, n);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
        let _ = _app.emit(&format!("session-exit-{}", sid), &"");
    });

    Ok(session_id)
}

/// 连接到已有会话的输出 (供 Terminal 页面使用)
#[tauri::command]
pub async fn connect_output(
    state: tauri::State<'_, CliState>,
    session_id: String,
    on_output: Channel<String>,
) -> Result<(), String> {
    // 获取该会话的输出订阅
    let mut rx = state
        .manager
        .subscribe_output(&session_id)
        .await
        .map_err(|e| format!("无法连接会话输出: {}", e))?;

    // 转发到 Channel
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(text) => { let _ = on_output.send(text); }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    Ok(())
}

/// 向指定会话发送输入
#[tauri::command]
pub async fn send_input(
    state: tauri::State<'_, CliState>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    state.manager.send_input(&session_id, &data).await
        .map_err(|e| format!("发送输入失败: {}", e))
}

/// 终止指定会话
#[tauri::command]
pub async fn kill_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    state.manager.kill(&session_id).await
        .map_err(|e| format!("终止会话失败: {}", e))
}

/// 列出所有活跃会话
#[tauri::command]
pub async fn list_sessions(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::SessionInfo>, String> {
    Ok(state.manager.list().await)
}

/// 获取所有可用 CLI 配置
#[tauri::command]
pub async fn get_cli_configs(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::CliConfig>, String> {
    Ok(state.manager.get_cli_configs().await)
}

/// 调整终端尺寸
#[tauri::command]
pub async fn resize_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state.manager.resize(&session_id, cols, rows).await
        .map_err(|e| format!("调整终端尺寸失败: {}", e))
}
