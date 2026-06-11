//! 控制端 WebSocket 消息处理
//!
//! 处理来自移动 App（控制端）的 WebSocket 连接和消息。
//! 对应设计.txt 第 6.2-6.3 节。

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::api::auth::Claims;
use crate::websocket::hub::WsMessage;
use crate::AppState;

/// App WebSocket 连接查询参数
#[derive(Debug, Deserialize)]
pub struct AppConnectParams {
    /// JWT 认证令牌
    pub token: String,
}

/// 处理控制端 WebSocket 升级请求
pub async fn app_ws_handler(
    ws: WebSocketUpgrade,
    Query(params): Query<AppConnectParams>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_app_socket(socket, params, state))
}

/// 控制端 WebSocket 连接生命周期
async fn handle_app_socket(socket: WebSocket, params: AppConnectParams, state: Arc<AppState>) {
    let hub = state.ws_hub.clone();

    // 1. 验证 JWT
    let claims = match verify_app_token(&params.token, &state.config.jwt_secret) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("App JWT verification failed: {}", e);
            return;
        }
    };

    // 2. 生成唯一 app_conn_id
    let app_conn_id = uuid::Uuid::new_v4().to_string();
    tracing::info!("App connected: {} (user: {})", app_conn_id, claims.username);

    // 3. 创建消息通道并注册到 Hub
    let (tx, mut rx) = mpsc::channel::<WsMessage>(crate::websocket::hub::WS_CHANNEL_CAPACITY);
    hub.register_app(app_conn_id.clone(), tx).await;

    // 4. 拆分 WebSocket
    let (mut ws_sender, mut ws_receiver) = socket.split();

    let app_id_send = app_conn_id.clone();
    // 发送任务
    let mut send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Some(WsMessage::Text(text)) => {
                    if let Err(e) = ws_sender.send(Message::Text(text.into())).await {
                        tracing::debug!("App {} send error: {}", app_id_send, e);
                        break;
                    }
                }
                Some(WsMessage::Binary(data)) => {
                    if let Err(e) = ws_sender.send(Message::Binary(data.into())).await {
                        tracing::debug!("App {} send error: {}", app_id_send, e);
                        break;
                    }
                }
                None => break,
            }
        }
    });

    // 接收任务
    let app_id_recv = app_conn_id.clone();
    let hub_recv = hub.clone();
    let state_recv = state.clone();

    let mut recv_task = tokio::spawn(async move {
        while let Some(msg_result) = ws_receiver.next().await {
            match msg_result {
                Ok(Message::Text(text)) => {
                    let text_str = text.to_string();

                    match shared::protocol::OuterMessage::from_json(&text_str) {
                        Ok(shared::protocol::OuterMessage::Subscribe { device_id }) => {
                            hub_recv.subscribe_device(&app_id_recv, &device_id).await;
                            tracing::info!(
                                "App {} subscribed to device {}",
                                app_id_recv,
                                device_id
                            );
                        }
                        Ok(shared::protocol::OuterMessage::Unsubscribe { device_id }) => {
                            hub_recv.unsubscribe_device(&app_id_recv, &device_id).await;
                            tracing::info!(
                                "App {} unsubscribed from device {}",
                                app_id_recv,
                                device_id
                            );
                        }
                        Ok(shared::protocol::OuterMessage::Command {
                            target_device,
                            request_id,
                            payload,
                            ..
                        }) => {
                            let result = crate::relay::forwarder::forward_command(
                                &hub_recv,
                                &state_recv.db_pool,
                                &state_recv.pending_requests,
                                &claims.sub,
                                &app_id_recv,
                                &target_device,
                                &request_id,
                                &text_str,
                                state_recv.config.request_ttl_secs,
                            )
                            .await;

                            if let Err(e) = result {
                                tracing::warn!("Forward error for request {}: {:?}", request_id, e);
                                // 向 App 返回错误
                                let err_msg = e.to_rpc_error(payload.id);
                                if let Ok(json) = err_msg.to_json() {
                                    let _ = hub_recv.send_text_to_app(&app_id_recv, json).await;
                                }
                            }
                        }
                        Ok(other) => {
                            tracing::debug!("App {} sent: {:?}", app_id_recv, other);
                        }
                        Err(_e) => {
                            tracing::debug!("App {} sent non-protocol message", app_id_recv);
                        }
                    }
                }
                Ok(Message::Close(_)) => {
                    tracing::info!("App {} sent close frame", app_id_recv);
                    break;
                }
                Err(e) => {
                    tracing::warn!("App {} WS error: {}", app_id_recv, e);
                    break;
                }
                _ => {}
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

    // 5. 清理
    hub.unregister_app(&app_conn_id).await;
    tracing::info!("App {} disconnected and cleaned up", app_conn_id);
}

/// 验证 App JWT Token
fn verify_app_token(token: &str, jwt_secret: &str) -> Result<Claims, String> {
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
    fn test_verify_app_token_valid() {
        use jsonwebtoken::{encode, EncodingKey, Header};
        use std::time::{SystemTime, UNIX_EPOCH};

        let secret = "app_secret";
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;

        let claims = Claims {
            sub: "user-id".into(),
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

        let result = verify_app_token(&token, secret);
        assert!(result.is_ok());
    }

    #[test]
    fn test_verify_app_token_expired() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let claims = Claims {
            sub: "user-id".into(),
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

        let result = verify_app_token(&token, "secret");
        assert!(result.is_err());
    }
}
