//! CLI 会话管理器
//!
//! 管理多个 CLI 会话的生命周期：
//! - 创建：启动 PTY 子进程，建立输入/输出通道
//! - 输入：向指定会话的 PTY 写入数据
//! - 输出：通过 mpsc channel 提供异步输出流
//! - 销毁：杀死子进程，清理资源
//! - 列表：返回所有活跃会话的基本信息

use super::process;
use anyhow::{Context, Result};
use base64::Engine;
use chrono::Utc;
use portable_pty::PtySize;
use serde::Serialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc, RwLock};

fn b64enc(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

#[derive(Debug)]
struct CodexSessionMeta {
    id: String,
    cwd: String,
}

fn format_system_time(time: std::time::SystemTime) -> String {
    let d = time
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    chrono::DateTime::from_timestamp(d.as_secs() as i64, 0)
        .unwrap_or_default()
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

fn truncate_summary(summary: &str, max_len: usize) -> String {
    if summary.chars().count() > max_len {
        let keep = max_len.saturating_sub(3);
        format!("{}...", summary.chars().take(keep).collect::<String>())
    } else {
        summary.to_string()
    }
}

fn normalize_path_for_compare(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    #[cfg(target_os = "windows")]
    {
        path.to_string_lossy().replace('/', "\\").to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        path.to_string_lossy().to_string()
    }
}

fn read_codex_session_index(codex_home: &Path) -> HashMap<String, String> {
    let path = codex_home.join("session_index.jsonl");
    let file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return HashMap::new(),
    };
    BufReader::new(file)
        .lines()
        .map_while(|line| line.ok())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok())
        .filter_map(|value| {
            let id = value.get("id")?.as_str()?.to_string();
            let name = value.get("thread_name")?.as_str()?.to_string();
            Some((id, name))
        })
        .collect()
}

fn read_codex_session_meta(path: &Path) -> Option<CodexSessionMeta> {
    let file = File::open(path).ok()?;
    let mut lines = BufReader::new(file).lines();
    let line = lines.next()?.ok()?;
    let value = serde_json::from_str::<serde_json::Value>(&line).ok()?;
    if value.get("type").and_then(|v| v.as_str()) != Some("session_meta") {
        return None;
    }
    let payload = value.get("payload")?;
    Some(CodexSessionMeta {
        id: payload.get("id")?.as_str()?.to_string(),
        cwd: payload.get("cwd")?.as_str()?.to_string(),
    })
}

fn compact_summary_text(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim();
    if text.is_empty() {
        return None;
    }

    let ignored_prefixes = [
        "<environment_context",
        "<permissions instructions",
        "<collaboration_mode",
        "<skills_instructions",
        "<plugins_instructions",
        "<app-context",
        "<turn_aborted",
    ];
    if ignored_prefixes
        .iter()
        .any(|prefix| text.starts_with(prefix))
    {
        return None;
    }

    Some(text.to_string())
}

fn extract_codex_content_text(content: &serde_json::Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return compact_summary_text(text);
    }

    if let Some(items) = content.as_array() {
        let text = items
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .or_else(|| item.get("message"))
                    .and_then(|value| value.as_str())
            })
            .collect::<Vec<_>>()
            .join(" ");
        return compact_summary_text(&text);
    }

    if let Some(text) = content
        .get("text")
        .or_else(|| content.get("message"))
        .and_then(|value| value.as_str())
    {
        return compact_summary_text(text);
    }

    content.get("content").and_then(extract_codex_content_text)
}

fn extract_codex_user_summary(value: &serde_json::Value) -> Option<String> {
    let record_type = value.get("type").and_then(|v| v.as_str());
    let payload = value.get("payload").unwrap_or(value);

    if record_type == Some("event_msg")
        && payload.get("type").and_then(|v| v.as_str()) == Some("user_message")
    {
        if let Some(summary) = payload
            .get("message")
            .and_then(|message| message.as_str())
            .and_then(compact_summary_text)
        {
            return Some(summary);
        }
    }

    let role = payload
        .get("role")
        .or_else(|| value.get("role"))
        .and_then(|v| v.as_str());
    if role != Some("user") {
        return None;
    }

    payload
        .get("content")
        .or_else(|| value.get("content"))
        .and_then(extract_codex_content_text)
}

