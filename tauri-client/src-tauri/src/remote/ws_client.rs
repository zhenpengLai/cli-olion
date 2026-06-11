//! WebSocket 客户端
//!
//! 被控端主动连接公网服务器的 WebSocket 客户端。
//! 实现连接建立、消息收发、心跳、断线重连。

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use shared::protocol::OuterMessage;
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::cli::session::CliManager;

/// 远程连接状态
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
}

/// 远程客户端配置
#[derive(Debug, Clone)]
pub struct RemoteClientConfig {
    /// 服务器 WebSocket URL（如 wss://example.com/ws/device）
    pub server_url: String,
    /// JWT 认证令牌
    pub token: String,
    /// 设备唯一标识
    pub device_id: String,
    /// 心跳间隔（秒）
    pub heartbeat_interval_secs: u64,
    /// 重连初始延迟（秒）
    pub reconnect_base_delay_secs: u64,
    /// 重连最大延迟（秒）
    pub reconnect_max_delay_secs: u64,
}

impl Default for RemoteClientConfig {
    fn default() -> Self {
        RemoteClientConfig {
            server_url: String::new(),
            token: String::new(),
            device_id: String::new(),
            heartbeat_interval_secs: 30,
            reconnect_base_delay_secs: 1,
            reconnect_max_delay_secs: 60,
        }
    }
}

/// 远程客户端
pub struct RemoteClient {
    config: RemoteClientConfig,
    status: Arc<RwLock<ConnectionStatus>>,
    /// 命令通道：接收服务器下发的指令
    command_tx: mpsc::Sender<OuterMessage>,
    command_rx: Arc<Mutex<mpsc::Receiver<OuterMessage>>>,
    /// 取消令牌
    cancel_tx: Arc<tokio::sync::watch::Sender<bool>>,
    cli_manager: Arc<CliManager>,
    app: AppHandle,
}

impl RemoteClient {
    /// 创建新的远程客户端 (status 由调用方传入, 与 RemoteState 共享)
    pub fn new(
        config: RemoteClientConfig,
        cli_manager: Arc<CliManager>,
        status: Arc<RwLock<ConnectionStatus>>,
        app: AppHandle,
    ) -> Self {
        let (command_tx, command_rx) = mpsc::channel(256);
        let (cancel_tx, _) = tokio::sync::watch::channel(false);

        RemoteClient {
            config,
            status,
            command_tx,
            command_rx: Arc::new(Mutex::new(command_rx)),
            cancel_tx: Arc::new(cancel_tx),
            cli_manager,
            app,
        }
    }

    /// 获取当前连接状态
    pub async fn status(&self) -> ConnectionStatus {
        self.status.read().await.clone()
    }

    /// 启动远程连接（包含重连逻辑）
    pub async fn connect(&self) {
        let mut reconnect_delay = self.config.reconnect_base_delay_secs;
        let max_delay = self.config.reconnect_max_delay_secs;
        let mut cancel_rx = self.cancel_tx.subscribe();

        loop {
            if *cancel_rx.borrow() {
                break;
            }

            *self.status.write().await = if reconnect_delay > self.config.reconnect_base_delay_secs
            {
                ConnectionStatus::Reconnecting
            } else {
                ConnectionStatus::Connecting
            };

            // connect_once 内部在握手成功后立即设置 status=Connected,
            // 仅当连接断开时才返回 Err
            if let Err(e) = self.connect_once().await {
                tracing::warn!(
                    "Remote connection lost: {}. Reconnecting in {}s...",
                    e,
                    reconnect_delay
                );
                *self.status.write().await = ConnectionStatus::Reconnecting;
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(reconnect_delay)) => {
                    reconnect_delay = (reconnect_delay * 2).min(max_delay);
                }
                _ = cancel_rx.changed() => {
                    break;
                }
            }
        }

