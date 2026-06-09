//! Redis 连接管理
//!
//! Redis 用于：
//! - 设备在线状态缓存
//! - pending_request 请求上下文暂存（TTL 自动过期）
//! - 用户设备集合

use anyhow::Result;
use redis::aio::MultiplexedConnection;
use redis::Client as RedisClient;

/// 创建 Redis 异步连接
pub async fn create_connection(redis_url: &str) -> Result<MultiplexedConnection> {
    let client = RedisClient::open(redis_url)?;
    let connection = client.get_multiplexed_async_connection().await?;
    Ok(connection)
}

/// 健康检查：ping Redis
pub async fn health_check(conn: &MultiplexedConnection) -> Result<()> {
    let mut conn = conn.clone();
    let result: String = redis::cmd("PING")
        .query_async(&mut conn)
        .await?;
    if result != "PONG" {
        anyhow::bail!("Unexpected Redis PING response: {}", result);
    }
    Ok(())
}

/// Redis Key 工具函数
pub mod keys {
    /// 设备 WebSocket 发送端通道 key
    /// 格式: device:{device_id}:ws_sender
    pub fn device_ws_sender(device_id: &str) -> String {
        format!("device:{}:ws_sender", device_id)
    }

    /// 用户绑定的设备列表 key
    /// 格式: user:{user_id}:devices
    pub fn user_devices(user_id: &str) -> String {
        format!("user:{}:devices", user_id)
    }

    /// 待处理请求上下文 key
    /// 格式: pending_request:{request_id}
    pub fn pending_request(request_id: &str) -> String {
        format!("pending_request:{}", request_id)
    }

    /// 已处理请求集合 key（防重放）
    /// 格式: processed_requests:{user_id}
    pub fn processed_requests(user_id: &str) -> String {
        format!("processed_requests:{}", user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_formats() {
        assert_eq!(
            keys::device_ws_sender("dev-1"),
            "device:dev-1:ws_sender"
        );
        assert_eq!(
            keys::user_devices("550e8400-e29b-41d4-a716-446655440000"),
            "user:550e8400-e29b-41d4-a716-446655440000:devices"
        );
        assert_eq!(
            keys::pending_request("req-abc"),
            "pending_request:req-abc"
        );
        assert_eq!(
            keys::processed_requests("user-1"),
            "processed_requests:user-1"
        );
    }

    #[test]
    fn test_key_no_collision() {
        // 确保不同 key 前缀不会碰撞
        let device_key = keys::device_ws_sender("same-id");
        let pending_key = keys::pending_request("same-id");
        let processed_key = keys::processed_requests("same-id");

        assert_ne!(device_key, pending_key);
        assert_ne!(pending_key, processed_key);
        assert_ne!(device_key, processed_key);
    }

    #[tokio::test]
    #[ignore = "requires running Redis"]
    async fn test_health_check() {
        let url = std::env::var("REDIS_URL")
            .unwrap_or_else(|_| "redis://127.0.0.1:6379".into());

        let conn = create_connection(&url).await.unwrap();
        let result = health_check(&conn).await;
        assert!(result.is_ok(), "Redis health check failed: {:?}", result.err());
    }
}