fn read_codex_session_summary(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    BufReader::new(file)
        .lines()
        .map_while(|line| line.ok())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok())
        .find_map(|value| extract_codex_user_summary(&value))
}

fn is_codex_placeholder_summary(summary: &str, session_id: &str) -> bool {
    let summary = summary.trim();
    if summary.is_empty() {
        return true;
    }

    let short_id = session_id.chars().take(8).collect::<String>();
    summary == session_id
        || summary == short_id
        || summary.eq_ignore_ascii_case("new chat")
        || summary.eq_ignore_ascii_case("untitled")
        || summary.eq_ignore_ascii_case(&format!("Codex {}", short_id))
}

/// 目录下的历史会话
#[derive(Debug, Clone, Serialize)]
pub struct DirectorySession {
    pub id: String,
    pub modified: String,
    pub summary: String,
    pub cli_type: String,
}

/// CLI 配置模板
#[derive(Debug, Clone, Serialize)]
pub struct CliConfig {
    /// 显示名称
    pub name: String,
    /// 可执行文件名
    pub executable: String,
    /// 默认参数
    pub args: Vec<String>,
}

/// 会话状态
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Starting,
    Running,
    Exited,
    Killed,
    Failed,
}

/// 会话信息（可序列化）
#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub cli_type: String,
    pub status: SessionStatus,
    pub working_dir: String,
    pub created_at: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionResourceInfo {
    pub id: String,
    pub name: String,
    pub cli_type: String,
    pub pid: u32,
    pub output_buffer_bytes: usize,
}

/// 单个 CLI 会话的内部表示
struct CliSession {
    process: process::PtyProcess,
    _reader_handle: tokio::task::JoinHandle<()>,
    info: SessionInfo,
    output_tx: broadcast::Sender<String>,
    output_buffer: Arc<Mutex<Vec<u8>>>,
    _master: Option<Arc<Mutex<Box<dyn portable_pty::MasterPty + Send>>>>,
}

/// CLI 会话管理器
pub struct CliManager {
    sessions: Arc<RwLock<HashMap<String, CliSession>>>,
    cli_configs: RwLock<HashMap<String, CliConfig>>,
    default_working_dir: Mutex<PathBuf>,
    global_event_tx: broadcast::Sender<(String, Vec<u8>, u8)>,
    remote_output_watchers: RwLock<HashMap<String, usize>>,
}

impl CliManager {
    /// 创建新的 CLI 管理器（含内置 CLI 配置）
    pub fn new() -> Self {
        let mut cli_configs = HashMap::new();

        // Windows: 优先使用 .exe 文件
        #[cfg(target_os = "windows")]
        let claude_exe = "claude.exe";
        #[cfg(not(target_os = "windows"))]
        let claude_exe = "claude";

        cli_configs.insert(
            "claude".into(),
            CliConfig {
                name: "Claude Code".into(),
                executable: claude_exe.into(),
                // 先用最小参数测试基础 PTY 是否能正常通信
                args: vec![],
            },
        );

        cli_configs.insert(
            "codex".into(),
            CliConfig {
                name: "Codex CLI".into(),
                executable: "codex".into(),
                args: vec![],
            },
        );

        cli_configs.insert(
            "gemini".into(),
            CliConfig {
                name: "Gemini CLI".into(),
                executable: "gemini".into(),
                args: vec![],
            },
        );

        // Windows: 默认使用 cmd.exe，其他平台使用 $SHELL 或 /bin/sh
        #[cfg(target_os = "windows")]
        let default_shell = ("cmd.exe".to_string(), Vec::new());
        #[cfg(not(target_os = "windows"))]
        let default_shell = ("/bin/sh".to_string(), vec!["-i".to_string()]);

        cli_configs.insert(
            "shell".into(),
            CliConfig {
                name: "Local Shell".into(),
                executable: default_shell.0,
                args: default_shell.1,
            },
        );

        CliManager {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            cli_configs: RwLock::new(cli_configs),
            default_working_dir: Mutex::new(
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            ),
            global_event_tx: broadcast::channel::<(String, Vec<u8>, u8)>(1024).0,
            remote_output_watchers: RwLock::new(HashMap::new()),
        }
    }

