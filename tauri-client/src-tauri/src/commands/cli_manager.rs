//! CLI 会话管理 Tauri Commands
//! 参考 Klaudio Panels: base64 编码 + app.emit 推送 PTY 输出

use crate::CliState;
use base64::Engine;
use tauri::{AppHandle, Emitter};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::io::Read;

/// 渲染增强: Claude Code 工具调用高亮标记
/// - Edit/Write: 文件操作加绿色前缀标记
/// - 长消息: 添加折叠标记 [展开/收起]
fn enhance_output(text: &str) -> String {
    let mut result = String::with_capacity(text.len() + 200);
    let lines: Vec<&str> = text.lines().collect();

    // 检测 Claude Code 工具调用模式并添加视觉标记
    let mut in_tool_output = false;
    let mut line_count = 0;

    for line in &lines {
        line_count += 1;

        // Edit 工具: 文件修改
        if line.contains("Edit") && (line.contains("modified") || line.contains("created") || line.contains("@@")) {
            result.push_str("\x1b[1;32m"); // 绿色加粗
            result.push_str(line);
            result.push_str("\x1b[0m\n");
            in_tool_output = true;
        }
        // Write 工具: 新文件
        else if line.contains("Write") && (line.contains("created") || line.contains("wrote")) {
            result.push_str("\x1b[1;36m"); // 青色加粗
            result.push_str(line);
            result.push_str("\x1b[0m\n");
            in_tool_output = true;
        }
        // Bash 工具: 命令执行
        else if line.contains("Bash") && (line.contains("Running") || line.contains("Command")) {
            result.push_str("\x1b[1;33m"); // 黄色加粗
            result.push_str(line);
            result.push_str("\x1b[0m\n");
        }
        // 长输出折叠标记 (超过 50 行连续无标记输出)
        else {
            if line_count > 50 && !in_tool_output {
                if line_count == 51 {
                    result.push_str("\x1b[2;37m─── 长输出 (继续滚动查看) ───\x1b[0m\n");
                }
            }
            result.push_str(line);
            result.push('\n');
        }
    }
    result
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
    let config = state.manager.get_cli_config(&cli_type).await
        .ok_or_else(|| format!("Unknown CLI type: {}", cli_type))?;

    let work_dir = if working_dir.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    } else {
        std::path::PathBuf::from(&working_dir)
    };

    // Claude Code TUI 需要宽终端避免窄屏渲染错乱
    let term_cols: u16 = if cli_type == "claude" { 120 } else { cols };
    let term_rows: u16 = if cli_type == "claude" { 40 } else { rows };

    let session_id = uuid::Uuid::new_v4().to_string();
    let name = session_name.unwrap_or_else(|| config.name.clone());
    let mut all_args: Vec<String> = config.args.clone();
    if let Some(extras) = extra_args {
        all_args.extend(extras);
    }

    // ===== Klaudio Panels PTY 方式 =====
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize { rows: term_rows, cols: term_cols, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| format!("openpty: {}", e))?;

    #[cfg(target_os = "windows")]
    let (binary, spawn_args): (String, Vec<String>) = {
        // 诊断: 先测试基础 PTY 是否工作
        if cli_type == "shell" {
            ("cmd.exe".into(), vec![])
        } else {
            // Claude Code: 通过 cmd.exe /k 启动
            let cmd_line = format!("{} {}", config.executable, all_args.join(" "));
            ("cmd.exe".into(), vec!["/k".to_string(), cmd_line])
        }
    };
    #[cfg(not(target_os = "windows"))]
    let (binary, spawn_args): (String, Vec<String>) = (config.executable.clone(), all_args);

    let mut cmd = CommandBuilder::new(&binary);
    for a in &spawn_args { cmd.arg(a); }
    cmd.cwd(&work_dir);
    cmd.env("TERM", "xterm-256color");

    let child = pair.slave.spawn_command(cmd)
        .map_err(|e| format!("spawn: {}", e))?;
    drop(pair.slave);

    let reader = pair.master.try_clone_reader()
        .map_err(|e| format!("reader: {}", e))?;
    let writer = pair.master.take_writer()
        .map_err(|e| format!("writer: {}", e))?;
    let master = std::sync::Arc::new(std::sync::Mutex::new(pair.master));

    let app_read = app.clone();

    // 创建输出缓冲区 (用于 session/output 历史回放)
    let out_buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let out_buf_thread = out_buf.clone();

    // 读取线程: base64 → Tauri event + 全局广播(WS用) + buffer
    let sess_id = session_id.clone();
    let bcast = state.manager.global_event_tx();
    std::thread::spawn(move || {
        let engine = base64::engine::general_purpose::STANDARD;
        let mut reader = reader;
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let b64 = engine.encode(&buf[..n]);
                    let _ = app_read.emit(&format!("pty:data:{}", sess_id), &b64);
                    let raw_text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let text = enhance_output(&raw_text);
                    let _ = bcast.send((sess_id.clone(), text));
                    if let Ok(mut b) = out_buf_thread.lock() {
                        b.extend_from_slice(&buf[..n]);
                        if b.len() > 1_000_000 { *b = b[b.len()-500000..].to_vec(); }
                    }
                }
                Err(_) => break,
            }
        }
        let _ = app_read.emit(&format!("pty:exit:{}", sess_id), 0i32);
    });

    // 用 Arc 保持 child 存活
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));

    // 存储 session (传入共享的 output buffer)
    state.manager.register_session(
        &session_id,
        writer,
        child.clone(),
        master,
        &work_dir,
        &cli_type,
        &name,
        out_buf,
    ).await;

    // 重要: 在后台等待进程退出（保持 Arc 引用）
    let sid = session_id.clone();
    let app_exit = app.clone();
    std::thread::spawn(move || {
        let mut c = child.lock().unwrap();
        match c.wait() {
            Ok(s) => {
                let code = s.exit_code() as i32;
                tracing::info!("PTY child session={} exited code={}", sid, code);
            }
            Err(e) => {
                tracing::warn!("PTY child session={} wait error: {:?}", sid, e);
            }
        }
        let _ = app_exit.emit(&format!("pty:exit:{}", sid), 0i32);
    });

    tracing::info!("Session {} created via PTY", session_id);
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
    state.manager.resize(&session_id, cols, rows).await
        .map_err(|e| format!("调整终端尺寸失败: {}", e))
}

/// 重命名会话
#[tauri::command]
pub async fn rename_session(
    state: tauri::State<'_, CliState>,
    session_id: String,
    new_name: String,
) -> Result<(), String> {
    state.manager.rename(&session_id, &new_name).await
        .map_err(|e| format!("重命名失败: {}", e))
}

/// 列出目录下的 Claude Code 历史会话
#[tauri::command]
pub async fn list_directory_sessions(
    state: tauri::State<'_, CliState>,
    directory: String,
) -> Result<Vec<crate::cli::session::DirectorySession>, String> {
    Ok(state.manager.list_directory_sessions(&directory).await)
}
