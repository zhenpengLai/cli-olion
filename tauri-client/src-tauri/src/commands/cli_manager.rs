//! CLI 会话管理 Tauri Commands

use crate::CliState;
use tauri::ipc::Channel;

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

/// 连接到已有会话的输出 (Terminal 页面调用)
/// Channel 必须是最后一个参数
#[tauri::command]
pub async fn connect_output(
    state: tauri::State<'_, CliState>,
    session_id: String,
    on_output: Channel<String>,
) -> Result<(), String> {
    let mut rx = state
        .manager
        .subscribe_output(&session_id)
        .await
        .map_err(|e| format!("无法连接会话: {}", e))?;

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
