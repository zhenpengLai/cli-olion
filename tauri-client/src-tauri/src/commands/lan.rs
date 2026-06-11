use crate::cli::session::SessionInfo;
use crate::remote::message_handler;
use crate::CliState;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::protocol::OuterMessage;
use shared::rpc::{JsonRpcRequest, JsonRpcResponse};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

const LAN_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const LAN_CHANNEL_CAPACITY: usize = 512;
const LAN_FRAME_OUTPUT: u8 = 0x01;
const LAN_FRAME_HISTORY_REQUEST: u8 = 0x02;
const LAN_FRAME_HISTORY_CHUNK: u8 = 0x03;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LanHostStatus {
    Stopped,
    Running,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LanClientStatus {
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanPeerInfo {
    pub id: String,
    pub name: String,
    pub addr: String,
    pub connected_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanHostInfo {
    pub status: LanHostStatus,
    pub bind_addr: Option<String>,
    pub access_code: Option<String>,
    pub peers: Vec<LanPeerInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanClientInfo {
    pub status: LanClientStatus,
    pub server_url: Option<String>,
    pub client_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanSessionInfo {
    pub peer_id: String,
    pub peer_name: String,
    #[serde(flatten)]
    pub session: SessionInfo,
}

#[derive(Debug, Clone, Deserialize)]
struct RemoteSessionInfo {
    id: String,
    name: String,
    cli_type: String,
    status: crate::cli::session::SessionStatus,
    working_dir: String,
    created_at: String,
    exit_code: Option<i32>,
}

impl From<RemoteSessionInfo> for SessionInfo {
    fn from(value: RemoteSessionInfo) -> Self {
        SessionInfo {
            id: value.id,
            name: value.name,
            cli_type: value.cli_type,
            status: value.status,
            working_dir: value.working_dir,
            created_at: value.created_at,
            exit_code: value.exit_code,
        }
    }
}

#[derive(Debug, Deserialize)]
struct LanConnectParams {
    access_code: String,
    name: Option<String>,
}

#[derive(Clone)]
struct LanServerAppState {
    access_code: String,
    peers: Arc<RwLock<HashMap<String, LanPeer>>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<JsonRpcResponse>>>>,
    streams: Arc<RwLock<HashMap<String, Vec<Channel<Vec<u8>>>>>>,
    app: AppHandle,
}

#[derive(Clone)]
struct LanPeer {
    info: LanPeerInfo,
    tx: mpsc::Sender<LanOutgoing>,
}

enum LanOutgoing {
    Text(OuterMessage),
    Binary(Vec<u8>),
}

pub struct LanState {
    host: Arc<RwLock<LanHostRuntime>>,
    client: Arc<RwLock<LanClientRuntime>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<JsonRpcResponse>>>>,
    streams: Arc<RwLock<HashMap<String, Vec<Channel<Vec<u8>>>>>>,
}

struct LanHostRuntime {
    status: LanHostStatus,
    bind_addr: Option<String>,
    access_code: Option<String>,
    peers: Arc<RwLock<HashMap<String, LanPeer>>>,
    handle: Option<tokio::task::JoinHandle<()>>,
}

struct LanClientRuntime {
    status: LanClientStatus,
    server_url: Option<String>,
    client_name: String,
    handle: Option<tokio::task::JoinHandle<()>>,
    cancel_tx: Option<tokio::sync::watch::Sender<bool>>,
}

impl LanState {
    pub fn new() -> Self {
        let streams = Arc::new(RwLock::new(HashMap::new()));
        LanState {
            host: Arc::new(RwLock::new(LanHostRuntime {
                status: LanHostStatus::Stopped,
                bind_addr: None,
                access_code: None,
                peers: Arc::new(RwLock::new(HashMap::new())),
                handle: None,
            })),
            client: Arc::new(RwLock::new(LanClientRuntime {
                status: LanClientStatus::Disconnected,
                server_url: None,
                client_name: std::env::var("COMPUTERNAME")
                    .or_else(|_| std::env::var("HOSTNAME"))
                    .unwrap_or_else(|_| "Desktop".to_string()),
                handle: None,
                cancel_tx: None,
            })),
            pending: Arc::new(Mutex::new(HashMap::new())),
            streams,
        }
    }
}

#[tauri::command]
pub async fn start_lan_host(
    app: AppHandle,
    lan_state: tauri::State<'_, LanState>,
    bind_addr: Option<String>,
    access_code: Option<String>,
) -> Result<LanHostInfo, String> {
    let bind_addr = bind_addr.unwrap_or_else(|| "0.0.0.0:4317".to_string());
    let access_code =
        access_code.unwrap_or_else(|| uuid::Uuid::new_v4().to_string().chars().take(8).collect());

    {
        let mut client = lan_state.client.write().await;
        if let Some(cancel) = client.cancel_tx.take() {
            let _ = cancel.send(true);
        }
        if let Some(handle) = client.handle.take() {
            handle.abort();
        }
        client.status = LanClientStatus::Disconnected;
        client.server_url = None;
    }

    let mut host = lan_state.host.write().await;
    if matches!(host.status, LanHostStatus::Running) {
        return Ok(host_info(&host).await);
    }

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| format!("启动 LAN 服务失败: {}", e))?;
    let actual_addr = listener
        .local_addr()
        .map(|addr| addr.to_string())
        .unwrap_or(bind_addr);

    let peers = host.peers.clone();
    peers.write().await.clear();
    let server_state = LanServerAppState {
        access_code: access_code.clone(),
        peers: peers.clone(),
        pending: lan_state.pending.clone(),
        streams: lan_state.streams.clone(),
        app: app.clone(),
    };

    let app_router = Router::new()
        .route("/ws/lan", get(lan_ws_handler))
        .with_state(server_state);
    let handle = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app_router).await {
            tracing::warn!("LAN host stopped: {}", e);
        }
    });

    host.status = LanHostStatus::Running;
    host.bind_addr = Some(actual_addr);
    host.access_code = Some(access_code);
    host.handle = Some(handle);
    Ok(host_info(&host).await)
}

#[tauri::command]
pub async fn stop_lan_host(lan_state: tauri::State<'_, LanState>) -> Result<LanHostInfo, String> {
    let mut host = lan_state.host.write().await;
    if let Some(handle) = host.handle.take() {
        handle.abort();
    }
    host.peers.write().await.clear();
    lan_state.pending.lock().await.clear();
    lan_state.streams.write().await.clear();
    host.status = LanHostStatus::Stopped;
    host.bind_addr = None;
    host.access_code = None;
    Ok(host_info(&host).await)
}

#[tauri::command]
pub async fn get_lan_host_info(
    lan_state: tauri::State<'_, LanState>,
) -> Result<LanHostInfo, String> {
    let host = lan_state.host.read().await;
    Ok(host_info(&host).await)
}

#[tauri::command]
pub async fn connect_lan_client(
    app: AppHandle,
    lan_state: tauri::State<'_, LanState>,
    cli_state: tauri::State<'_, CliState>,
    server_url: String,
    access_code: String,
    client_name: Option<String>,
) -> Result<LanClientInfo, String> {
    {
        let mut host = lan_state.host.write().await;
        if let Some(handle) = host.handle.take() {
            handle.abort();
        }
        host.peers.write().await.clear();
        lan_state.pending.lock().await.clear();
        lan_state.streams.write().await.clear();
        host.status = LanHostStatus::Stopped;
        host.bind_addr = None;
        host.access_code = None;
    }

    let mut client = lan_state.client.write().await;
    if let Some(handle) = client.handle.take() {
        handle.abort();
    }
    if let Some(cancel) = client.cancel_tx.take() {
        let _ = cancel.send(true);
    }

    let name = client_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| client.client_name.clone());
    let url = normalize_lan_ws_url(&server_url, &access_code, &name);
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let status = lan_state.client.clone();
    let manager = cli_state.manager.clone();
    let app_handle = app.clone();
    let url_for_task = url.clone();

    client.status = LanClientStatus::Connecting;
    client.server_url = Some(server_url);
    client.client_name = name;
    client.cancel_tx = Some(cancel_tx);
    client.handle = Some(tokio::spawn(async move {
        run_lan_client(url_for_task, app_handle, manager, status, cancel_rx).await;
    }));

    Ok(client_info(&client))
}

