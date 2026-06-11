//! 指令转发器 — 使用 in-memory 状态替代 Redis

use shared::protocol::OuterMessage;
use shared::rpc::JsonRpcResponse;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::websocket::hub::ConnectionManager;

/// 请求上下文 (暂存用于响应路由)
#[derive(Debug, Clone)]
pub struct PendingRequest {
    pub app_conn_id: String,
    pub target_device: String,
    pub expires_at: Instant,
}

pub fn prune_expired_pending_requests(pending: &mut HashMap<String, PendingRequest>) -> usize {
    let before = pending.len();
    let now = Instant::now();
    pending.retain(|_, request| request.expires_at > now);
    before.saturating_sub(pending.len())
}

/// 转发 App 指令到目标设备
pub async fn forward_command(
    hub: &ConnectionManager,
    db_pool: &SqlitePool,
    pending: &tokio::sync::RwLock<HashMap<String, PendingRequest>>,
    user_id: &str,
    app_conn_id: &str,
    target_device: &str,
    request_id: &str,
    msg_json: &str,
    request_ttl_secs: u64,
) -> Result<(), ForwardError> {
    // 验证设备归属
    let belongs = crate::models::device::belongs_to_user(db_pool, target_device, user_id)
        .await
        .unwrap_or(false);
    if !belongs {
        return Err(ForwardError::DeviceNotBelongToUser);
    }
    if !hub.is_device_online(target_device).await {
        return Err(ForwardError::DeviceOffline);
    }

    // 暂存请求上下文
    let mut pending_guard = pending.write().await;
    let removed = prune_expired_pending_requests(&mut pending_guard);
    if removed > 0 {
        tracing::debug!("Pruned {} expired pending request(s)", removed);
    }
    pending_guard.insert(
        request_id.to_string(),
        PendingRequest {
            app_conn_id: app_conn_id.to_string(),
            target_device: target_device.to_string(),
            expires_at: Instant::now() + Duration::from_secs(request_ttl_secs.max(1)),
        },
    );
    drop(pending_guard);

    if hub
        .send_text_to_device(target_device, msg_json)
        .await
        .is_err()
    {
        pending.write().await.remove(request_id);
        return Err(ForwardError::DeviceOffline);
    }
    Ok(())
}

/// 回传设备响应给发起请求的 App
pub async fn forward_response(
    hub: &ConnectionManager,
    pending: &tokio::sync::RwLock<HashMap<String, PendingRequest>>,
    request_id: &str,
    msg_json: &str,
) -> Result<(), ForwardError> {
    let ctx = {
        let mut pending = pending.write().await;
        prune_expired_pending_requests(&mut pending);
        pending
            .remove(request_id)
            .ok_or(ForwardError::RequestNotFound)?
    };
    hub.send_text_to_app(&ctx.app_conn_id, msg_json)
        .await
        .map_err(|_| ForwardError::AppOffline)?;
    Ok(())
}

/// 转发错误类型
#[derive(Debug)]
pub enum ForwardError {
    DeviceOffline,
    RequestNotFound,
    DeviceNotBelongToUser,
    AppOffline,
    InternalError,
}

impl ForwardError {
    pub fn to_rpc_error(&self, request_id: u64) -> OuterMessage {
        let rpc_resp = match self {
            ForwardError::DeviceOffline => {
                JsonRpcResponse::failure(request_id, shared::rpc::JsonRpcError::device_offline(""))
            }
            ForwardError::DeviceNotBelongToUser => JsonRpcResponse::failure(
                request_id,
                shared::rpc::JsonRpcError {
                    code: -32004,
                    message: "设备不属于当前用户".into(),
                    data: None,
                },
            ),
            ForwardError::RequestNotFound => JsonRpcResponse::failure(
                request_id,
                shared::rpc::JsonRpcError {
                    code: -32005,
                    message: "请求上下文已过期".into(),
                    data: None,
                },
            ),
            _ => JsonRpcResponse::failure(
                request_id,
                shared::rpc::JsonRpcError::internal_error("转发失败"),
            ),
        };
        OuterMessage::response("", rpc_resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_forward_error_to_rpc() {
        let msg = ForwardError::DeviceOffline.to_rpc_error(42);
        assert!(msg.to_json().unwrap().contains("-32003"));
    }
}
