//! CLI 会话管理 Tauri Commands

use crate::CliState;

/// 读取会话输出 (polling 方式，前端每 80ms 调用)
#[tauri::command]
pub async fn read_output(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<Vec<u8>, String> {
    state.manager.read_output(&session_id).await
        .map_err(|e| format!("读取输出失败: {}", e))
}

/// 调试: 获取会话缓冲区大小
#[tauri::command]
pub async fn debug_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<String, String> {
    let buf_size = state.manager.debug_buffer_size(&session_id).await
        .map_err(|e| format!("调试失败: {}", e))?;
    let info = state.manager.get(&session_id).await;
    Ok(format!("buf={}bytes status={:?}", buf_size, info.map(|i| i.status)))
}

/// 创建会话，返回 session_id
#[tauri::command]
pub async fn create_session(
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

    let (session_id, _output_rx) = state
        .manager
        .create_with_args(&cli_type, work_dir, cols, rows, extra_args.unwrap_or_default())
        .await
        .map_err(|e| format!("创建会话失败: {}", e))?;

    Ok(session_id)
}

#[tauri::command]
pub async fn send_input(
    state: tauri::State<'_, CliState>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    state.manager.send_input(&session_id, &data).await
        .map_err(|e| format!("发送输入失败: {}", e))
}

#[tauri::command]
pub async fn kill_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    state.manager.kill(&session_id).await
        .map_err(|e| format!("终止会话失败: {}", e))
}

#[tauri::command]
pub async fn list_sessions(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::SessionInfo>, String> {
    Ok(state.manager.list().await)
}

#[tauri::command]
pub async fn get_cli_configs(
    state: tauri::State<'_, CliState>,
) -> Result<Vec<crate::cli::session::CliConfig>, String> {
    Ok(state.manager.get_cli_configs().await)
}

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