#[tauri::command]
pub async fn disconnect_lan_client(
    lan_state: tauri::State<'_, LanState>,
) -> Result<LanClientInfo, String> {
    let mut client = lan_state.client.write().await;
    if let Some(cancel) = client.cancel_tx.take() {
        let _ = cancel.send(true);
    }
    if let Some(handle) = client.handle.take() {
        handle.abort();
    }
    client.status = LanClientStatus::Disconnected;
    Ok(client_info(&client))
}

#[tauri::command]
pub async fn get_lan_client_info(
    lan_state: tauri::State<'_, LanState>,
) -> Result<LanClientInfo, String> {
    let client = lan_state.client.read().await;
    Ok(client_info(&client))
}

#[tauri::command]
pub async fn list_lan_sessions(
    lan_state: tauri::State<'_, LanState>,
) -> Result<Vec<LanSessionInfo>, String> {
    let peers = {
        let host = lan_state.host.read().await;
        let peers_guard = host.peers.read().await;
        peers_guard.values().cloned().collect::<Vec<_>>()
    };
    let mut all = Vec::new();
    for peer in peers {
        let resp = send_peer_request(&lan_state.pending, &peer, "session/list", None).await?;
        if let Some(result) = resp.result {
            let sessions: Vec<RemoteSessionInfo> =
                serde_json::from_value(result).map_err(|e| e.to_string())?;
            all.extend(sessions.into_iter().map(|session| LanSessionInfo {
                peer_id: peer.info.id.clone(),
                peer_name: peer.info.name.clone(),
                session: session.into(),
            }));
        }
    }
    Ok(all)
}

