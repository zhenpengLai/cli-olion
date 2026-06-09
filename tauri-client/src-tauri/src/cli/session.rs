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
use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc, RwLock};

/// 目录下的历史会话
#[derive(Debug, Clone, Serialize)]
pub struct DirectorySession {
    pub id: String,
    pub modified: String,
    pub summary: String,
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

/// 单个 CLI 会话的内部表示
struct CliSession {
    process: process::PtyProcess,
    _reader_handle: tokio::task::JoinHandle<()>,
    info: SessionInfo,
    output_tx: broadcast::Sender<String>,
    output_buffer: Arc<Mutex<Vec<u8>>>,
    /// 必须保持 PTY master 存活 (drop 会关闭 PTY)
    _master: Option<Arc<Mutex<Box<dyn portable_pty::MasterPty + Send>>>>,
}

/// CLI 会话管理器
pub struct CliManager {
    sessions: RwLock<HashMap<String, CliSession>>,
    cli_configs: RwLock<HashMap<String, CliConfig>>,
    /// 当前工作目录（可选，用于重定向到默认位置）
    default_working_dir: Mutex<PathBuf>,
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
            sessions: RwLock::new(HashMap::new()),
            cli_configs: RwLock::new(cli_configs),
            default_working_dir: Mutex::new(std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))),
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
        let (pty_tx, mut pty_rx) = mpsc::unbounded_channel::<String>();

        let args_refs: Vec<&str> = config.args.iter().map(|s| s.as_str()).collect();

        let (process, reader_handle) = process::spawn_pty(
            &config.executable,
            &args_refs,
            &work_dir,
            cols,
            rows,
            pty_tx,
        )?;

        // 桥接: mpsc → broadcast + buffer
        tokio::spawn(async move {
            while let Some(text) = pty_rx.recv().await {
                let _ = bcast_tx.send(text.clone());
                if let Ok(mut buf) = out_buf_clone.lock() {
                    buf.extend_from_slice(text.as_bytes());
                    // 限制缓冲区大小 1MB
                    if buf.len() > 1_000_000 {
                        let keep = buf.len() - 500_000;
                        *buf = buf[keep..].to_vec();
                    }
                }
            }
        });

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

        self.sessions.write().await.insert(session_id.clone(), session);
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
    pub async fn subscribe_output(
        &self,
        session_id: &str,
    ) -> Result<broadcast::Receiver<String>> {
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
        let config = self
            .get_cli_config(cli_type)
            .await
            .with_context(|| format!("Unknown CLI type: {}", cli_type))?;

        let session_id = uuid::Uuid::new_v4().to_string();
        let work_dir = match working_dir {
            Some(d) => d.to_path_buf(),
            None => self.default_working_dir.lock().unwrap().clone(),
        };

        // 使用 broadcast channel 支持多个订阅者
        let (output_tx, output_rx) = broadcast::channel::<String>(256);

        // PTY 输出 → mpsc → broadcast (桥接)
        let bcast_tx = output_tx.clone();
        let (pty_tx, mut pty_rx) = mpsc::unbounded_channel::<String>();
        let out_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let out_buf_clone = out_buf.clone();

        let mut all_args: Vec<String> = config.args.clone();
        // 注入 session-id (与我们的 session_id 一致，方便 JSONL 追踪)
        all_args.push("--session-id".into());
        all_args.push(session_id.clone());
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

        // 后台桥接: mpsc → broadcast + 写入缓冲区供 polling 读取
        let out_buf_writer = out_buf_clone.clone();
        let sid = session_id.clone();
        tokio::spawn(async move {
            tracing::info!("Bridge task started for session {}", sid);
            let mut msg_count = 0u64;
            while let Some(text) = pty_rx.recv().await {
                msg_count += 1;
                if msg_count <= 3 {
                    tracing::info!("Bridge recv msg#{} ({} bytes) for session {}: {:?}",
                        msg_count, text.len(), sid, &text[..text.len().min(100)]);
                }
                let _ = bcast_tx.send(text.clone());
                if let Ok(mut buf) = out_buf_writer.lock() {
                    buf.extend_from_slice(text.as_bytes());
                    if buf.len() > 1_000_000 {
                        let keep = buf.len() - 500_000;
                        *buf = buf[keep..].to_vec();
                    }
                }
            }
            tracing::info!("Bridge task ended for session {}, total msgs: {}", sid, msg_count);
        });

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

        self.sessions.write().await.insert(session_id.clone(), session);
        tracing::info!("Session {} created: {} (dir={} cols={} rows={})",
            session_id, config.name, info.working_dir, cols, rows);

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

        let resize_seq = format!("\x1b[8;{};{}t", rows, cols);
        let mut writer = session.process.writer.lock().unwrap();
        writer.write_all(resize_seq.as_bytes())?;
        Ok(())
    }

    /// 断开会话 (保留会话记录,可重新连接)
    pub async fn kill(&self, session_id: &str) -> Result<()> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;

        // Kill 子进程
        if let Ok(mut child) = session.process.child.lock() {
            let _ = child.kill();
        }
        drop(sessions);

        // 标记状态为 Exited
        let mut sessions = self.sessions.write().await;
        if let Some(s) = sessions.get_mut(session_id) {
            s.info.status = SessionStatus::Exited;
            s._master.as_ref().map(|_| ()); // keep master ref
        }
        tracing::info!("Session {} disconnected", session_id);
        Ok(())
    }

    /// 完全删除会话记录
    pub async fn remove(&self, session_id: &str) {
        let mut sessions = self.sessions.write().await;
        if let Some(mut s) = sessions.remove(session_id) {
            s._master.take();
            if let Ok(mut child) = s.process.child.lock() {
                let _ = child.kill();
            }
        }
        tracing::info!("Session {} removed", session_id);
    }

    /// 获取当前会话数
    pub async fn count(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// 读取会话缓冲的输出并清空 (polling 方式)
    pub async fn read_output(&self, session_id: &str) -> Result<Vec<u8>> {
        let sessions = self.sessions.read().await;
        let session = sessions
            .get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;

        let mut buf = session.output_buffer.lock().unwrap();
        let data = buf.clone();
        buf.clear();
        Ok(data)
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
        master: Arc<Mutex<Box<dyn portable_pty::MasterPty + Send>>>,
        work_dir: &std::path::Path,
        cli_type: &str,
        name: &str,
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
            process: process::PtyProcess { pid: 0, writer: writer.clone(), child },
            _reader_handle: tokio::spawn(async {}),
            info,
            output_tx,
            output_buffer: Arc::new(Mutex::new(Vec::new())),
            _master: Some(master),
        };
        self.sessions.write().await.insert(session_id.to_string(), session);
    }

    /// 重命名会话
    pub async fn rename(&self, session_id: &str, new_name: &str) -> Result<()> {
        let sessions = self.sessions.read().await;
        let _session = sessions.get(session_id)
            .with_context(|| format!("Session not found: {}", session_id))?;
        drop(sessions);
        let mut sessions = self.sessions.write().await;
        if let Some(s) = sessions.get_mut(session_id) {
            s.info.name = new_name.to_string();
        }
        Ok(())
    }

    /// 列出指定目录下的 Claude Code 历史会话
    pub async fn list_directory_sessions(&self, dir: &str) -> Vec<DirectorySession> {
        let mut results = Vec::new();
        let home = dirs_next::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        let sessions_base = home.join(".claude").join("projects");

        // Claude Code 编码路径: 字母数字保留, 其他全部替换为 -
        let encoded: String = dir
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        // 合并连续 -
        let encoded: String = encoded
            .chars()
            .fold(String::new(), |mut acc, c| {
                if c == '-' && acc.ends_with('-') { acc } else { acc.push(c); acc }
            });

        tracing::info!("Looking for sessions in: {}/{}", sessions_base.display(), encoded);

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
                                let modified = path.metadata().ok()
                                    .and_then(|m| m.modified().ok())
                                    .map(|t| {
                                        let d = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                                        chrono::DateTime::from_timestamp(d.as_secs() as i64, 0)
                                            .unwrap_or_default()
                                            .format("%Y-%m-%d %H:%M")
                                            .to_string()
                                    })
                                    .unwrap_or_default();
                                // 解析 JSONL 第一行获取摘要
                                let summary = std::fs::read_to_string(&path).ok()
                                    .and_then(|content| {
                                        content.lines().next()
                                            .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                                            .and_then(|v| v.get("message").cloned())
                                            .map(|msg| {
                                                let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("");
                                                let text = msg.get("content").map(|c| {
                                                    if let Some(arr) = c.as_array() {
                                                        arr.iter()
                                                            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
                                                            .collect::<Vec<_>>()
                                                            .join(" ")
                                                    } else { c.as_str().unwrap_or("").to_string() }
                                                }).unwrap_or_default();
                                                let preview = if text.len() > 60 { format!("{}...", &text[..60]) } else { text };
                                                format!("[{}] {}", role, preview)
                                            })
                                    })
                                    .unwrap_or_default();
                                results.push(DirectorySession { id: sid, modified, summary });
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
        // kill 仅标记 Exited, 会话保留用于重连
        assert_eq!(manager.count().await, 1);
        let info = manager.get(&session_id).await.unwrap();
        assert_eq!(info.status, SessionStatus::Exited);

        // remove 才彻底删除
        manager.remove(&session_id).await;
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
