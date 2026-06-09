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
    /// 待处理请求上下文 key
    pub fn pending_request(request_id: &str) -> String {
        format!("pending_request:{}", request_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_formats() {
        assert_eq!(
            keys::pending_request("req-abc"),
            "pending_request:req-abc"
        );
    }

    #[test]
    fn test_key_no_collision() {
        let key1 = keys::pending_request("id-1");
        let key2 = keys::pending_request("id-2");
        assert_ne!(key1, key2);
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