#[tauri::command]
pub async fn lan_send_input(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
    data: String,
) -> Result<(), String> {
    let peer = find_peer(&lan_state, &peer_id).await?;
    let resp = send_peer_request(
        &lan_state.pending,
        &peer,
        "session/input",
        Some(json!({ "session_id": session_id, "data": data })),
    )
    .await?;
    rpc_unit(resp)
}

#[tauri::command]
pub async fn lan_resize_session(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let peer = find_peer(&lan_state, &peer_id).await?;
    let resp = send_peer_request(
        &lan_state.pending,
        &peer,
        "session/resize",
        Some(json!({ "session_id": session_id, "cols": cols, "rows": rows })),
    )
    .await?;
    rpc_unit(resp)
}

#[tauri::command]
pub async fn lan_watch_session(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
) -> Result<(), String> {
    let peer = find_peer(&lan_state, &peer_id).await?;
    rpc_unit(
        send_peer_request(
            &lan_state.pending,
            &peer,
            "session/watch",
            Some(json!({ "session_id": session_id })),
        )
        .await?,
    )
}

#[tauri::command]
pub async fn lan_unwatch_session(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
) -> Result<(), String> {
    let peer = find_peer(&lan_state, &peer_id).await?;
    rpc_unit(
        send_peer_request(
            &lan_state.pending,
            &peer,
            "session/unwatch",
            Some(json!({ "session_id": session_id })),
        )
        .await?,
    )
}

