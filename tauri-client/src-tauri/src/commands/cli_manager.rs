//! CLI 会话管理 Tauri Commands
//! 参考 Klaudio Panels: base64 编码 + app.emit 推送 PTY 输出

use crate::CliState;
use base64::Engine;
use tauri::{AppHandle, Emitter};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::Read;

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
) -> Result<String, String> {
    let config = state.manager.get_cli_config(&cli_type).await
        .ok_or_else(|| format!("Unknown CLI type: {}", cli_type))?;

    let work_dir = if working_dir.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    } else {
        std::path::PathBuf::from(&working_dir)
    };

    let session_id = uuid::Uuid::new_v4().to_string();
    // 先用最小参数，让 Claude Code 正常启动
    let mut all_args: Vec<String> = vec![];
    all_args.push("--session-id".into());
    all_args.push(session_id.clone());
    all_args.extend(config.args.clone());
    if let Some(extras) = extra_args {
        all_args.extend(extras);
    }

    // ===== Klaudio Panels PTY 方式 =====
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| format!("openpty: {}", e))?;

    #[cfg(target_os = "windows")]
    let (binary, spawn_args): (String, Vec<String>) = {
        // Windows: 找到实际 .exe
        match which::which(&config.executable) {
            Ok(p) => {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if ext == "cmd" || ext == "bat" {
                    // .cmd/.bat 用 PowerShell 包装
                    let ps_cmd = format!("& '{}' {}", p.display(), all_args.join(" "));
                    ("powershell.exe".into(), vec![
                        "-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(),
                        "-Command".into(), ps_cmd,
                    ])
                } else {
                    (p.to_string_lossy().to_string(), all_args)
                }
            }
            Err(_) => (config.executable.clone(), all_args),
        }
    };
    #[cfg(not(target_os = "windows"))]
    let (binary, spawn_args): (String, Vec<String>) = (config.executable.clone(), all_args);

    let mut cmd = CommandBuilder::new(&binary);
    for a in &spawn_args { cmd.arg(a); }
    cmd.cwd(&work_dir);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    // 继承父进程环境 (Klaudio Panels 方式: 传递完整 shell 环境)
    for (k, v) in std::env::vars() {
        // 跳过可能干扰的变量
        if !k.starts_with("CLAUDECODE_") && !k.starts_with("CLAUDE_CODE_") {
            cmd.env(&k, &v);
        }
    }

    let child = pair.slave.spawn_command(cmd)
        .map_err(|e| format!("spawn: {}", e))?;
    drop(pair.slave);

    // reader: 阻塞线程读取 PTY 输出
    let reader = pair.master.try_clone_reader()
        .map_err(|e| format!("reader: {}", e))?;
    let writer = pair.master.take_writer()
        .map_err(|e| format!("writer: {}", e))?;

    let emit_id = session_id.clone();
    let app_read = app.clone();

    // 读取线程: 延迟启动等待前端监听器就绪, base64 encode → emit event
    std::thread::spawn(move || {
        // 等待前端导航完成并注册事件监听器
        std::thread::sleep(std::time::Duration::from_secs(1));

        let engine = base64::engine::general_purpose::STANDARD;
        let mut reader = reader;
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let b64 = engine.encode(&buf[..n]);
                    let _ = app_read.emit(&format!("pty:data:{}", emit_id), &b64);
                }
                Err(_) => break,
            }
        }
        let _ = app_read.emit(&format!("pty:exit:{}", emit_id), 0i32);
    });

    // 存储 session 信息用于输入/终止
    state.manager.register_session(
        &session_id,
        writer,
        child,
        &work_dir,
        &cli_type,
    ).await;

    tracing::info!("Session {} created via PTY (Klaudio method)", session_id);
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
