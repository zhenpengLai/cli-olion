//! CLI 会话管理 Tauri Commands
//!
//! 通过 Tauri IPC 暴露给前端 React 的 CLI 管理功能。

use crate::CliState;
use tauri::AppHandle;

/// 创建新的 CLI 会话
#[tauri::command]
pub async fn create_session(
    state: tauri::State<'_, CliState>,
    cli_type: String,
    working_dir: String,
    cols: u16,
    rows: u16,
    extra_args: Option<Vec<String>>,
) -> Result<String, String> {
    let manager = &state.manager;

    let work_dir = if working_dir.is_empty() {
        None
    } else {
        Some(std::path::Path::new(&working_dir))
    };

    manager
        .create_with_args(&cli_type, work_dir, cols, rows, extra_args.unwrap_or_default())
        .await
        .map_err(|e| format!("创建会话失败: {}", e))
}

/// 向指定会话发送输入
#[tauri::command]
pub async fn send_input(
    state: tauri::State<'_, CliState>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    let manager = &state.manager;
    manager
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
    let manager = &state.manager;
    manager
        .kill(&session_id)
        .await
        .map_err(|e| format!("终止会话失败: {}", e))
}

/// 列出所有活跃会话
#[tauri::command]
pub async fn list_sessions(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::SessionInfo>, String> {
    let manager = &state.manager;
    Ok(manager.list().await)
}

/// 获取所有可用 CLI 配置
#[tauri::command]
pub async fn get_cli_configs(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::CliConfig>, String> {
    let manager = &state.manager;
    Ok(manager.get_cli_configs().await)
}

/// 调整终端尺寸
#[tauri::command]
pub async fn resize_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let manager = &state.manager;
    manager
        .resize(&session_id, cols, rows)
        .await
        .map_err(|e| format!("调整终端尺寸失败: {}", e))
}

/// 读取会话的实时输出（通过 Tauri event 推送）
///
/// 该函数注册一个后台任务将 PTY 输出转发到 Tauri event，
/// 前端可以通过 `listen('session-output-{session_id}', ...)` 接收。
#[tauri::command]
pub async fn subscribe_session_output(
    _app: AppHandle,
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    let manager = &state.manager;

    // 验证会话存在
    manager
        .get(&session_id)
        .await
        .ok_or_else(|| format!("会话不存在: {}", session_id))?;

    // Phase 3: 实现输出转发到 Tauri events
    // 当前命令仅验证会话存在，前端通过轮询 list_sessions 获取状态

    Ok(())
}
