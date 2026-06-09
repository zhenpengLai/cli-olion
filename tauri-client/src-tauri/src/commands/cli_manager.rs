//! CLI 会话管理 Tauri Commands
//!
//! 通过 Tauri IPC 暴露给前端 React 的 CLI 管理功能。

use crate::CliState;
use tauri::{AppHandle, Emitter};

/// 创建新的 CLI 会话，启动后台任务将 PTY 输出推送到前端
#[tauri::command]
pub async fn create_session(
    app: AppHandle,
    state: tauri::State<'_, CliState>,
    cli_type: String,
    working_dir: String,
    cols: u16,
    rows: u16,
    extra_args: Option<Vec<String>>,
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

    // 启动后台任务：将 PTY 输出转发到 Tauri event
    let event_name = format!("session-output-{}", session_id);
    let sid = session_id.clone();
    tokio::spawn(async move {
        while let Some(text) = output_rx.recv().await {
            let _ = app.emit(&event_name, &text);
        }
        // 进程退出
        let _ = app.emit(&format!("session-exit-{}", sid), &"");
    });

    Ok(session_id)
}

/// 向指定会话发送输入
#[tauri::command]
pub async fn send_input(
    state: tauri::State<'_, CliState>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    state
        .manager
        .send_input(&session_id, &data)
        .await
        .map_err(|e| format!("发送输入失败: {}", e))
}

/// 终止指定会话
#[tauri::command]
pub async fn kill_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    state
        .manager
        .kill(&session_id)
        .await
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
    state
        .manager
        .resize(&session_id, cols, rows)
        .await
        .map_err(|e| format!("调整终端尺寸失败: {}", e))
}
