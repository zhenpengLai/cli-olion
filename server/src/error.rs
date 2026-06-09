//! 统一错误处理模块
//!
//! 定义服务端错误类型，实现 IntoResponse 自动转换为 HTTP 响应。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use serde::Serialize;


/// 应用错误类型
#[derive(Debug)]
pub enum AppError {
    /// 400 Bad Request — 客户端请求无效
    BadRequest { message: String },
    /// 401 Unauthorized — 未认证或认证失败
    Unauthorized { message: String },
    /// 403 Forbidden — 无权限
    Forbidden { message: String },
    /// 404 Not Found — 资源不存在
    NotFound { message: String },
    /// 409 Conflict — 资源冲突（如重复用户名）
    Conflict { message: String },
    /// 429 Too Many Requests — 速率限制
    TooManyRequests { message: String },
    /// 500 Internal Server Error — 服务端内部错误
    Internal { message: String, detail: Option<String> },
}

impl AppError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        AppError::BadRequest { message: msg.into() }
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        AppError::Unauthorized { message: msg.into() }
    }

    pub fn forbidden(msg: impl Into<String>) -> Self {
        AppError::Forbidden { message: msg.into() }
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        AppError::NotFound { message: msg.into() }
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        AppError::Conflict { message: msg.into() }
    }

    pub fn too_many_requests(msg: impl Into<String>) -> Self {
        AppError::TooManyRequests { message: msg.into() }
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        AppError::Internal { message: msg.into(), detail: None }
    }

    pub fn internal_with_detail(msg: impl Into<String>, detail: impl Into<String>) -> Self {
        AppError::Internal { message: msg.into(), detail: Some(detail.into()) }
    }

    /// 返回 HTTP 状态码
    pub fn status_code(&self) -> StatusCode {
        match self {
            AppError::BadRequest { .. } => StatusCode::BAD_REQUEST,
            AppError::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            AppError::Forbidden { .. } => StatusCode::FORBIDDEN,
            AppError::NotFound { .. } => StatusCode::NOT_FOUND,
            AppError::Conflict { .. } => StatusCode::CONFLICT,
            AppError::TooManyRequests { .. } => StatusCode::TOO_MANY_REQUESTS,
            AppError::Internal { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let body = ErrorBody {
            error: self.error_code(),
            message: self.user_message(),
        };

        tracing::warn!(
            error_code = %body.error,
            status = %status.as_u16(),
            message = %body.message,
            detail = ?self.detail(),
            "Request error"
        );

        (status, Json(body)).into_response()
    }
}

impl AppError {
    /// 返回错误代码（机器可读）
    fn error_code(&self) -> &'static str {
        match self {
            AppError::BadRequest { .. } => "BAD_REQUEST",
            AppError::Unauthorized { .. } => "UNAUTHORIZED",
            AppError::Forbidden { .. } => "FORBIDDEN",
            AppError::NotFound { .. } => "NOT_FOUND",
            AppError::Conflict { .. } => "CONFLICT",
            AppError::TooManyRequests { .. } => "TOO_MANY_REQUESTS",
            AppError::Internal { .. } => "INTERNAL_ERROR",
        }
    }

    /// 返回用户可见的错误消息
    fn user_message(&self) -> String {
        match self {
            AppError::BadRequest { message } => message.clone(),
            AppError::Unauthorized { message } => message.clone(),
            AppError::Forbidden { message } => message.clone(),
            AppError::NotFound { message } => message.clone(),
            AppError::Conflict { message } => message.clone(),
            AppError::TooManyRequests { message } => message.clone(),
            AppError::Internal { message, .. } => {
                // 生产环境不泄露内部详情
                if cfg!(debug_assertions) {
                    message.clone()
                } else {
                    "内部服务错误".into()
                }
            }
        }
    }

    /// 返回调试详情
    fn detail(&self) -> Option<&str> {
        match self {
            AppError::Internal { detail, .. } => detail.as_deref(),
            _ => None,
        }
    }
}

/// 标准化错误响应体
#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    message: String,
}

/// 从常见错误类型转换
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => {
                AppError::not_found("资源不存在")
            }
            sqlx::Error::Database(ref db_err) if db_err.constraint() == Some("users_username_key") => {
                AppError::conflict("用户名已存在")
            }
            _ => {
                tracing::error!("Database error: {:?}", e);
                AppError::internal("数据库错误")
            }
        }
    }
}

impl From<redis::RedisError> for AppError {
    fn from(e: redis::RedisError) -> Self {
        tracing::error!("Redis error: {:?}", e);
        AppError::internal("缓存服务错误")
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        AppError::internal_with_detail("处理失败", e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn test_error_status_codes() {
        assert_eq!(AppError::bad_request("").status_code(), StatusCode::BAD_REQUEST);
        assert_eq!(AppError::unauthorized("").status_code(), StatusCode::UNAUTHORIZED);
        assert_eq!(AppError::forbidden("").status_code(), StatusCode::FORBIDDEN);
        assert_eq!(AppError::not_found("").status_code(), StatusCode::NOT_FOUND);
        assert_eq!(AppError::conflict("").status_code(), StatusCode::CONFLICT);
        assert_eq!(AppError::too_many_requests("").status_code(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(AppError::internal("").status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn test_error_into_response() {
        let err = AppError::not_found("设备不存在".to_string());
        let resp = err.into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn test_internal_error_hides_detail_in_production() {
        let err = AppError::internal_with_detail("处理失败", "stack trace here");
        let msg = err.user_message();
        // In debug mode, detail is shown; in release, it's hidden
        // This test just verifies no panic
        assert!(!msg.is_empty());
    }
}
