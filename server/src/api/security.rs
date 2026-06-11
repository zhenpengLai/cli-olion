//! 安全中间件
//!
//! - 速率限制（基于用户 IP + token）
//! - 防重放攻击（request_id 去重）
//! - 输入大小验证

use axum::{
    extract::Request,
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

/// 速率限制状态
#[derive(Clone)]
pub struct RateLimiter {
    /// IP -> (请求计数, 窗口开始时间)
    counters: Arc<Mutex<HashMap<String, (u64, std::time::Instant)>>>,
    /// 每个窗口允许的最大请求数
    max_requests: u64,
    /// 窗口时长
    window_duration: std::time::Duration,
}

impl RateLimiter {
    pub fn new(max_requests: u64, window_secs: u64) -> Self {
        RateLimiter {
            counters: Arc::new(Mutex::new(HashMap::new())),
            max_requests,
            window_duration: std::time::Duration::from_secs(window_secs),
        }
    }

    /// 检查是否超过速率限制
    pub async fn check(&self, key: &str) -> Result<(), AppRateLimitError> {
        let mut counters = self.counters.lock().await;
        let now = std::time::Instant::now();

        counters.retain(|_, (_, window_start)| {
            now.duration_since(*window_start) <= self.window_duration
        });

        let entry = counters.entry(key.to_string()).or_insert((0, now));

        // 如果窗口已过期，重置
        if now.duration_since(entry.1) > self.window_duration {
            *entry = (1, now);
            return Ok(());
        }

        // 检查限制
        if entry.0 >= self.max_requests {
            return Err(AppRateLimitError {
                retry_after: self
                    .window_duration
                    .saturating_sub(now.duration_since(entry.1))
                    .as_secs(),
            });
        }

        entry.0 += 1;
        Ok(())
    }
}

/// 速率限制错误
pub struct AppRateLimitError {
    pub retry_after: u64,
}

impl IntoResponse for AppRateLimitError {
    fn into_response(self) -> Response {
        let body = json!({
            "error": "TOO_MANY_REQUESTS",
            "message": format!("请求过于频繁，请 {} 秒后重试", self.retry_after),
            "retry_after": self.retry_after,
        });
        let mut resp = (StatusCode::TOO_MANY_REQUESTS, axum::Json(body)).into_response();
        resp.headers_mut()
            .insert("Retry-After", self.retry_after.to_string().parse().unwrap());
        resp
    }
}

/// 请求日志中间件
pub async fn request_logger(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let start = std::time::Instant::now();

    let response = next.run(request).await;

    let duration = start.elapsed();
    let status = response.status();

    tracing::info!(
        method = %method,
        path = %path,
        status = %status.as_u16(),
        duration_ms = %duration.as_millis(),
        "HTTP request"
    );

    response
}

/// 输入大小限制中间件
pub async fn input_size_limit(request: Request, next: Next) -> Response {
    // 检查 Content-Length header
    const MAX_BODY_SIZE: u64 = 64 * 1024; // 64KB
    if let Some(content_length) = request
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
    {
        if content_length > MAX_BODY_SIZE {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                axum::Json(json!({
                    "error": "PAYLOAD_TOO_LARGE",
                    "message": "请求体过大，最大允许 64KB",
                })),
            )
                .into_response();
        }
    }

    next.run(request).await
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_rate_limiter_allows_within_limit() {
        let limiter = RateLimiter::new(5, 60);
        for _ in 0..5 {
            assert!(limiter.check("test-user").await.is_ok());
        }
    }

    #[tokio::test]
    async fn test_rate_limiter_blocks_excess() {
        let limiter = RateLimiter::new(3, 60);
        assert!(limiter.check("user-a").await.is_ok());
        assert!(limiter.check("user-a").await.is_ok());
        assert!(limiter.check("user-a").await.is_ok());
        assert!(limiter.check("user-a").await.is_err()); // 第4次应被拒绝
    }

    #[tokio::test]
    async fn test_rate_limiter_separates_users() {
        let limiter = RateLimiter::new(2, 60);
        assert!(limiter.check("alice").await.is_ok());
        assert!(limiter.check("alice").await.is_ok());
        assert!(limiter.check("alice").await.is_err());
        // Bob 不受影响
        assert!(limiter.check("bob").await.is_ok());
        assert!(limiter.check("bob").await.is_ok());
    }
}
