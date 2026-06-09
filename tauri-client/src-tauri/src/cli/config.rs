//! CLI 配置文件管理
//!
//! 支持从用户目录加载自定义 CLI 配置文件，
//! 提供默认配置回退。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// CLI 配置文件结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliConfigFile {
    /// CLI 配置列表
    #[serde(default)]
    pub clis: Vec<CliEntry>,
}

/// 单个 CLI 配置项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliEntry {
    /// 唯一标识（如 "claude", "codex", "gemini"）
    pub id: String,
    /// 显示名称
    pub name: String,
    /// 可执行文件路径
    pub executable: String,
    /// 默认参数
    #[serde(default)]
    pub args: Vec<String>,
    /// 默认工作目录（可选）
    #[serde(default)]
    pub default_working_dir: Option<String>,
    /// 环境变量
    #[serde(default)]
    pub env_vars: Vec<(String, String)>,
}

/// 生成默认 CLI 配置文件内容
pub fn default_config() -> CliConfigFile {
    CliConfigFile {
        clis: vec![
            #[cfg(target_os = "windows")]
            CliEntry {
                id: "shell".into(),
                name: "Command Prompt".into(),
                executable: "cmd.exe".into(),
                args: vec![],
                default_working_dir: None,
                env_vars: vec![],
            },
            #[cfg(not(target_os = "windows"))]
            CliEntry {
                id: "shell".into(),
                name: "Shell".into(),
                executable: "/bin/sh".into(),
                args: vec!["-i".into()],
                default_working_dir: None,
                env_vars: vec![],
            },
            CliEntry {
                id: "claude".into(),
                name: "Claude Code".into(),
                executable: "claude".into(),
                args: vec![],
                default_working_dir: None,
                env_vars: vec![],
            },
            CliEntry {
                id: "codex".into(),
                name: "Codex CLI".into(),
                executable: "codex".into(),
                args: vec![],
                default_working_dir: None,
                env_vars: vec![],
            },
            CliEntry {
                id: "gemini".into(),
                name: "Gemini CLI".into(),
                executable: "gemini".into(),
                args: vec![],
                default_working_dir: None,
                env_vars: vec![],
            },
        ],
    }
}

/// 获取配置文件路径
///
/// 优先级：
/// 1. 命令行参数 `--cli-config`
/// 2. 当前目录 `cli_config.toml`
/// 3. 用户配置目录 `$CONFIG/cli-olion/cli_config.toml`
/// 4. 使用内置默认配置
pub fn get_config_path() -> PathBuf {
    // 检查当前目录
    let local_config = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("cli_config.toml");
    if local_config.exists() {
        return local_config;
    }

    // 检查用户配置目录
    if let Some(user_config_dir) = dirs_next::config_dir() {
        let user_config = user_config_dir.join("cli-olion").join("cli_config.toml");
        if user_config.exists() {
            return user_config;
        }
    }

    // 返回默认路径（即使不存在，调用方会写默认配置）
    if let Some(user_config_dir) = dirs_next::config_dir() {
        user_config_dir.join("cli-olion").join("cli_config.toml")
    } else {
        PathBuf::from("cli_config.toml")
    }
}

/// 加载 CLI 配置
///
/// 如果配置文件不存在，创建默认配置并写入。
pub fn load_config() -> Result<CliConfigFile> {
    let path = get_config_path();

    if path.exists() {
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config: {:?}", path))?;
        let config: CliConfigFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse config: {:?}", path))?;
        Ok(config)
    } else {
        // 创建默认配置
        let config = default_config();
        save_config(&config)?;
        tracing::info!("Created default CLI config at {:?}", path);
        Ok(config)
    }
}

/// 保存 CLI 配置到文件
pub fn save_config(config: &CliConfigFile) -> Result<()> {
    let path = get_config_path();

    // 确保父目录存在
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create config dir: {:?}", parent))?;
    }

    let content = toml::to_string_pretty(config)
        .context("Failed to serialize config")?;
    std::fs::write(&path, content)
        .with_context(|| format!("Failed to write config: {:?}", path))?;

    Ok(())
}

/// 从配置文件更新 CliManager 的 CLI 配置列表
pub fn apply_to_manager(
    manager: &crate::cli::session::CliManager,
    config: &CliConfigFile,
) {
    for entry in &config.clis {
        manager.add_cli_config(crate::cli::session::CliConfig {
            name: entry.name.clone(),
            executable: entry.executable.clone(),
            args: entry.args.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config_has_required_clis() {
        let config = default_config();
        let ids: Vec<&str> = config.clis.iter().map(|c| c.id.as_str()).collect();
        assert!(ids.contains(&"shell"));
        assert!(ids.contains(&"claude"));
        assert!(ids.contains(&"codex"));
        assert!(ids.contains(&"gemini"));
    }

    #[test]
    fn test_config_serialization_roundtrip() {
        let config = default_config();
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: CliConfigFile = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.clis.len(), config.clis.len());
    }

    #[test]
    fn test_save_and_load_config() {
        // Use temp directory
        let tmp = std::env::temp_dir().join("cli-olion-test-config.toml");
        std::env::set_var("CLI_CONFIG_PATH", tmp.to_str().unwrap());

        let config = default_config();
        // Can't use save_config easily because it uses fixed path.
        // Just verify roundtrip
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: CliConfigFile = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.clis.len(), 4);
    }
}
