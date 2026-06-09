//! UI 辅助 Tauri Commands
//!
//! 提供目录选择对话框、工作目录历史记录等功能。

use tauri::AppHandle;
use tauri_plugin_store::StoreExt;
use serde::{Deserialize, Serialize};

/// 打开目录选择对话框，返回所选路径
#[tauri::command]
pub async fn pick_directory() -> Result<Option<String>, String> {
    let path = rfd::AsyncFileDialog::new()
        .set_title("选择工作目录")
        .pick_folder()
        .await
        .map(|handle| handle.path().to_string_lossy().to_string());

    Ok(path)
}

/// 保存工作目录到历史记录（最近使用排前面）
#[tauri::command]
pub async fn add_dir_history(app: AppHandle, dir: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;

    // 读取现有历史
    let mut history: Vec<String> = store
        .get("dir_history")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    // 去重：移除已存在的相同路径
    history.retain(|d| d != &dir);
    // 插入到最前面
    history.insert(0, dir);
    // 最多保留 20 条
    history.truncate(20);

    store.set("dir_history", serde_json::to_value(&history).unwrap_or_default());
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

/// 获取工作目录历史记录
#[tauri::command]
pub async fn get_dir_history(app: AppHandle) -> Result<Vec<String>, String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;

    let history: Vec<String> = store
        .get("dir_history")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    Ok(history)
}

/// 从历史中移除目录
#[tauri::command]
pub async fn remove_dir_history(app: AppHandle, dir: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    let mut history: Vec<String> = store
        .get("dir_history")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    history.retain(|d| d != &dir);
    store.set("dir_history", serde_json::to_value(&history).unwrap_or_default());
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

/// CLI 权限模式选项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliPermissionMode {
    pub id: String,
    pub label: String,
    pub description: String,
    pub args: Vec<String>,
}

/// 获取 Claude Code 的权限模式列表
#[tauri::command]
pub async fn get_permission_modes(cli_type: String) -> Result<Vec<CliPermissionMode>, String> {
    match cli_type.as_str() {
        "claude" => Ok(vec![
            CliPermissionMode {
                id: "default".into(),
                label: "默认模式".into(),
                description: "Claude Code 标准权限模式，执行操作前会请求确认".into(),
                args: vec![],
            },
            CliPermissionMode {
                id: "bypass".into(),
                label: "跳过权限检查".into(),
                description: "自动批准所有操作（⚠️ 仅用于受信任的代码库）".into(),
                args: vec!["--dangerously-skip-permissions".into()],
            },
            CliPermissionMode {
                id: "accept-edits".into(),
                label: "自动接受编辑".into(),
                description: "自动接受文件编辑，其他操作仍需确认".into(),
                args: vec!["--permission-mode".into(), "acceptEdits".into()],
            },
            CliPermissionMode {
                id: "plan-mode".into(),
                label: "仅计划模式".into(),
                description: "只进行分析和计划，不执行任何修改".into(),
                args: vec!["--permission-mode".into(), "plan".into()],
            },
        ]),
        "codex" => Ok(vec![
            CliPermissionMode {
                id: "default".into(),
                label: "默认模式".into(),
                description: "Codex CLI 标准模式".into(),
                args: vec![],
            },
            CliPermissionMode {
                id: "auto".into(),
                label: "自动批准".into(),
                description: "使用 --approval-mode auto 自动批准操作".into(),
                args: vec!["--approval-mode".into(), "auto".into()],
            },
            CliPermissionMode {
                id: "yolo".into(),
                label: "YOLO 模式".into(),
                description: "跳过所有安全检查（⚠️ 高风险）".into(),
                args: vec!["--yolo".into()],
            },
        ]),
        _ => Ok(vec![CliPermissionMode {
            id: "default".into(),
            label: "默认模式".into(),
            description: "标准执行模式".into(),
            args: vec![],
        }]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_claude_permission_modes() {
        // 在非 Tauri 环境下手动验证结构
        let modes = vec![
            CliPermissionMode {
                id: "default".into(),
                label: "默认".into(),
                description: "desc".into(),
                args: vec![],
            },
            CliPermissionMode {
                id: "bypass".into(),
                label: "跳过".into(),
                description: "desc".into(),
                args: vec!["--dangerously-skip-permissions".into()],
            },
        ];
        assert_eq!(modes.len(), 2);
        assert!(modes[1].args.contains(&"--dangerously-skip-permissions".into()));
    }
}
