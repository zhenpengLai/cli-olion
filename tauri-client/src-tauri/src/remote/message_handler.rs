//! 消息处理器
//!
//! 处理服务器下发的 CLI 控制指令，调用本地 CliManager 执行。

use crate::cli::session::CliManager;
use serde_json::json;
use shared::rpc::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// 处理服务器下发的 JSON-RPC 指令
///
/// 支持的方法：
/// - `session/create` — 创建新的 CLI 会话
/// - `session/kill` — 终止指定会话
/// - `session/input` — 向会话发送输入
/// - `session/list` — 列出所有活跃会话
/// - `session/resize` — 调整终端尺寸
pub async fn handle_command(
    app: Option<&AppHandle>,
    cli_manager: &CliManager,
    _device_id: &str,
    _request_id: &str,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    match request.method.as_str() {
        "session/create" => handle_session_create(app, cli_manager, request).await,
        "session/kill" => handle_session_kill(cli_manager, request).await,
        "session/input" => handle_session_input(cli_manager, request).await,
        "session/list" => handle_session_list(cli_manager, request).await,
        "session/resize" => handle_session_resize(cli_manager, request).await,
        "session/output" => handle_session_output(cli_manager, request).await,
        "session/watch" => handle_session_watch(cli_manager, request).await,
        "session/unwatch" => handle_session_unwatch(cli_manager, request).await,
        "dir/history" => handle_dir_history(app, request).await,
        "dir/sessions" => handle_dir_sessions(cli_manager, request).await,
        _ => JsonRpcResponse::failure(request.id, JsonRpcError::method_not_found(&request.method)),
    }
}

async fn session_id_param<'a>(request: &'a JsonRpcRequest) -> Result<&'a str, JsonRpcResponse> {
    let params = request.params.as_ref().ok_or_else(|| {
        JsonRpcResponse::failure(request.id, JsonRpcError::invalid_params("Missing params"))
    })?;

    params["session_id"].as_str().ok_or_else(|| {
        JsonRpcResponse::failure(
            request.id,
            JsonRpcError::invalid_params("Missing session_id"),
        )
    })
}

async fn handle_session_watch(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let session_id = match session_id_param(request).await {
        Ok(session_id) => session_id,
        Err(resp) => return resp,
    };

    match cli_manager.watch_remote_output(session_id).await {
        Ok(()) => JsonRpcResponse::success(request.id, json!(null)),
        Err(_) => JsonRpcResponse::failure(request.id, JsonRpcError::session_not_found(session_id)),
    }
}

async fn handle_session_unwatch(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let session_id = match session_id_param(request).await {
        Ok(session_id) => session_id,
        Err(resp) => return resp,
    };

    cli_manager.unwatch_remote_output(session_id).await;
    JsonRpcResponse::success(request.id, json!(null))
}

fn read_dir_history(app: &AppHandle) -> Result<Vec<String>, String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    let history: Vec<String> = store
        .get("dir_history")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    Ok(history)
}

fn add_dir_history(app: &AppHandle, dir: &str) -> Result<(), String> {
    if dir.trim().is_empty() || dir == "." {
        return Ok(());
    }

    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    let mut history: Vec<String> = store
        .get("dir_history")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    history.retain(|item| item != dir);
    history.insert(0, dir.to_string());
    history.truncate(20);

    store.set(
        "dir_history",
        serde_json::to_value(&history).unwrap_or_default(),
    );
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

/// 处理 session/create 指令
async fn handle_session_create(
    app: Option<&AppHandle>,
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            );
        }
    };

    let cli_type = params["cli_type"].as_str().unwrap_or("shell");
    let working_dir = params["working_dir"].as_str().map(|s| s.to_string());
    let requested_cols = params["cols"].as_u64().unwrap_or(80) as u16;
    let requested_rows = params["rows"].as_u64().unwrap_or(24) as u16;
    let cols = if matches!(cli_type, "claude" | "codex") {
        120
    } else {
        requested_cols
    };
    let rows = if matches!(cli_type, "claude" | "codex") {
        40
    } else {
        requested_rows
    };
    let extra_args = params
        .get("extra_args")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let session_name = params
        .get("session_name")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let work_dir = working_dir.as_ref().map(|d| std::path::Path::new(d));

    match cli_manager
        .create_with_extra_args(cli_type, work_dir, cols, rows, extra_args)
        .await
    {
        Ok(session_id) => {
            if let Some(name) = session_name.as_deref() {
                let _ = cli_manager.rename(&session_id, name).await;
            }
            if let (Some(app), Some(dir)) = (app, working_dir.as_deref()) {
                let _ = add_dir_history(app, dir);
            }
            tracing::info!("Remote session created: {}", session_id);
            JsonRpcResponse::success(request.id, json!({ "session_id": session_id }))
        }
        Err(e) => {
            tracing::error!("Failed to create session: {}", e);
            JsonRpcResponse::failure(
                request.id,
                JsonRpcError {
                    code: JsonRpcError::CLI_START_FAILED,
                    message: format!("Failed to create session: {}", e),
                    data: None,
                },
            )
        }
    }
}

