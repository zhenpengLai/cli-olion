//! CLI 会话管理器
//!
//! Phase 2 实现完整的会话生命周期管理。

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

/// CLI 配置
#[derive(Debug, Clone)]
pub struct CliConfig {
    pub name: String,
    pub executable: String,
    pub args: Vec<String>,
}

/// CLI 会话管理器
pub struct CliManager {
    pub sessions: Arc<Mutex<HashMap<String, ()>>>,
    pub cli_configs: HashMap<String, CliConfig>,
}

impl CliManager {
    /// 创建新的会话管理器（含默认 CLI 配置）
    pub fn new() -> Self {
        let mut cli_configs = HashMap::new();

        cli_configs.insert("claude".into(), CliConfig {
            name: "Claude Code".into(),
            executable: "claude".into(),
            args: vec![],
        });

        cli_configs.insert("codex".into(), CliConfig {
            name: "Codex CLI".into(),
            executable: "codex".into(),
            args: vec![],
        });

        cli_configs.insert("gemini".into(), CliConfig {
            name: "Gemini CLI".into(),
            executable: "gemini".into(),
            args: vec![],
        });

        CliManager {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            cli_configs,
        }
    }
}