#[tauri::command]
pub async fn lan_replay_session_history(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
) -> Result<(), String> {
    let peer = find_peer(&lan_state, &peer_id).await?;
    let request_id = uuid::Uuid::new_v4().to_string();
    let frame = encode_lan_binary_frame(LAN_FRAME_HISTORY_REQUEST, &request_id, &session_id, &[]);
    peer.tx
        .send(LanOutgoing::Binary(frame))
        .await
        .map_err(|_| "LAN 客户端已断开".to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn stream_lan_session_output(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
    on_data: Channel<Vec<u8>>,
) -> Result<String, String> {
    let stream_id = uuid::Uuid::new_v4().to_string();
    let key = lan_stream_key(&peer_id, &session_id, &stream_id);
    lan_state
        .streams
        .write()
        .await
        .entry(key)
        .or_default()
        .push(on_data);
    Ok(stream_id)
}

#[tauri::command]
pub async fn stop_lan_session_output_stream(
    lan_state: tauri::State<'_, LanState>,
    peer_id: String,
    session_id: String,
    stream_id: String,
) -> Result<(), String> {
    let key = lan_stream_key(&peer_id, &session_id, &stream_id);
    lan_state.streams.write().await.remove(&key);
    Ok(())
}

async fn lan_ws_handler(
    ws: WebSocketUpgrade,
    Query(params): Query<LanConnectParams>,
    State(state): State<LanServerAppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_lan_peer(socket, params, state))
}

async fn handle_lan_peer(socket: WebSocket, params: LanConnectParams, state: LanServerAppState) {
    if params.access_code != state.access_code {
        return;
    }

    let peer_id = uuid::Uuid::new_v4().to_string();
    let peer_name = params.name.unwrap_or_else(|| "LAN Client".to_string());
    let info = LanPeerInfo {
        id: peer_id.clone(),
        name: peer_name,
        addr: "lan".to_string(),
        connected_at: chrono::Utc::now().to_rfc3339(),
    };
    let (tx, mut rx) = mpsc::channel::<LanOutgoing>(LAN_CHANNEL_CAPACITY);
    state.peers.write().await.insert(
        peer_id.clone(),
        LanPeer {
            info: info.clone(),
            tx,
        },
    );
    let _ = state.app.emit("lan-peers-changed", ());

    let (mut ws_sender, mut ws_receiver) = socket.split();
    let mut send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            match msg {
                LanOutgoing::Text(msg) => {
                    if let Ok(json) = msg.to_json() {
                        if ws_sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
                LanOutgoing::Binary(frame) => {
                    if ws_sender.send(Message::Binary(frame.into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let pending_peers = state.peers.clone();
    let pending_responses = state.pending.clone();
    let stream_channels = state.streams.clone();
    let app = state.app.clone();
    let peer_for_recv = peer_id.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(item) = ws_receiver.next().await {
            match item {
                Ok(Message::Text(text)) => match OuterMessage::from_json(&text) {
                    Ok(OuterMessage::Response {
                        request_id,
                        payload,
                    }) => {
                        let key = pending_key(&peer_for_recv, &request_id);
                        if let Some(tx) = pending_responses.lock().await.remove(&key) {
                            let _ = tx.send(payload);
                        }
                    }
                    Ok(OuterMessage::Ping) => {}
                    _ => {}
                },
                Ok(Message::Binary(data)) => {
                    if let Some((frame_type, _request_id, session_id, payload)) =
                        decode_lan_binary_frame(&data)
                    {
                        if matches!(frame_type, LAN_FRAME_OUTPUT | LAN_FRAME_HISTORY_CHUNK) {
                            send_lan_stream_frame(
                                &stream_channels,
                                &peer_for_recv,
                                &session_id,
                                &payload,
                            )
                            .await;
                        }
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(_) => break,
                _ => {}
            }
        }
        pending_peers.write().await.remove(&peer_for_recv);
        remove_lan_peer_pending(&pending_responses, &peer_for_recv).await;
        remove_lan_peer_streams(&stream_channels, &peer_for_recv).await;
        let _ = app.emit("lan-peers-changed", ());
    });

    tokio::select! {
        _ = &mut send_task => {
            recv_task.abort();
        }
        _ = &mut recv_task => {
            send_task.abort();
        }
    }
    state.peers.write().await.remove(&peer_id);
    remove_lan_peer_pending(&state.pending, &peer_id).await;
    remove_lan_peer_streams(&state.streams, &peer_id).await;
    let _ = state.app.emit("lan-peers-changed", ());
}

async fn run_lan_client(
    url: String,
    app: AppHandle,
    manager: Arc<crate::cli::session::CliManager>,
    runtime: Arc<RwLock<LanClientRuntime>>,
    mut cancel_rx: tokio::sync::watch::Receiver<bool>,
) {
    let connect_result = connect_async(&url).await;
    let Ok((ws_stream, _)) = connect_result else {
        let mut state = runtime.write().await;
        state.status = LanClientStatus::Disconnected;
        let _ = app.emit("lan-client-status-changed", "disconnected");
        return;
    };

    {
        let mut state = runtime.write().await;
        state.status = LanClientStatus::Connected;
    }
    let _ = app.emit("lan-client-status-changed", "connected");

    let (mut ws_writer, mut ws_reader) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::channel::<LanOutgoing>(LAN_CHANNEL_CAPACITY);
    let mut events = manager.global_event_tx().subscribe();
    let writer_manager = manager.clone();

    let mut send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(msg) = out_rx.recv() => {
                    match msg {
                        LanOutgoing::Text(msg) => {
                            if let Ok(json) = msg.to_json() {
                                if ws_writer.send(TungsteniteMessage::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        LanOutgoing::Binary(frame) => {
                            if ws_writer.send(TungsteniteMessage::Binary(frame.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                }
                evt = events.recv() => {
                    match evt {
                        Ok((sid, data, _)) => {
                            if !writer_manager.should_forward_remote_output(&sid).await {
                                continue;
                            }
                            let frame = encode_lan_binary_frame(LAN_FRAME_OUTPUT, "", &sid, &data);
                            if ws_writer.send(TungsteniteMessage::Binary(frame.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = cancel_rx.changed() => break,
            }
        }
    });

    let recv_manager = manager.clone();
    let history_manager = manager.clone();
    let recv_app = app.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(item) = ws_reader.next().await {
            match item {
                Ok(TungsteniteMessage::Text(text)) => {
                    let Ok(OuterMessage::Command {
                        request_id,
                        payload,
                        ..
                    }) = OuterMessage::from_json(&text)
                    else {
                        continue;
                    };
                    let response = message_handler::handle_command(
                        Some(&recv_app),
                        &recv_manager,
                        "lan-client",
                        &request_id,
                        &payload,
                    )
                    .await;
                    let _ = out_tx
                        .send(LanOutgoing::Text(OuterMessage::response(
                            &request_id,
                            response,
                        )))
                        .await;
                }
                Ok(TungsteniteMessage::Binary(data)) => {
                    if let Some((LAN_FRAME_HISTORY_REQUEST, request_id, session_id, _)) =
                        decode_lan_binary_frame(&data)
                    {
                        if let Ok(output) = history_manager.read_output(&session_id).await {
                            let frame = encode_lan_binary_frame(
                                LAN_FRAME_HISTORY_CHUNK,
                                &request_id,
                                &session_id,
                                &output,
                            );
                            let _ = out_tx.send(LanOutgoing::Binary(frame)).await;
                        }
                    }
                }
                Err(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = &mut send_task => {
            recv_task.abort();
        }
        _ = &mut recv_task => {
            send_task.abort();
        }
    }
    let mut state = runtime.write().await;
    state.status = LanClientStatus::Disconnected;
    let _ = app.emit("lan-client-status-changed", "disconnected");
}

async fn send_peer_request(
    pending: &Arc<Mutex<HashMap<String, oneshot::Sender<JsonRpcResponse>>>>,
    peer: &LanPeer,
    method: &str,
    params: Option<serde_json::Value>,
) -> Result<JsonRpcResponse, String> {
    let id = chrono::Utc::now().timestamp_millis().unsigned_abs();
    let request_id = uuid::Uuid::new_v4().to_string();
    let request = JsonRpcRequest::new(id, method, params);
    let msg = OuterMessage::command("lan-client", &request_id, request);
    let (tx, rx) = oneshot::channel();
    pending
        .lock()
        .await
        .insert(pending_key(&peer.info.id, &request_id), tx);
    peer.tx.send(LanOutgoing::Text(msg)).await.map_err(|_| {
        let pending = pending.clone();
        let key = pending_key(&peer.info.id, &request_id);
        tauri::async_runtime::spawn(async move {
            pending.lock().await.remove(&key);
        });
        "LAN 客户端已断开".to_string()
    })?;

    match tokio::time::timeout(LAN_REQUEST_TIMEOUT, rx).await {
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(_)) => Err("LAN 响应通道已关闭".to_string()),
        Err(_) => {
            pending
                .lock()
                .await
                .remove(&pending_key(&peer.info.id, &request_id));
            Err("LAN 请求超时".to_string())
        }
    }
}

fn pending_key(peer_id: &str, request_id: &str) -> String {
    format!("{}:{}", peer_id, request_id)
}

fn lan_stream_key(peer_id: &str, session_id: &str, stream_id: &str) -> String {
    format!("{}:{}:{}", peer_id, session_id, stream_id)
}

fn lan_stream_prefix(peer_id: &str, session_id: &str) -> String {
    format!("{}:{}:", peer_id, session_id)
}

async fn send_lan_stream_frame(
    streams: &Arc<RwLock<HashMap<String, Vec<Channel<Vec<u8>>>>>>,
    peer_id: &str,
    session_id: &str,
    payload: &[u8],
) {
    let prefix = lan_stream_prefix(peer_id, session_id);
    let channels = {
        let streams = streams.read().await;
        streams
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .flat_map(|(_, channels)| channels.iter().cloned())
            .collect::<Vec<_>>()
    };
    if channels.is_empty() {
        return;
    }

    let frame = encode_lan_binary_frame(LAN_FRAME_OUTPUT, "", session_id, payload);
    for channel in channels {
        let _ = channel.send(frame.clone());
    }
}

async fn remove_lan_peer_streams(
    streams: &Arc<RwLock<HashMap<String, Vec<Channel<Vec<u8>>>>>>,
    peer_id: &str,
) {
    let prefix = format!("{}:", peer_id);
    streams
        .write()
        .await
        .retain(|key, _| !key.starts_with(&prefix));
}

async fn remove_lan_peer_pending(
    pending: &Arc<Mutex<HashMap<String, oneshot::Sender<JsonRpcResponse>>>>,
    peer_id: &str,
) {
    let prefix = format!("{}:", peer_id);
    pending
        .lock()
        .await
        .retain(|key, _| !key.starts_with(&prefix));
}

fn encode_lan_binary_frame(
    frame_type: u8,
    request_id: &str,
    session_id: &str,
    data: &[u8],
) -> Vec<u8> {
    let request_bytes = request_id.as_bytes();
    let session_bytes = session_id.as_bytes();
    let mut frame = Vec::with_capacity(13 + request_bytes.len() + session_bytes.len() + data.len());
    frame.push(frame_type);
    frame.extend_from_slice(&(request_bytes.len() as u32).to_be_bytes());
    frame.extend_from_slice(request_bytes);
    frame.extend_from_slice(&(session_bytes.len() as u32).to_be_bytes());
    frame.extend_from_slice(session_bytes);
    frame.extend_from_slice(&(data.len() as u32).to_be_bytes());
    frame.extend_from_slice(data);
    frame
}

fn decode_lan_binary_frame(frame: &[u8]) -> Option<(u8, String, String, Vec<u8>)> {
    if frame.len() < 13 {
        return None;
    }
    let frame_type = frame[0];
    let request_len = u32::from_be_bytes(frame.get(1..5)?.try_into().ok()?) as usize;
    let request_start = 5usize;
    let request_end = request_start.checked_add(request_len)?;
    let session_len_start = request_end;
    let session_len_end = session_len_start.checked_add(4)?;
    let session_len = u32::from_be_bytes(
        frame
            .get(session_len_start..session_len_end)?
            .try_into()
            .ok()?,
    ) as usize;
    let session_start = session_len_end;
    let session_end = session_start.checked_add(session_len)?;
    let data_len_start = session_end;
    let data_len_end = data_len_start.checked_add(4)?;
    let data_len =
        u32::from_be_bytes(frame.get(data_len_start..data_len_end)?.try_into().ok()?) as usize;
    let data_start = data_len_end;
    let data_end = data_start.checked_add(data_len)?;
    if data_end > frame.len() {
        return None;
    }
    Some((
        frame_type,
        String::from_utf8(frame[request_start..request_end].to_vec()).ok()?,
        String::from_utf8(frame[session_start..session_end].to_vec()).ok()?,
        frame[data_start..data_end].to_vec(),
    ))
}

async fn find_peer(lan_state: &LanState, peer_id: &str) -> Result<LanPeer, String> {
    let peers = {
        let host = lan_state.host.read().await;
        host.peers.clone()
    };
    let peers_guard = peers.read().await;
    peers_guard
        .get(peer_id)
        .cloned()
        .ok_or_else(|| "LAN 客户端不存在或已断开".to_string())
}

async fn host_info(host: &LanHostRuntime) -> LanHostInfo {
    LanHostInfo {
        status: host.status.clone(),
        bind_addr: host.bind_addr.clone(),
        access_code: host.access_code.clone(),
        peers: host
            .peers
            .read()
            .await
            .values()
            .map(|p| p.info.clone())
            .collect(),
    }
}

fn client_info(client: &LanClientRuntime) -> LanClientInfo {
    LanClientInfo {
        status: client.status.clone(),
        server_url: client.server_url.clone(),
        client_name: client.client_name.clone(),
    }
}

fn rpc_unit(resp: JsonRpcResponse) -> Result<(), String> {
    if let Some(err) = resp.error {
        return Err(err.message);
    }
    Ok(())
}

fn normalize_lan_ws_url(input: &str, access_code: &str, name: &str) -> String {
    let mut base = input
        .replace("https://", "wss://")
        .replace("http://", "ws://");
    if !base.starts_with("ws://") && !base.starts_with("wss://") {
        base = format!("ws://{}", base);
    }
    if !base.contains("/ws/lan") {
        base = format!("{}/ws/lan", base.trim_end_matches('/'));
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    format!(
        "{}{}access_code={}&name={}",
        base,
        sep,
        urlencoding::encode(access_code),
        urlencoding::encode(name)
    )
}
