//! 设备身份管理 Tauri Commands
//!
//! 提供设备 ID 生成/持久化、Token 存取、服务器地址存取。

use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// 获取或生成设备唯一 ID（UUID v4）
#[tauri::command]
pub async fn get_device_id(app: AppHandle) -> Result<String, String> {
    let store = app
        .store("device.json")
        .map_err(|e| format!("Failed to open store: {}", e))?;

    let device_id = store
        .get("device_id")
        .and_then(|v| v.as_str().map(|s| s.to_string()));

    match device_id {
        Some(id) => Ok(id),
        None => {
            let new_id = uuid::Uuid::new_v4().to_string();
            store.set(
                "device_id",
                serde_json::Value::String(new_id.clone()),
            );
            store.save().map_err(|e| format!("Failed to save store: {}", e))?;
            Ok(new_id)
        }
    }
}

/// 保存 JWT Token
#[tauri::command]
pub async fn save_token(app: AppHandle, token: String) -> Result<(), String> {
    let store = app
        .store("device.json")
        .map_err(|e| format!("Failed to open store: {}", e))?;

    store.set("token", serde_json::Value::String(token));
    store.save().map_err(|e| format!("Failed to save store: {}", e))?;
    Ok(())
}

/// 读取 JWT Token
#[tauri::command]
pub async fn get_token(app: AppHandle) -> Result<Option<String>, String> {
    let store = app
        .store("device.json")
        .map_err(|e| format!("Failed to open store: {}", e))?;

    Ok(store.get("token").and_then(|v| v.as_str().map(|s| s.to_string())))
}

/// 保存服务器地址
#[tauri::command]
pub async fn save_server_url(app: AppHandle, url: String) -> Result<(), String> {
    let store = app
        .store("device.json")
        .map_err(|e| format!("Failed to open store: {}", e))?;

    store.set("server_url", serde_json::Value::String(url));
    store.save().map_err(|e| format!("Failed to save store: {}", e))?;
    Ok(())
}

/// 读取服务器地址
#[tauri::command]
pub async fn get_server_url(app: AppHandle) -> Result<Option<String>, String> {
    let store = app
        .store("device.json")
        .map_err(|e| format!("Failed to open store: {}", e))?;

    Ok(store.get("server_url").and_then(|v| v.as_str().map(|s| s.to_string())))
}

#[cfg(test)]
mod tests {
    // Tauri commands 的测试需要完整的 Tauri runtime，
    // 在 Phase 1 中通过实际的 Tauri 应用验证。
    // 单元测试将在 Phase 2 中补充。
}
