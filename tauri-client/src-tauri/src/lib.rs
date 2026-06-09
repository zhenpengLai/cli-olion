//! Tauri 被控端 — Rust 后端入口
//!
//! 提供：
//! - 设备身份管理 (commands/device.rs)
//! - CLI 会话管理 (commands/cli_manager.rs, Phase 2)
//! - 远程连接管理 (commands/remote.rs, Phase 3)

use tauri::Manager;

mod commands;
mod cli;
mod remote;

/// 全局 CLI 状态
pub struct CliState {
    pub manager: std::sync::Arc<tokio::sync::Mutex<cli::session::CliManager>>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_websocket::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .setup(|app| {
            // 初始化 CliState
            let cli_state = CliState {
                manager: std::sync::Arc::new(tokio::sync::Mutex::new(
                    cli::session::CliManager::new(),
                )),
            };
            app.manage(cli_state);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::device::get_device_id,
            commands::device::save_token,
            commands::device::get_token,
            commands::device::save_server_url,
            commands::device::get_server_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