        *self.status.write().await = ConnectionStatus::Disconnected;
    }

    /// 单次连接尝试
    async fn connect_once(&self) -> Result<()> {
        let url = format!(
            "{}?token={}&device_id={}",
            self.config.server_url, self.config.token, self.config.device_id
        );

        tracing::info!("Connecting to: {}?...", self.config.server_url);

        let (ws_stream, _) = connect_async(&url)
            .await
            .context("WebSocket connection failed")?;

        tracing::info!("WebSocket connected to {}", self.config.server_url);

        let (mut ws_writer, mut ws_reader) = ws_stream.split();

        let heartbeat_interval = Duration::from_secs(self.config.heartbeat_interval_secs);
        let mut cancel_rx = self.cancel_tx.subscribe();
        let cli_manager = self.cli_manager.clone();
        let cli_manager_for_send = cli_manager.clone();
        let command_tx = self.command_tx.clone();
        let command_rx_arc = self.command_rx.clone();
        let device_id = self.config.device_id.clone();
        let app = self.app.clone();

        // 订阅全局事件广播 (会话输出 → WS → 服务器 → 移动端)
        let mut global_events = cli_manager.global_event_tx().subscribe();

        // 连接已建立, 更新状态
        *self.status.write().await = ConnectionStatus::Connected;
        tracing::info!("Remote connection established successfully");

        // ===== 发送任务: 心跳 + 响应 + 实时输出事件 =====
        let mut send_handle = tokio::spawn(async move {
            let mut command_rx = command_rx_arc.lock().await;
            let mut heartbeat_tick = tokio::time::interval(heartbeat_interval);
            loop {
                tokio::select! {
                    _ = heartbeat_tick.tick() => {
                        if let Ok(json) = OuterMessage::ping().to_json() {
                            if ws_writer.send(Message::Text(json.into())).await.is_err() { break; }
                        }
                    }
                    Some(resp) = command_rx.recv() => {
                        if let Ok(json) = resp.to_json() {
                            if ws_writer.send(Message::Text(json.into())).await.is_err() { break; }
                        }
                    }
                    recv = global_events.recv() => {
                        match recv {
                            Ok((sid, data, frame_type)) => {
                                if !cli_manager_for_send.should_forward_remote_output(&sid).await {
                                    continue;
                                }
                                // 二进制帧: [1B type][4B sid_len][sid_utf8][4B data_len][raw_bytes]
                                // type: 0x01=实时输出 0x03=历史回放
                                let sid_bytes = sid.as_bytes();
                                let mut frame = Vec::with_capacity(9 + sid_bytes.len() + data.len());
                                frame.push(frame_type);
                                frame.extend_from_slice(&(sid_bytes.len() as u32).to_be_bytes());
                                frame.extend_from_slice(sid_bytes);
                                frame.extend_from_slice(&(data.len() as u32).to_be_bytes());
                                frame.extend_from_slice(&data);
                                if ws_writer.send(Message::Binary(frame.into())).await.is_err() { break; }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                                tracing::warn!("global_events lagged by {} messages, terminal may need resync", n);
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    _ = cancel_rx.changed() => { break; }
                }
            }
        });

        // ===== 接收任务 =====
        let cancel_rx2 = self.cancel_tx.subscribe();

        let mut recv_handle = tokio::spawn(async move {
            while let Some(msg_result) = ws_reader.next().await {
                // 检查取消
                if cancel_rx2.has_changed().unwrap_or(false) {
                    break;
                }

                match msg_result {
                    Ok(Message::Text(text)) => {
                        let text_str = text.to_string();

                        match OuterMessage::from_json(&text_str) {
                            Ok(OuterMessage::Pong) => {
                                tracing::trace!("Heartbeat pong received");
                            }
                            Ok(OuterMessage::Registered { .. }) => {
                                tracing::info!("Device registered successfully");
                            }
                            Ok(OuterMessage::Command {
                                request_id,
                                payload,
                                ..
                            }) => {
                                tracing::info!(
                                    "Received command: {} (request={})",
                                    payload.method,
                                    request_id
                                );

                                let response = super::message_handler::handle_command(
                                    Some(&app),
                                    &cli_manager,
                                    &device_id,
                                    &request_id,
                                    &payload,
                                )
                                .await;

                                // 通过 command_tx 发送响应 (由发送任务转发到 WS)
                                let resp_msg = OuterMessage::response(&request_id, response);
                                if let Err(e) = command_tx.try_send(resp_msg) {
                                    tracing::warn!(
                                        "Dropping command response because send queue is full or closed: {}",
                                        e
                                    );
                                }
                            }
                            Ok(other) => {
                                tracing::debug!("Received message: {:?}", other);
                            }
                            Err(e) => {
                                tracing::warn!("Failed to parse message: {} - {}", e, text_str);
                            }
                        }
                    }
                    Ok(Message::Close(_)) => {
                        tracing::info!("WebSocket closed by server");
                        break;
                    }
                    Err(e) => {
                        tracing::warn!("WebSocket error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
        });

        // 等待任一任务结束
        tokio::select! {
            _ = &mut send_handle => {
                recv_handle.abort();
                anyhow::bail!("Send task ended unexpectedly");
            }
            _ = &mut recv_handle => {
                send_handle.abort();
                anyhow::bail!("Receive task ended unexpectedly");
            }
        }
    }

    /// 断开连接
    pub async fn disconnect(&self) {
        let _ = self.cancel_tx.send(true);
        *self.status.write().await = ConnectionStatus::Disconnected;
        tracing::info!("Remote client disconnected");
    }

    /// 接收来自服务器的指令（给外部调用者使用）
    pub async fn recv_command(&self) -> Option<OuterMessage> {
        let mut rx = self.command_rx.lock().await;
        rx.recv().await
    }
}
