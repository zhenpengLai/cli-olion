//! Tauri 被控端 — Rust 后端入口
//!
//! 提供：
//! - 设备身份管理 (commands/device.rs)
//! - CLI 会话管理 (commands/cli_manager.rs, Phase 2)
//! - 远程连接管理 (commands/remote.rs, Phase 3)

use tauri::Manager;

mod cli;
mod commands;
mod remote;

/// 全局 CLI 状态
pub struct CliState {
    /// CLI 会话管理器（内部已使用 tokio::sync::RwLock 同步）
    pub manager: std::sync::Arc<cli::session::CliManager>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 初始化日志 (输出到 stderr, tauri dev 可见)
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_target(false)
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_websocket::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .setup(|app| {
            // 初始化 CliState
            let cli_state = CliState {
                manager: std::sync::Arc::new(cli::session::CliManager::new()),
            };
            app.manage(commands::terminal_stream::TerminalStreamState::new());
            app.manage(cli_state);

            // 初始化 RemoteState
            let remote_state = commands::remote::RemoteState::new();
            app.manage(remote_state);
            app.manage(commands::lan::LanState::new());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::device::get_device_id,
            commands::device::save_token,
            commands::device::get_token,
            commands::device::clear_token,
            commands::device::save_username,
            commands::device::get_username,
            commands::device::rename_device,
            commands::device::save_server_url,
            commands::device::get_server_url,
            commands::cli_manager::create_session,
            commands::cli_manager::send_input,
            commands::cli_manager::kill_session,
            commands::cli_manager::list_sessions,
            commands::cli_manager::get_cli_configs,
            commands::cli_manager::resize_session,
            commands::cli_manager::rename_session,
            commands::cli_manager::list_directory_sessions,
            commands::cli_manager::replay_session_history,
            commands::terminal_stream::stream_session_output,
            commands::terminal_stream::stop_session_output_stream,
            commands::remote::start_remote_connection,
            commands::remote::stop_remote_connection,
            commands::remote::get_connection_status,
            commands::lan::start_lan_host,
            commands::lan::stop_lan_host,
            commands::lan::get_lan_host_info,
            commands::lan::connect_lan_client,
            commands::lan::disconnect_lan_client,
            commands::lan::get_lan_client_info,
            commands::lan::list_lan_sessions,
            commands::lan::lan_send_input,
            commands::lan::lan_resize_session,
            commands::lan::lan_watch_session,
            commands::lan::lan_unwatch_session,
            commands::lan::lan_replay_session_history,
            commands::lan::stream_lan_session_output,
            commands::lan::stop_lan_session_output_stream,
            commands::resources::get_resource_stats,
            commands::ui::pick_directory,
            commands::ui::add_dir_history,
            commands::ui::get_dir_history,
            commands::ui::remove_dir_history,
            commands::ui::get_permission_modes,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
