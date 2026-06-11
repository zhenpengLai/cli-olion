//! 远程连接管理 Tauri Commands
//!
//! 提供启动/停止远程连接，以及连接状态查询的 IPC 接口。

use crate::remote::ws_client::{ConnectionStatus, RemoteClient, RemoteClientConfig};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::StoreExt;

/// 远程连接状态（Tauri State）
pub struct RemoteState {
    pub client: Arc<tokio::sync::RwLock<Option<Arc<RemoteClient>>>>,
    pub join_handle: Arc<tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
    pub status: Arc<tokio::sync::RwLock<ConnectionStatus>>,
    pub polling_handle: Arc<tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl RemoteState {
    pub fn new() -> Self {
        RemoteState {
            client: Arc::new(tokio::sync::RwLock::new(None)),
            join_handle: Arc::new(tokio::sync::Mutex::new(None)),
            status: Arc::new(tokio::sync::RwLock::new(ConnectionStatus::Disconnected)),
            polling_handle: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }
}

/// 启动远程连接
///
/// 从 store 读取 token、device_id、server_url，
/// 建立到公网服务器的 WSS 长连接。
#[tauri::command]
pub async fn start_remote_connection(
    app: AppHandle,
    remote_state: tauri::State<'_, RemoteState>,
    cli_state: tauri::State<'_, crate::CliState>,
) -> Result<(), String> {
    // 检查是否已连接
    {
        let status = remote_state.status.read().await;
        if matches!(
            *status,
            ConnectionStatus::Connected
                | ConnectionStatus::Connecting
                | ConnectionStatus::Reconnecting
        ) {
            return Err("远程连接已建立或正在连接中".into());
        }
    }

    if let Some(handle) = remote_state.join_handle.lock().await.take() {
        handle.abort();
    }
    if let Some(handle) = remote_state.polling_handle.lock().await.take() {
        handle.abort();
    }

    // 从 store 读取配置
    let store = app
        .store("device.json")
        .map_err(|e| format!("无法打开存储: {}", e))?;

    let token = store
        .get("token")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| "未找到登录令牌，请先登录".to_string())?;

    let device_id = store
        .get("device_id")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .ok_or_else(|| "未找到设备ID".to_string())?;

    let server_url = store
        .get("server_url")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "wss://localhost:3000/ws/device".to_string());

    // 将 HTTP URL 转为 WS URL
    let ws_url = server_url
        .replace("https://", "wss://")
        .replace("http://", "ws://");

    // 如果 URL 不以 /ws/device 结尾，追加
    let ws_url = if ws_url.ends_with("/ws/device") {
        ws_url
    } else if ws_url.ends_with('/') {
        format!("{}ws/device", ws_url)
    } else {
        format!("{}/ws/device", ws_url)
    };

    let config = RemoteClientConfig {
        server_url: ws_url,
        token,
        device_id,
        heartbeat_interval_secs: 30,
        reconnect_base_delay_secs: 1,
        reconnect_max_delay_secs: 60,
    };

    let cli_manager = cli_state.manager.clone();
    let status_arc = remote_state.status.clone();
    let client = RemoteClient::new(config, cli_manager, status_arc, app.clone());
    // 更新状态
    {
        let mut c = remote_state.client.write().await;
        *c = Some(Arc::new(client));
    }

    let client_ref = remote_state.client.clone();

    let handle = tokio::spawn(async move {
        // 从状态中获取客户端并启动连接
        let client_opt = client_ref.read().await;
        if let Some(client) = client_opt.as_ref() {
            client.connect().await;
        }
    });

    // 保存 join handle
    {
        let mut jh = remote_state.join_handle.lock().await;
        *jh = Some(handle);
    }

    // 启动状态轮询任务（通过 Tauri events 通知前端）
    let app_event = app.clone();
    let status_event = remote_state.status.clone();
    let poll_handle = tokio::spawn(async move {
        let mut last_status = ConnectionStatus::Disconnected;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let current = status_event.read().await.clone();
            if current != last_status {
                let _ = app_event.emit("remote-status-changed", &current);
                last_status = current;
            }
        }
    });
    // 保存轮询 handle 以便 stop 时终止
    {
        let mut ph = remote_state.polling_handle.lock().await;
        *ph = Some(poll_handle);
    }

    tracing::info!("Remote connection started");
    Ok(())
}

/// 停止远程连接
#[tauri::command]
pub async fn stop_remote_connection(
    remote_state: tauri::State<'_, RemoteState>,
) -> Result<(), String> {
    // 断开连接
    let client = remote_state.client.read().await;
    if let Some(c) = client.as_ref() {
        c.disconnect().await;
    }
    drop(client);

    // 取消 join handle
    let mut jh = remote_state.join_handle.lock().await;
    if let Some(handle) = jh.take() {
        handle.abort();
    }

    let mut c = remote_state.client.write().await;
    *c = None;

    // 停止状态轮询任务
    let mut ph = remote_state.polling_handle.lock().await;
    if let Some(handle) = ph.take() {
        handle.abort();
    }

    tracing::info!("Remote connection stopped");
    Ok(())
}

/// 获取远程连接状态
#[tauri::command]
pub async fn get_connection_status(
    remote_state: tauri::State<'_, RemoteState>,
) -> Result<String, String> {
    let status = remote_state.status.read().await;
    Ok(format!("{:?}", status))
}