    /// 获取所有已注册的 CLI 配置
    pub async fn get_cli_configs(&self) -> Vec<CliConfig> {
        self.cli_configs.read().await.values().cloned().collect()
    }

    /// 获取指定 CLI 的配置
    pub async fn get_cli_config(&self, cli_type: &str) -> Option<CliConfig> {
        self.cli_configs.read().await.get(cli_type).cloned()
    }

    /// 添加或更新 CLI 配置
    pub async fn add_cli_config(&self, config: CliConfig) {
        let id = config.executable.clone();
        self.cli_configs.write().await.insert(id, config);
    }

    /// 设置默认工作目录
    pub async fn set_default_working_dir(&self, dir: PathBuf) {
        *self.default_working_dir.lock().unwrap() = dir;
    }

    /// 创建新的 CLI 会话
    ///
    /// # 参数
    /// - `cli_type`: CLI 类型（"claude"、"codex"、"gemini"、"shell"）
    /// - `working_dir`: 工作目录（None 则使用默认）
    /// - `cols`: 终端列数
    /// - `rows`: 终端行数
    ///
    /// # 返回
    /// - `session_id`: 新建会话的唯一标识
    pub async fn create(
        &self,
        cli_type: &str,
        working_dir: Option<&Path>,
        cols: u16,
        rows: u16,
    ) -> Result<String> {
        self.create_with_extra_args(cli_type, working_dir, cols, rows, Vec::new())
            .await
    }

    /// 创建带额外启动参数的 CLI 会话。
    pub async fn create_with_extra_args(
        &self,
        cli_type: &str,
        working_dir: Option<&Path>,
        cols: u16,
        rows: u16,
        extra_args: Vec<String>,
    ) -> Result<String> {
        let config = self
            .get_cli_config(cli_type)
            .await
            .with_context(|| format!("Unknown CLI type: {}", cli_type))?;

        let session_id = uuid::Uuid::new_v4().to_string();

        let work_dir = match working_dir {
            Some(d) => d.to_path_buf(),
            None => self.default_working_dir.lock().unwrap().clone(),
        };

        // 使用 broadcast channel + mpsc 桥接
        let (output_tx, _output_rx) = broadcast::channel::<String>(256);
        let bcast_tx = output_tx.clone();
        let out_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let out_buf_clone = out_buf.clone();
        let (pty_tx, mut pty_rx) = mpsc::channel::<Vec<u8>>(1024);

        let mut all_args = config.args.clone();
        all_args.extend(extra_args);
        let args_refs: Vec<&str> = all_args.iter().map(|s| s.as_str()).collect();

        let (process, reader_handle) = process::spawn_pty(
            &config.executable,
            &args_refs,
            &work_dir,
            cols,
            rows,
            pty_tx,
        )?;

        let info = SessionInfo {
            id: session_id.clone(),
            name: cli_type.to_string(),
            cli_type: cli_type.to_string(),
            status: SessionStatus::Running,
            working_dir: work_dir.to_string_lossy().to_string(),
            created_at: Utc::now().to_rfc3339(),
            exit_code: None,
        };

        let session = CliSession {
            process,
            _reader_handle: reader_handle,
            info: info.clone(),
            output_tx,
            output_buffer: out_buf,
            _master: None,
        };

        self.sessions
            .write()
            .await
            .insert(session_id.clone(), session);

        // 桥接: mpsc(Vec<u8>) → broadcast(base64) + buffer(raw)
        // PTY reader 结束时主动移除 session，避免自然退出后保留 writer/buffer/child。
        let sessions_for_cleanup = self.sessions.clone();
        let cleanup_sid = session_id.clone();
        tokio::spawn(async move {
            while let Some(data) = pty_rx.recv().await {
                // broadcast 发送 base64 (避免 ANSI/String 截断)
                let _ = bcast_tx.send(b64enc(&data));
                if let Ok(mut buf) = out_buf_clone.lock() {
                    buf.extend_from_slice(&data);
                    if buf.len() > 500_000 {
                        let keep = buf.len() - 250_000;
                        *buf = buf[keep..].to_vec();
                    }
                }
            }
            if sessions_for_cleanup
                .write()
                .await
                .remove(&cleanup_sid)
                .is_some()
            {
                tracing::info!("Session {} cleaned up after PTY exit", cleanup_sid);
            }
        });
        tracing::info!("Session {} created: {}", session_id, config.name);
        Ok(session_id)
    }

