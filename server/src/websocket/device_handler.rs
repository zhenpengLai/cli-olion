//! 被控端 WebSocket 消息处理
//!
//! 处理来自编程电脑（被控端）的 WebSocket 连接和消息。
//! 对应设计.txt 第 5.2.2-5.2.3 节。

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use crate::api::auth::Claims;
use crate::websocket::hub::WsMessage;
use crate::AppState;


/// WebSocket 连接查询参数
#[derive(Debug, Deserialize)]
pub struct DeviceConnectParams {
    /// JWT 认证令牌
    pub token: String,
    /// 设备唯一标识
    pub device_id: String,
}

/// 处理被控端 WebSocket 升级请求
pub async fn device_ws_handler(
    ws: WebSocketUpgrade,
    Query(params): Query<DeviceConnectParams>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_device_socket(socket, params, state))
}

/// 被控端 WebSocket 连接生命周期
async fn handle_device_socket(
    socket: WebSocket,
    params: DeviceConnectParams,
    state: Arc<AppState>,
) {
    let hub = state.ws_hub.clone();

    // 1. 验证 JWT
    let claims = match verify_token(&params.token, &state.config.jwt_secret) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("Device JWT verification failed: {}", e);
            return;
        }
    };

    let device_id = params.device_id.clone();
    tracing::info!(
        "Device connected: {} (user: {})",
        device_id,
        claims.username
    );

    // 2. 验证 device_id 是否属于该用户
    let user_id = &claims.sub;

    match crate::models::device::belongs_to_user(&state.db_pool, &device_id, user_id).await {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!("Device {} does not belong to user {} — auto-registering", device_id, claims.username);
            if let Err(e) = crate::models::device::upsert_device(
                &state.db_pool, &device_id,
                &format!("Device-{}", &device_id[..device_id.len().min(8)]),
                Some(user_id),
            ).await {
                tracing::error!("Failed to auto-register device: {}", e);
            }
        }
        Err(e) => {
            tracing::error!("Database error during device verification: {}", e);
            return;
        }
    }

    // 3. 更新设备在线状态
    if let Err(e) =
        crate::models::device::update_online_status(&state.db_pool, &device_id, true).await
    {
        tracing::error!("Failed to update device online status: {}", e);
    }

    // 4. 创建消息通道并注册到 Hub
    let (tx, mut rx) = mpsc::unbounded_channel::<WsMessage>();
    hub.register_device(device_id.clone(), tx).await;

    // 5. 构建注册成功确认消息
    let registered_msg = shared::protocol::OuterMessage::registered("ok")
        .to_json()
        .unwrap_or_default();

    // 6. 拆分 WebSocket
    let (mut ws_sender, mut ws_receiver) = socket.split();

    // 7. 心跳配置
    let heartbeat_timeout = Duration::from_secs(state.config.heartbeat_timeout_secs);
    let heartbeat_interval = Duration::from_secs(state.config.heartbeat_interval_secs);
    let device_id_clone = device_id.clone();
    let _hub_clone = hub.clone();

    // 发送任务
    let mut send_task = tokio::spawn(async move {
        // 先发送注册确认 (Text)
        if let Err(e) = ws_sender.send(Message::Text(registered_msg.into())).await {
            tracing::warn!("Failed to send registered confirmation: {}", e);
            return;
        }

        loop {
            match rx.recv().await {
                Some(WsMessage::Text(text)) => {
                    if let Err(e) = ws_sender.send(Message::Text(text.into())).await {
                        tracing::debug!("Device {} send error: {}", device_id_clone, e);
                        break;
                    }
                }
                Some(WsMessage::Binary(data)) => {
                    if let Err(e) = ws_sender.send(Message::Binary(data.into())).await {
                        tracing::debug!("Device {} send error: {}", device_id_clone, e);
                        break;
                    }
                }
                None => break,
            }
        }
    });

    // 接收任务
    let device_id_recv = device_id.clone();
    let hub_recv = hub.clone();
    let state_recv = state.clone();

    let mut recv_task = tokio::spawn(async move {
        let mut last_msg_time = tokio::time::Instant::now();
        let mut heartbeat_tick = tokio::time::interval(heartbeat_interval);

        loop {
            tokio::select! {
                _ = heartbeat_tick.tick() => {
                    if last_msg_time.elapsed() > heartbeat_timeout {
                        tracing::info!("Device {} heartbeat timeout", device_id_recv);
                        break;
                    }
                }

                msg = ws_receiver.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            last_msg_time = tokio::time::Instant::now();
                            let text_str = text.to_string();

                            match shared::protocol::OuterMessage::from_json(&text_str) {
                                Ok(shared::protocol::OuterMessage::Ping) => {
                                    let pong = shared::protocol::OuterMessage::pong();
                                    if let Ok(json) = pong.to_json() {
                                        hub_recv.send_text_to_device(&device_id_recv, json).await.ok();
                                    }
                                }
                                Ok(shared::protocol::OuterMessage::Response { request_id, payload: _payload }) => {
                                    if let Err(e) = crate::relay::forwarder::forward_response(
                                        &hub_recv, &state_recv.pending_requests, &request_id, &text_str,
                                    ).await {
                                        tracing::warn!(
                                            "Failed to forward response {}: {:?}",
                                            request_id, e
                                        );
                                    }
                                }
                                Ok(shared::protocol::OuterMessage::Event { event_kind, session_id, data }) => {
                                    let event_msg = shared::protocol::OuterMessage::event(
                                        &event_kind, &session_id, &data,
                                    );
                                    if let Ok(json) = event_msg.to_json() {
                                        hub_recv.broadcast_text_to_subscribers(&device_id_recv, json).await;
                                    }
                                }
                                Ok(other) => {
                                    tracing::debug!("Device {} sent: {:?}", device_id_recv, other);
                                }
                                Err(e) => {
                                    tracing::warn!("Device {} sent invalid message: {}", device_id_recv, e);
                                }
                            }
                        }
                        Some(Ok(Message::Binary(data))) => {
                            // 二进制事件帧: 服务器透明转发给订阅者
                            last_msg_time = tokio::time::Instant::now();
                            hub_recv.broadcast_to_device_subscribers(
                                &device_id_recv, WsMessage::binary(data.to_vec()),
                            ).await;
                        }
                        Some(Ok(Message::Close(_))) => {
                            tracing::info!("Device {} sent close frame", device_id_recv);
                            break;
                        }
                        Some(Ok(Message::Ping(_))) => {
                            last_msg_time = tokio::time::Instant::now();
                        }
                        Some(Err(e)) => {
                            tracing::warn!("Device {} WS error: {}", device_id_recv, e);
                            break;
                        }
                        None => break,
                        _ => {}
                    }
                }
            }
        }
    });

    // 等待任一任务结束
    tokio::select! {
        _ = &mut send_task => {
            recv_task.abort();
        }
        _ = &mut recv_task => {
            send_task.abort();
        }
    }

    // 8. 清理
    hub.unregister_device(&device_id).await;
    if let Err(e) =
        crate::models::device::update_online_status(&state.db_pool, &device_id, false).await
    {
        tracing::error!("Failed to update device offline status: {}", e);
    }
    tracing::info!("Device {} cleaned up", device_id);
}

