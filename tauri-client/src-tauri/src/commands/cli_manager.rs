//! CLI 会话管理 Tauri Commands
//! 参考 Klaudio Panels: base64 编码 + app.emit 推送 PTY 输出

use crate::CliState;
use base64::Engine;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::Read;
use tauri::{AppHandle, Emitter};

fn uses_full_terminal(cli_type: &str) -> bool {
    matches!(cli_type, "claude" | "codex")
}

#[cfg(target_os = "windows")]
fn quote_cmd_arg(arg: &str) -> String {
    if arg.is_empty()
        || arg
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^'))
    {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        arg.to_string()
    }
}

/// 创建会话 (Klaudio Panels 方式: PTY → base64 → Tauri event)
#[tauri::command]
pub async fn create_session(
    app: AppHandle,
    state: tauri::State<'_, CliState>,
    cli_type: String,
    working_dir: String,
    cols: u16,
    rows: u16,
    extra_args: Option<Vec<String>>,
    session_name: Option<String>,
) -> Result<String, String> {
    let config = state
        .manager
        .get_cli_config(&cli_type)
        .await
        .ok_or_else(|| format!("Unknown CLI type: {}", cli_type))?;

    let work_dir = if working_dir.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    } else {
        std::path::PathBuf::from(&working_dir)
    };

    // 交互式 AI CLI TUI 需要稳定的宽终端; shell 使用客户端传入尺寸
    let term_cols: u16 = if uses_full_terminal(&cli_type) {
        120
    } else {
        cols
    };
    let term_rows: u16 = if uses_full_terminal(&cli_type) {
        40
    } else {
        rows
    };

    let session_id = uuid::Uuid::new_v4().to_string();
    let name = session_name.unwrap_or_else(|| config.name.clone());
    let mut all_args: Vec<String> = config.args.clone();
    if let Some(extras) = extra_args {
        all_args.extend(extras);
    }

    // ===== Klaudio Panels PTY 方式 =====
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: term_rows,
            cols: term_cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("openpty: {}", e))?;

    #[cfg(target_os = "windows")]
    let (binary, spawn_args): (String, Vec<String>) = {
        // 诊断: 先测试基础 PTY 是否工作
        if cli_type == "shell" {
            ("cmd.exe".into(), vec![])
        } else {
            // Node/npm 安装的 CLI 在 Windows 上常是 .cmd shim, 通过 cmd.exe 解析 PATH。
            let cmd_line = std::iter::once(config.executable.as_str())
                .chain(all_args.iter().map(|s| s.as_str()))
                .map(quote_cmd_arg)
                .collect::<Vec<_>>()
                .join(" ");
            ("cmd.exe".into(), vec!["/k".to_string(), cmd_line])
        }
    };
    #[cfg(not(target_os = "windows"))]
    let (binary, spawn_args): (String, Vec<String>) = (config.executable.clone(), all_args);

    let mut cmd = CommandBuilder::new(&binary);
    for a in &spawn_args {
        cmd.arg(a);
    }
    cmd.cwd(&work_dir);
    cmd.env("TERM", "xterm-256color");

    let child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("spawn: {}", e))?;
    let pid = child.process_id().unwrap_or(0);
    drop(pair.slave);

    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("reader: {}", e))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|e| format!("writer: {}", e))?;
    let master = std::sync::Arc::new(std::sync::Mutex::new(pair.master));

    let app_read = app.clone();

    // 创建输出缓冲区 (用于 session/output 历史回放)
    let out_buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let out_buf_thread = out_buf.clone();

    // 读取线程: base64 → Tauri event + 全局广播(WS用) + buffer
    let sess_id = session_id.clone();
    let bcast = state.manager.global_event_tx();
    let manager_read = state.manager.clone();
    std::thread::spawn(move || {
        let engine = base64::engine::general_purpose::STANDARD;
        let mut reader = reader;
        let mut buf = [0u8; 65536];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let b64 = engine.encode(&buf[..n]);
                    let _ = app_read.emit(&format!("pty:data:{}", sess_id), &b64);
                    // global_event_tx 发送原始字节 (WS binary 直传, 无base64开销)
                    let _ = bcast.send((sess_id.clone(), buf[..n].to_vec(), 0x01)); // 0x01=实时输出
                    if let Ok(mut b) = out_buf_thread.lock() {
                        b.extend_from_slice(&buf[..n]);
                        if b.len() > 500_000 {
                            *b = b[b.len() - 250000..].to_vec();
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = app_read.emit(&format!("pty:exit:{}", sess_id), 0i32);
        let cleanup_manager = manager_read.clone();
        let cleanup_sid = sess_id.clone();
        tauri::async_runtime::spawn(async move {
            cleanup_manager.remove_finished_session(&cleanup_sid).await;
        });
    });

    // 用 Arc 保持 child 存活
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));

    // 存储 session (传入共享的 output buffer)
    state
        .manager
        .register_session(
            &session_id,
            writer,
            child.clone(),
            pid,
            master,
            &work_dir,
            &cli_type,
            &name,
            out_buf,
        )
        .await;

    tracing::info!("Session {} created via PTY", session_id);
    Ok(session_id)
}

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

#[tauri::command]
pub async fn kill_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    state
        .manager
        .kill(&session_id)
        .await
        .map_err(|e| format!("断开会话失败: {}", e))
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
    state
        .manager
        .resize(&session_id, cols, rows)
        .await
        .map_err(|e| format!("调整终端尺寸失败: {}", e))
}

/// 重命名会话
#[tauri::command]
pub async fn rename_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
    new_name: String,
) -> Result<(), String> {
    state
        .manager
        .rename(&session_id, &new_name)
        .await
        .map_err(|e| format!("重命名失败: {}", e))
}

/// 按 CLI 类型列出目录下的历史会话
#[tauri::command]
pub async fn list_directory_sessions(
    state: tauri::State<'_, CliState>,
    directory: String,
    cli_type: Option<String>,
) -> Result<Vec<crate::cli::session::DirectorySession>, String> {
    Ok(state
        .manager
        .list_directory_sessions_for_cli(&directory, cli_type.as_deref().unwrap_or("claude"))
        .await)
}

/// 回放会话历史: 将 output_buffer 分片通过 Tauri 事件流式推送到前端
/// 前端需先设置好 `pty:data:{session_id}` 监听器再调用
#[tauri::command]
pub async fn replay_session_history(
    app: AppHandle,
    state: tauri::State<'_, CliState>,
    session_id: String,
) -> Result<(), String> {
    let data = state
        .manager
        .read_output(&session_id)
        .await
        .map_err(|e| format!("读取历史失败: {}", e))?;

    if data.is_empty() {
        return Ok(());
    }

    let engine = base64::engine::general_purpose::STANDARD;
    let event_label = format!("pty:data:{}", session_id);
    let chunk_size = 65536;
    let n_chunks = data.len().div_ceil(chunk_size);

    tracing::info!(
        "Replaying {} bytes history for {} as {} chunks",
        data.len(),
        session_id,
        n_chunks
    );

    for chunk in data.chunks(chunk_size) {
        let b64 = engine.encode(chunk);
        let _ = app.emit(&event_label, &b64);
    }

    Ok(())
}