/// 处理 dir/history — 读取被控端保存的工作目录历史。
async fn handle_dir_history(app: Option<&AppHandle>, request: &JsonRpcRequest) -> JsonRpcResponse {
    let Some(app) = app else {
        return JsonRpcResponse::failure(
            request.id,
            JsonRpcError::internal_error("App handle is unavailable"),
        );
    };

    match read_dir_history(app) {
        Ok(history) => JsonRpcResponse::success(request.id, json!(history)),
        Err(e) => JsonRpcResponse::failure(
            request.id,
            JsonRpcError::internal_error(&format!("Failed to read directory history: {}", e)),
        ),
    }
}

/// 处理 session/kill 指令
async fn handle_session_kill(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            );
        }
    };

    let session_id = match params["session_id"].as_str() {
        Some(s) => s,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing session_id"),
            );
        }
    };

    match cli_manager.kill(session_id).await {
        Ok(()) => JsonRpcResponse::success(request.id, json!(null)),
        Err(_e) => {
            JsonRpcResponse::failure(request.id, JsonRpcError::session_not_found(session_id))
        }
    }
}

/// 处理 session/input 指令
async fn handle_session_input(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            );
        }
    };

    let session_id = match params["session_id"].as_str() {
        Some(s) => s,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing session_id"),
            );
        }
    };

    let data = match params["data"].as_str() {
        Some(d) => d,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing data"),
            );
        }
    };

    match cli_manager.send_input(session_id, data).await {
        Ok(()) => JsonRpcResponse::success(request.id, json!(null)),
        Err(e) => JsonRpcResponse::failure(
            request.id,
            JsonRpcError::internal_error(&format!("Failed to send input: {}", e)),
        ),
    }
}

/// 处理 session/list 指令
async fn handle_session_list(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let sessions = cli_manager.list().await;
    let sessions_json: Vec<serde_json::Value> = sessions
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "cli_type": s.cli_type,
                "status": s.status,
                "working_dir": s.working_dir,
                "created_at": s.created_at,
                "exit_code": s.exit_code,
            })
        })
        .collect();

    JsonRpcResponse::success(request.id, json!(sessions_json))
}

/// 处理 session/resize 指令
async fn handle_session_resize(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            );
        }
    };

    let session_id = match params["session_id"].as_str() {
        Some(s) => s,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing session_id"),
            );
        }
    };

    let cols = params["cols"].as_u64().unwrap_or(80) as u16;
    let rows = params["rows"].as_u64().unwrap_or(24) as u16;

    match cli_manager.resize(session_id, cols, rows).await {
        Ok(()) => JsonRpcResponse::success(request.id, json!(null)),
        Err(e) => JsonRpcResponse::failure(
            request.id,
            JsonRpcError::internal_error(&format!("Failed to resize: {}", e)),
        ),
    }
}

