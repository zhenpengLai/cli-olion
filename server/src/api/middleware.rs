//! JWT 认证中间件
//!
//! 从 `Authorization: Bearer <token>` 请求头提取并验证 JWT，
//! 通过后在 request extensions 中注入 `user_id` 和 `username`。

use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Json, Response},
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde_json::json;
use std::sync::Arc;

use crate::api::auth::Claims;
use crate::AppState;

/// 用户信息（注入到 request extensions 中）
#[derive(Debug, Clone)]
pub struct AuthenticatedUser {
    pub user_id: String,
    pub username: String,
}

/// JWT 认证中间件
///
/// 提取 Bearer token 并验证，通过后注入 AuthenticatedUser。
/// 失败返回 401 Unauthorized。
pub async fn jwt_auth(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Result<Response, Response> {
    // 提取 Authorization header
    let auth_header = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));

    let token = match auth_header {
        Some(t) => t,
        None => {
            return Err(unauthorized_response("MISSING_TOKEN", "缺少认证令牌"));
        }
    };

    // 解码 JWT
    let mut validation = Validation::default();
    validation.validate_exp = true;

    let token_data = match decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &validation,
    ) {
        Ok(data) => data,
        Err(e) => {
            let (code, msg) = match e.kind() {
                jsonwebtoken::errors::ErrorKind::ExpiredSignature => {
                    ("TOKEN_EXPIRED", "令牌已过期，请重新登录")
                }
                _ => {
                    ("INVALID_TOKEN", "无效的认证令牌")
                }
            };
            return Err(unauthorized_response(code, msg));
        }
    };

    let claims = token_data.claims;

    // 注入用户信息到 extensions
    request.extensions_mut().insert(AuthenticatedUser {
        user_id: claims.sub,
        username: claims.username,
    });

    Ok(next.run(request).await)
}

/// 构造 401 响应
fn unauthorized_response(code: &str, message: &str) -> Response {
    let body = json!({
        "error": code,
        "message": message,
    });
    (StatusCode::UNAUTHORIZED, Json(body)).into_response()
}

/// 从 request extensions 中提取已认证用户信息
///
/// # Panics
/// 如果没有经过 jwt_auth 中间件则 panic
pub fn get_authenticated_user(request: &axum::extract::Request) -> &AuthenticatedUser {
    request
        .extensions()
        .get::<AuthenticatedUser>()
        .expect("AuthenticatedUser not found in request extensions. Ensure jwt_auth middleware is applied.")
}

/// Axum 提取器：从 request extensions 中获取 AuthenticatedUser
///
/// 用于 handler 函数签名中替代手动提取。
/// 使用方式：`user: AuthenticatedUser` (需要 jwt_auth 中间件在前)
#[axum::async_trait]
impl<S> axum::extract::FromRequestParts<S> for AuthenticatedUser
where
    S: Send + Sync,
{
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<AuthenticatedUser>()
            .cloned()
            .ok_or_else(|| {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({
                        "error": "UNAUTHORIZED",
                        "message": "未认证，请先登录"
                    })),
                )
            })
    }
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成测试用 JWT token
    fn generate_test_token(user_id: &str, username: &str, secret: &str) -> String {
        use jsonwebtoken::{encode, EncodingKey, Header};
        use std::time::{SystemTime, UNIX_EPOCH};

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;

        let claims = Claims {
            sub: user_id.to_string(),
            username: username.to_string(),
            iat: now,
            exp: now + 3600,
        };

        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()),
        )
        .unwrap()
    }

    #[test]
    fn test_authenticated_user_clone() {
        let user = AuthenticatedUser {
            user_id: "user-1".into(),
            username: "alice".into(),
        };
        let cloned = user.clone();
        assert_eq!(cloned.user_id, "user-1");
        assert_eq!(cloned.username, "alice");
    }

    #[test]
    fn test_jwt_decode_valid_token() {
        let token = generate_test_token("user-1", "alice", "test_secret");

        let mut validation = Validation::default();
        validation.validate_exp = true;

        let data = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("test_secret".as_bytes()),
            &validation,
        )
        .unwrap();

        assert_eq!(data.claims.sub, "user-1");
        assert_eq!(data.claims.username, "alice");
    }

    #[test]
    fn test_jwt_decode_wrong_secret() {
        let token = generate_test_token("user-1", "alice", "correct_key");

        let mut validation = Validation::default();
        validation.validate_exp = true;

        let result = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("wrong_key".as_bytes()),
            &validation,
        );

        assert!(result.is_err());
    }

    #[test]
    fn test_jwt_decode_expired_token() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        let claims = Claims {
            sub: "user-1".into(),
            username: "alice".into(),
            iat: 1000,
            exp: 1000, // 已过期
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret("secret".as_bytes()),
        )
        .unwrap();

        let mut validation = Validation::default();
        validation.validate_exp = true;

        let result = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("secret".as_bytes()),
            &validation,
        );

        assert!(result.is_err());
    }

    #[test]
    fn test_unauthorized_response_contains_code() {
        let resp = unauthorized_response("MISSING_TOKEN", "缺少认证令牌");
        let status = resp.status();
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn test_bearer_token_stripping() {
        // 验证 Bearer 前缀被正确剥离
        let header = "Bearer my_token_123";
        let token = header.strip_prefix("Bearer ");
        assert_eq!(token, Some("my_token_123"));

        let header = "Basic my_token";
        let token = header.strip_prefix("Bearer ");
        assert_eq!(token, None);

        let header = "";
        let token = header.strip_prefix("Bearer ");
        assert_eq!(token, None);
    }
}