    /// 向指定会话发送输入
    pub async fn send_input(&self, session_id: &str, data: &str) -> Result<()> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;

        let mut writer = session.process.writer.lock().unwrap();
        writer.write_all(data.as_bytes())?;
        writer.flush()?;
        Ok(())
    }

    /// 订阅会话输出 — 创建新的 receiver 并启动转发任务
    pub async fn subscribe_output(&self, session_id: &str) -> Result<broadcast::Receiver<String>> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;
        Ok(session.output_tx.subscribe())
    }

    /// 列出所有活跃会话
    pub async fn list(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .await
            .values()
            .map(|s| s.info.clone())
            .collect()
    }

    /// 创建带额外参数的 CLI 会话（用于权限模式等）
    pub async fn create_with_args(
        &self,
        cli_type: &str,
        working_dir: Option<&Path>,
        cols: u16,
        rows: u16,
        extra_args: Vec<String>,
    ) -> Result<(String, broadcast::Receiver<String>)> {
        let session_id = self
            .create_with_extra_args(cli_type, working_dir, cols, rows, extra_args)
            .await?;
        let output_rx = self.subscribe_output(&session_id).await?;
        Ok((session_id, output_rx))
    }

    /// 获取单个会话信息
    pub async fn get(&self, session_id: &str) -> Option<SessionInfo> {
        self.sessions
            .read()
            .await
            .get(session_id)
            .map(|s| s.info.clone())
    }

    /// 调整终端尺寸 (通过 ANSI escape + writer)
    pub async fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<()> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;

        // 调整 PTY 尺寸 → 触发 SIGWINCH, 子进程通过 ioctl 感知新尺寸
        if let Some(ref master) = session._master {
            master
                .lock()
                .unwrap()
                .resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .context("PTY resize failed")?;
        }

        Ok(())
    }

    /// 终止并删除会话
    pub async fn kill(&self, session_id: &str) -> Result<()> {
        let mut sessions = self.sessions.write().await;
        let mut session = sessions
            .remove(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;
        session._master.take();
        if let Ok(mut child) = session.process.child.lock() {
            let _ = child.kill();
        }
        tracing::info!("Session {} killed", session_id);
        Ok(())
    }

    /// 获取当前会话数
    pub async fn count(&self) -> usize {
        self.sessions.read().await.len()
    }

    pub async fn resource_sessions(&self) -> Vec<SessionResourceInfo> {
        self.sessions
            .read()
            .await
            .values()
            .map(|session| SessionResourceInfo {
                id: session.info.id.clone(),
                name: session.info.name.clone(),
                cli_type: session.info.cli_type.clone(),
                pid: session.process.pid,
                output_buffer_bytes: session
                    .output_buffer
                    .lock()
                    .map(|buffer| buffer.len())
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// 自然退出后的资源清理。手动 kill 已经会先 remove，因此这里允许 no-op。
    pub async fn remove_finished_session(&self, session_id: &str) {
        if self.sessions.write().await.remove(session_id).is_some() {
            tracing::info!("Session {} cleaned up after PTY exit", session_id);
        }
        self.remote_output_watchers.write().await.remove(session_id);
    }

    /// 标记远程 App 正在观看某个会话。
    pub async fn watch_remote_output(&self, session_id: &str) -> Result<()> {
        let sessions = self.sessions.read().await;
        if !sessions.contains_key(session_id) {
            anyhow::bail!("Session not found: {}", session_id);
        }
        drop(sessions);

        let mut watchers = self.remote_output_watchers.write().await;
        *watchers.entry(session_id.to_string()).or_insert(0) += 1;
        Ok(())
    }

    /// 取消远程观看标记。多个 App 同时观看同一会话时按引用计数释放。
    pub async fn unwatch_remote_output(&self, session_id: &str) {
        let mut watchers = self.remote_output_watchers.write().await;
        if let Some(count) = watchers.get_mut(session_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                watchers.remove(session_id);
            }
        }
    }

    pub async fn should_forward_remote_output(&self, session_id: &str) -> bool {
        self.remote_output_watchers
            .read()
            .await
            .get(session_id)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// 读取会话缓冲输出 (不清理, 支持多次读取)
    pub async fn read_output(&self, session_id: &str) -> Result<Vec<u8>> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;

        let buf = session.output_buffer.lock().unwrap();
        Ok(buf.clone())
    }

    /// 调试: 查看缓冲区大小
    pub async fn debug_buffer_size(&self, session_id: &str) -> Result<usize> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;
        let len = session.output_buffer.lock().unwrap().len();
        Ok(len)
    }

    /// 注册外部创建的 PTY session
    pub async fn register_session(
        &self,
        session_id: &str,
        writer: Box<dyn std::io::Write + Send>,
        child: std::sync::Arc<std::sync::Mutex<Box<dyn portable_pty::Child + Send + Sync>>>,
        pid: u32,
        master: Arc<Mutex<Box<dyn portable_pty::MasterPty + Send>>>,
        work_dir: &std::path::Path,
        cli_type: &str,
        name: &str,
        out_buf: Arc<Mutex<Vec<u8>>>,
    ) {
        let writer = Arc::new(Mutex::new(writer));
        let info = SessionInfo {
            id: session_id.to_string(),
            name: name.to_string(),
            cli_type: cli_type.to_string(),
            status: SessionStatus::Running,
            working_dir: work_dir.to_string_lossy().to_string(),
            created_at: Utc::now().to_rfc3339(),
            exit_code: None,
        };

        let (output_tx, _) = broadcast::channel::<String>(256);
        let session = CliSession {
            process: process::PtyProcess {
                pid,
                writer: writer.clone(),
                child,
            },
            _reader_handle: tokio::spawn(async {}),
            info,
            output_tx,
            output_buffer: out_buf,
            _master: Some(master),
        };
        self.sessions
            .write()
            .await
            .insert(session_id.to_string(), session);
    }

    /// 重命名会话
    pub async fn rename(&self, session_id: &str, new_name: &str) -> Result<()> {
        let sessions = self.sessions.read().await;
        let _session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;
        drop(sessions);
        let mut sessions = self.sessions.write().await;
        if let Some(s) = sessions.get_mut(session_id) {
            s.info.name = new_name.to_string();
        }
        Ok(())
    }

    /// 列出指定目录下的历史会话。不传 CLI 类型时保持兼容, 默认查 Claude Code。
    pub async fn list_directory_sessions(&self, dir: &str) -> Vec<DirectorySession> {
        self.list_directory_sessions_for_cli(dir, "claude").await
    }

    /// 按 CLI 类型列出指定目录下的历史会话。
    pub async fn list_directory_sessions_for_cli(
        &self,
        dir: &str,
        cli_type: &str,
    ) -> Vec<DirectorySession> {
        match cli_type {
            "codex" => self.list_codex_directory_sessions(dir).await,
            _ => self.list_claude_directory_sessions(dir).await,
        }
    }

    /// 列出指定目录下的 Claude Code 历史会话
    async fn list_claude_directory_sessions(&self, dir: &str) -> Vec<DirectorySession> {
        let mut results = Vec::new();
        let home = dirs_next::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        let sessions_base = home.join(".claude").join("projects");

        // Claude Code 编码路径: 字母数字保留, 其他全部替换为 -
        let encoded: String = dir
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        // 合并连续 -
        let encoded: String = encoded.chars().fold(String::new(), |mut acc, c| {
            if c == '-' && acc.ends_with('-') {
                acc
            } else {
                acc.push(c);
                acc
            }
        });

        tracing::info!(
            "Looking for sessions in: {}/{}",
            sessions_base.display(),
            encoded
        );

        // 尝试多种编码
        for candidate in [
            encoded.clone(),
            format!("-{}", encoded),
            dir.to_string().replace([':', '/', '\\'], "-"),
        ] {
            let sessions_dir = sessions_base.join(&candidate);
            if sessions_dir.exists() {
                if let Ok(entries) = std::fs::read_dir(&sessions_dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.extension().map_or(false, |e| e == "jsonl") {
                            if let Some(stem) = path.file_stem() {
                                let sid = stem.to_string_lossy().to_string();
                                let modified = path
                                    .metadata()
                                    .ok()
                                    .and_then(|m| m.modified().ok())
                                    .map(|t| {
                                        let d = t
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .unwrap_or_default();
                                        chrono::DateTime::from_timestamp(d.as_secs() as i64, 0)
                                            .unwrap_or_default()
                                            .format("%Y-%m-%d %H:%M")
                                            .to_string()
                                    })
                                    .unwrap_or_default();
                                // 解析 JSONL: 提取第一个 user 消息作为会话名称
                                let summary = std::fs::read_to_string(&path)
                                    .ok()
                                    .and_then(|content| {
                                        // 找第一条 type=user 的消息作为会话标题
                                        content
                                            .lines()
                                            .filter_map(|line| {
                                                serde_json::from_str::<serde_json::Value>(line).ok()
                                            })
                                            .find(|v| {
                                                v.get("type").and_then(|t| t.as_str())
                                                    == Some("user")
                                            })
                                            .and_then(|v| v.get("message").cloned())
                                            .map(|msg| {
                                                msg.get("content")
                                                    .map(|c| {
                                                        if let Some(arr) = c.as_array() {
                                                            arr.iter()
                                                                .filter_map(|item| {
                                                                    item.get("text")
                                                                        .and_then(|t| t.as_str())
                                                                })
                                                                .collect::<Vec<_>>()
                                                                .join(" ")
                                                        } else {
                                                            c.as_str().unwrap_or("").to_string()
                                                        }
                                                    })
                                                    .unwrap_or_else(|| "[No content]".to_string())
                                            })
                                    })
                                    .unwrap_or_else(|| {
                                        format!(
                                            "Session {}",
                                            sid.chars().take(8).collect::<String>()
                                        )
                                    });

                                let summary = truncate_summary(&summary, 80);
                                results.push(DirectorySession {
                                    id: sid,
                                    modified,
                                    summary,
                                    cli_type: "claude".into(),
                                });
                            }
                        }
                    }
                }
                break; // 找到匹配的目录就停止尝试
            }
        }

        results.sort_by(|a, b| b.modified.cmp(&a.modified));
        results.truncate(50);
        results
    }

    /// 列出指定目录下的 Codex CLI 历史会话。
    async fn list_codex_directory_sessions(&self, dir: &str) -> Vec<DirectorySession> {
        let mut results = Vec::new();
        let codex_home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs_next::home_dir().map(|home| home.join(".codex")))
            .unwrap_or_else(|| PathBuf::from(".codex"));
        let sessions_base = codex_home.join("sessions");
        let index = read_codex_session_index(&codex_home);

        if !sessions_base.exists() {
            return results;
        }

        let target_dir = normalize_path_for_compare(Path::new(dir));
        let mut stack = vec![sessions_base];
        while let Some(path) = stack.pop() {
            let entries = match std::fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !path.extension().is_some_and(|ext| ext == "jsonl") {
                    continue;
                }

                let Some(meta) = read_codex_session_meta(&path) else {
                    continue;
                };
                if normalize_path_for_compare(Path::new(&meta.cwd)) != target_dir {
                    continue;
                }

                let modified = path
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(format_system_time)
                    .unwrap_or_default();
                let summary = index
                    .get(&meta.id)
                    .filter(|summary| !is_codex_placeholder_summary(summary, &meta.id))
                    .cloned()
                    .or_else(|| read_codex_session_summary(&path))
                    .unwrap_or_else(|| "未命名历史会话".to_string());
                let summary = truncate_summary(&summary, 80);

                results.push(DirectorySession {
                    id: meta.id,
                    modified,
                    summary,
                    cli_type: "codex".into(),
                });
            }
        }

        results.sort_by(|a, b| b.modified.cmp(&a.modified));
        results.truncate(50);
        results
    }

    /// 全局事件广播发送端 (WS客户端订阅此通道)
    pub fn global_event_tx(&self) -> broadcast::Sender<(String, Vec<u8>, u8)> {
        self.global_event_tx.clone()
    }

    /// 获取会话的 broadcast 发送端（用于添加新的订阅）
    pub async fn get_output_sender(&self, session_id: &str) -> Option<broadcast::Sender<String>> {
        self.sessions
            .read()
            .await
            .get(session_id)
            .map(|s| s.output_tx.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_manager() -> CliManager {
        CliManager::new()
    }

    #[test]
    fn test_extract_codex_summary_from_event_message() {
        let value = serde_json::json!({
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": "codex中，历史信息也要显示简要信息，而不是id"
            }
        });

        assert_eq!(
            extract_codex_user_summary(&value).as_deref(),
            Some("codex中，历史信息也要显示简要信息，而不是id")
        );
    }

    #[test]
    fn test_extract_codex_summary_skips_context_messages() {
        let context = serde_json::json!({
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": "<environment_context>\n  <cwd>D:\\\\repo</cwd>\n</environment_context>" }]
            }
        });
        let message = serde_json::json!({
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": "实现恢复历史会话" }]
            }
        });

        assert!(extract_codex_user_summary(&context).is_none());
        assert_eq!(
            extract_codex_user_summary(&message).as_deref(),
            Some("实现恢复历史会话")
        );
    }

    #[tokio::test]
    async fn test_create_and_list_sessions() {
        let manager = setup_manager();

        // 创建会话（使用 shell 类型，最简单的测试方式）
        let result = manager.create("shell", None, 80, 24).await;
        assert!(result.is_ok(), "Failed to create: {:?}", result.err());

        let session_id = result.unwrap();
        assert!(!session_id.is_empty());

        let sessions = manager.list().await;
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, session_id);
        assert_eq!(sessions[0].cli_type, "shell");
        assert_eq!(sessions[0].status, SessionStatus::Running);
    }

    #[tokio::test]
    #[ignore = "交互式 shell 在 CI 环境中 PTY 时序不稳定，手动测试可通过"]
    async fn test_send_input() {
        let manager = setup_manager();
        let session_id = manager.create("shell", None, 80, 24).await.unwrap();
        let result = manager.send_input(&session_id, "a\n").await;
        assert!(result.is_ok(), "send_input failed: {:?}", result.err());
    }

    #[tokio::test]
    async fn test_send_input_to_nonexistent_session() {
        let manager = setup_manager();
        let result = manager.send_input("nonexistent", "data\n").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_kill_session() {
        let manager = setup_manager();
        let session_id = manager.create("shell", None, 80, 24).await.unwrap();
        assert_eq!(manager.count().await, 1);
        manager.kill(&session_id).await.unwrap();
        assert_eq!(manager.count().await, 0);
    }

    #[tokio::test]
    async fn test_kill_nonexistent_session() {
        let manager = setup_manager();
        let result = manager.kill("nonexistent").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_get_configs() {
        let manager = setup_manager();
        let configs = manager.get_cli_configs().await;
        assert!(configs.len() >= 4, "Expected at least 4 CLI configs");

        let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"Claude Code"));
        assert!(names.contains(&"Codex CLI"));
        assert!(names.contains(&"Gemini CLI"));
        assert!(names.contains(&"Local Shell"));
    }

    #[tokio::test]
    async fn test_get_nonexistent_session() {
        let manager = setup_manager();
        let result = manager.get("nonexistent").await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_invalid_cli_type() {
        let manager = setup_manager();
        let result = manager.create("invalid_type_xyz", None, 80, 24).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_multiple_sessions() {
        let manager = setup_manager();

        let _id1 = manager.create("shell", None, 80, 24).await.unwrap();
        let _id2 = manager.create("shell", None, 80, 24).await.unwrap();

        assert_eq!(manager.count().await, 2);

        let list = manager.list().await;
        assert_eq!(list.len(), 2);
        // 两个 session ID 应不同
        assert_ne!(list[0].id, list[1].id);
    }

    #[tokio::test]
    async fn test_session_info_has_required_fields() {
        let manager = setup_manager();
        let id = manager.create("shell", None, 80, 24).await.unwrap();
        let info = manager.get(&id).await.unwrap();

        assert!(!info.id.is_empty());
        assert!(!info.cli_type.is_empty());
        assert!(!info.working_dir.is_empty());
        assert!(!info.created_at.is_empty());
        assert_eq!(info.status, SessionStatus::Running);
        assert!(info.exit_code.is_none());
    }
}
