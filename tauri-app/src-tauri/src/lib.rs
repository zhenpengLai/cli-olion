//! Tauri 控制端 (移动App) — Rust 后端入口
//!
//! 移动端相对轻量：主要依赖前端 JS 通过 WebSocket 与服务器通信。
//! Rust 端提供设备身份存储和基本的 Tauri 插件集成。

use tauri_plugin_store::StoreExt;

/// 保存服务器地址
#[tauri::command]
async fn save_server_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("server_url", serde_json::Value::String(url));
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

/// 获取服务器地址
#[tauri::command]
async fn get_server_url(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    Ok(store
        .get("server_url")
        .and_then(|v| v.as_str().map(|s| s.to_string())))
}

/// 保存 JWT Token
#[tauri::command]
async fn save_token(app: tauri::AppHandle, token: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("token", serde_json::Value::String(token));
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_websocket::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .invoke_handler(tauri::generate_handler![
            save_server_url,
            get_server_url,
            save_token,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
