//! 指令转发器
//!
//! 核心转发逻辑：
//! 1. App 发送 Command → 验证权限 → 转发给目标设备
//! 2. 设备返回 Response → 查找原请求的 App → 回传
//! 3. 设备发送 Event → 广播给所有订阅的 App
//!
//! 对应设计.txt 第 4.4 节指令转发流程。

use redis::aio::MultiplexedConnection;
use shared::protocol::OuterMessage;
use shared::rpc::JsonRpcResponse;
use sqlx::PgPool;

use crate::websocket::hub::{ConnectionManager, SendError};

/// 转发 App 指令到目标设备
///
/// # 流程
/// 1. 验证 target_device 是否属于当前用户（通过数据库）
/// 2. 将 (request_id, app_conn_id) 存入 Redis（TTL 60s）
/// 3. 通过 ConnectionManager 转发指令到设备
/// 4. 如果设备离线，返回错误
pub async fn forward_command(
    hub: &ConnectionManager,
    db_pool: &PgPool,
    redis_conn: &MultiplexedConnection,
    user_id: &str,
    app_conn_id: &str,
    target_device: &str,
    request_id: &str,
    msg_json: &str,
) -> Result<(), ForwardError> {
    // 1. 验证设备是否属于该用户
    let user_uuid = uuid::Uuid::parse_str(user_id)
        .map_err(|_| ForwardError::InvalidUserId)?;

    let belongs = crate::models::device::belongs_to_user(db_pool, target_device, user_uuid)
        .await
        .unwrap_or(false);

    if !belongs {
        tracing::warn!(
            "Device {} does not belong to user {}",
            target_device,
            user_id
        );
        return Err(ForwardError::DeviceNotBelongToUser);
    }

    // 2. 检查设备是否在线
    if !hub.is_device_online(target_device).await {
        tracing::warn!("Device {} is offline", target_device);
        return Err(ForwardError::DeviceOffline);
    }

    // 3. 在 Redis 中暂存请求上下文（用于响应回传）
    let context_key = crate::db::redis::keys::pending_request(request_id);
    let context_value = serde_json::json!({
        "app_conn_id": app_conn_id,
        "target_device": target_device,
    });
    let mut redis = redis_conn.clone();
    let _: () = redis::cmd("SETEX")
        .arg(&context_key)
        .arg(60i64) // TTL 60 秒
        .arg(serde_json::to_string(&context_value).unwrap_or_default())
        .query_async(&mut redis)
        .await
        .map_err(|e| {
            tracing::error!("Redis SETEX error: {}", e);
            ForwardError::InternalError
        })?;

    // 4. 转发指令到目标设备
    hub.send_to_device(target_device, msg_json.to_string())
        .await
        .map_err(|e| match e {
            SendError::DeviceNotFound => ForwardError::DeviceOffline,
            SendError::AppNotFound => ForwardError::AppOffline,
            _ => ForwardError::InternalError,
        })?;

    tracing::info!(
        "Command forwarded: app={} → device={} request={}",
        app_conn_id,
        target_device,
        request_id
    );

    Ok(())
}

/// 回传设备响应给发起请求的 App
pub async fn forward_response(
    hub: &ConnectionManager,
    redis_conn: &MultiplexedConnection,
    request_id: &str,
    msg_json: &str,
) -> Result<(), ForwardError> {
    let context_key = crate::db::redis::keys::pending_request(request_id);
    let mut redis = redis_conn.clone();

    // 从 Redis 获取请求上下文
    let context_json: Option<String> = redis::cmd("GET")
        .arg(&context_key)
        .query_async(&mut redis)
        .await
        .map_err(|e| {
            tracing::error!("Redis GET error: {}", e);
            ForwardError::InternalError
        })?;

    let context_json = context_json.ok_or(ForwardError::RequestNotFound)?;

    let context: serde_json::Value = serde_json::from_str(&context_json)
        .map_err(|_| ForwardError::InternalError)?;

    let app_conn_id = context["app_conn_id"]
        .as_str()
        .ok_or(ForwardError::RequestNotFound)?;

    // 转发响应回 App
    hub.send_to_app(app_conn_id, msg_json.to_string())
        .await
        .map_err(|e| {
            tracing::warn!("Failed to send response to app {}: {:?}", app_conn_id, e);
            ForwardError::AppOffline
        })?;

    // 清理 Redis 中的请求上下文
    let _: Option<()> = redis::cmd("DEL")
        .arg(&context_key)
        .query_async(&mut redis)
        .await
        .ok();

    tracing::info!(
        "Response forwarded: request={} → app={}",
        request_id,
        app_conn_id
    );

    Ok(())
}

/// 广播设备事件给所有订阅的 App
pub async fn forward_event_to_subscribers(
    hub: &ConnectionManager,
    device_id: &str,
    msg_json: &str,
) {
    hub.broadcast_to_device_subscribers(device_id, msg_json.to_string())
        .await;
}

/// 向 App 发送设备离线通知
pub async fn notify_device_offline(
    hub: &ConnectionManager,
    device_id: &str,
) {
    let msg = OuterMessage::event("device_offline", device_id, "设备已离线");
    if let Ok(json) = msg.to_json() {
        hub.broadcast_to_device_subscribers(device_id, json).await;
    }
}

/// 向 App 发送设备在线通知
pub async fn notify_device_online(
    hub: &ConnectionManager,
    device_id: &str,
) {
    let msg = OuterMessage::event("device_online", device_id, "设备已上线");
    if let Ok(json) = msg.to_json() {
        hub.broadcast_to_device_subscribers(device_id, json).await;
    }
}

/// 转发错误类型
#[derive(Debug)]
pub enum ForwardError {
    /// 设备不在线
    DeviceOffline,
    /// 设备已断开
    DeviceDisconnected,
    /// 请求上下文未找到（可能已过期）
    RequestNotFound,
    /// 设备不属于该用户
    DeviceNotBelongToUser,
    /// App 已离线
    AppOffline,
    /// 无效的用户 ID
    InvalidUserId,
    /// 内部错误
    InternalError,
}

impl ForwardError {
    /// 转换为对外传输的 JSON-RPC 错误
    pub fn to_rpc_error(&self, request_id: u64) -> OuterMessage {
        let rpc_resp = match self {
            ForwardError::DeviceOffline | ForwardError::DeviceDisconnected => {
                JsonRpcResponse::failure(
                    request_id,
                    shared::rpc::JsonRpcError::device_offline(""),
                )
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
        let json = msg.to_json().unwrap();

        // 验证包含错误码 -32003 (DEVICE_OFFLINE)
        assert!(json.contains("-32003"));
    }
}