/// 处理 session/output — 历史走 base64 响应通道, 避免与 global_event_tx 实时流交叠
/// 参考 ttyd: 历史回放与实时输出分离, 移动端先 reset 终端再写入历史, 最后刷新缓存帧
async fn handle_session_output(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            )
        }
    };
    let session_id = match params["session_id"].as_str() {
        Some(s) => s,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing session_id"),
            )
        }
    };
    match cli_manager.read_output(session_id).await {
        Ok(data) => {
            let total = data.len();
            let b64 = base64_encode(&data);
            tracing::info!(
                "session/output {} returned {} bytes (base64)",
                session_id,
                total
            );
            JsonRpcResponse::success(request.id, json!({"data": b64, "total_bytes": total}))
        }
        Err(e) => {
            tracing::warn!("session/output {} failed: {:?}", session_id, e);
            JsonRpcResponse::failure(request.id, JsonRpcError::session_not_found(session_id))
        }
    }
}

/// 处理 dir/sessions — 列出目录下的历史会话
async fn handle_dir_sessions(
    cli_manager: &CliManager,
    request: &JsonRpcRequest,
) -> JsonRpcResponse {
    let params = match &request.params {
        Some(p) => p,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing params"),
            )
        }
    };
    let dir = match params.get("directory").and_then(|v| v.as_str()) {
        Some(d) => d,
        None => {
            return JsonRpcResponse::failure(
                request.id,
                JsonRpcError::invalid_params("Missing directory"),
            )
        }
    };
    let cli_type = params
        .get("cli_type")
        .and_then(|v| v.as_str())
        .unwrap_or("claude");

    let sessions = cli_manager
        .list_directory_sessions_for_cli(dir, cli_type)
        .await;
    let result: Vec<serde_json::Value> = sessions
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "modified": s.modified,
                "summary": s.summary,
                "cli_type": s.cli_type,
            })
        })
        .collect();
    JsonRpcResponse::success(request.id, json!(result))
}

fn base64_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_handler_unknown_method() {
        let manager = CliManager::new();
        let req = JsonRpcRequest::new(1, "unknown/method", None);

        let resp = handle_command(None, &manager, "dev-1", "req-1", &req).await;
        assert!(resp.error.is_some());
        assert_eq!(resp.error.unwrap().code, JsonRpcError::METHOD_NOT_FOUND);
    }

    #[tokio::test]
    async fn test_handler_session_list_empty() {
        let manager = CliManager::new();
        let req = JsonRpcRequest::new(1, "session/list", None);

        let resp = handle_command(None, &manager, "dev-1", "req-2", &req).await;
        assert!(resp.error.is_none());
        assert!(resp.result.is_some());
        // 空列表
        let result = resp.result.unwrap();
        assert!(result.as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_handler_session_create_missing_params() {
        let manager = CliManager::new();
        let req = JsonRpcRequest::new(1, "session/create", None);

        let resp = handle_command(None, &manager, "dev-1", "req-3", &req).await;
        assert!(resp.error.is_some());
        assert_eq!(resp.error.unwrap().code, JsonRpcError::INVALID_PARAMS);
    }

    #[tokio::test]
    async fn test_handler_session_create_with_params() {
        let manager = CliManager::new();
        let req = JsonRpcRequest::new(
            1,
            "session/create",
            Some(json!({
                "cli_type": "shell",
                "cols": 80,
                "rows": 24
            })),
        );

        let resp = handle_command(None, &manager, "dev-1", "req-4", &req).await;
        // 应该成功创建
        assert!(resp.error.is_none(), "Error: {:?}", resp.error);
        assert!(resp.result.is_some());
        let session_id = resp.result.unwrap()["session_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(!session_id.is_empty());

        // 验证列表
        let req_list = JsonRpcRequest::new(2, "session/list", None);
        let resp_list = handle_command(None, &manager, "dev-1", "req-5", &req_list).await;
        let sessions = resp_list.result.unwrap();
        assert_eq!(sessions.as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_session_kill_nonexistent() {
        let manager = CliManager::new();
        let req = JsonRpcRequest::new(
            1,
            "session/kill",
            Some(json!({ "session_id": "nonexistent" })),
        );

        let resp = handle_command(None, &manager, "dev-1", "req-6", &req).await;
        assert!(resp.error.is_some());
        assert_eq!(resp.error.unwrap().code, JsonRpcError::SESSION_NOT_FOUND);
    }
}