/// 验证 JWT Token 并返回 Claims
fn verify_token(token: &str, jwt_secret: &str) -> Result<Claims, String> {
    use jsonwebtoken::{decode, DecodingKey, Validation};

    let mut validation = Validation::default();
    validation.validate_exp = true;

    let token_data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(jwt_secret.as_bytes()),
        &validation,
    )
    .map_err(|e| format!("JWT verification failed: {}", e))?;

    Ok(token_data.claims)
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_token_valid() {
        let secret = "dev_test_secret";
        use jsonwebtoken::{encode, EncodingKey, Header};
        use std::time::{SystemTime, UNIX_EPOCH};

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;

        let claims = Claims {
            sub: "550e8400-e29b-41d4-a716-446655440000".into(),
            username: "testuser".into(),
            iat: now,
            exp: now + 3600,
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()),
        )
        .unwrap();

        let result = verify_token(&token, secret);
        assert!(result.is_ok());
        let decoded = result.unwrap();
        assert_eq!(decoded.username, "testuser");
    }

    #[test]
    fn test_verify_token_invalid() {
        let result = verify_token("not_a_valid_token", "secret");
        assert!(result.is_err());
    }

    #[test]
    fn test_verify_token_wrong_secret() {
        use jsonwebtoken::{encode, EncodingKey, Header};
        use std::time::{SystemTime, UNIX_EPOCH};

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;

        let claims = Claims {
            sub: "user-1".into(),
            username: "test".into(),
            iat: now,
            exp: now + 3600,
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret("correct_key".as_bytes()),
        )
        .unwrap();

        let result = verify_token(&token, "wrong_key");
        assert!(result.is_err());
    }

    #[test]
    fn test_verify_token_expired() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let claims = Claims {
            sub: "user-1".into(),
            username: "test".into(),
            iat: 1000,
            exp: 1000,
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret("secret".as_bytes()),
        )
        .unwrap();

        let result = verify_token(&token, "secret");
        assert!(result.is_err());
    }
}
