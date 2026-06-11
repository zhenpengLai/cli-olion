//! 用户注册/登录 API
//!
//! ## 端点
//! - `POST /api/auth/register` — 注册新用户
//! - `POST /api/auth/login`    — 用户登录

use axum::{extract::State, http::StatusCode, Json};
use bcrypt::{hash, verify, DEFAULT_COST};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::models::user;
use crate::AppState;

/// 注册请求体
#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
}

/// 登录请求体
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// 认证成功响应体
#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserInfo,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
}

/// 错误响应体
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

/// JWT Claims
#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    /// 用户 ID (UUID 字符串)
    pub sub: String,
    /// 用户名
    pub username: String,
    /// 签发时间 (Unix timestamp)
    pub iat: usize,
    /// 过期时间 (Unix timestamp)
    pub exp: usize,
}

impl ErrorResponse {
    fn new(error: &str, message: &str) -> Self {
        ErrorResponse {
            error: error.to_string(),
            message: message.to_string(),
        }
    }
}

/// 生成 JWT Token
fn generate_token(
    user_id: &str,
    username: &str,
    jwt_secret: &str,
) -> Result<String, jsonwebtoken::errors::Error> {
    use jsonwebtoken::{encode, EncodingKey, Header};
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Time went backwards")
        .as_secs() as usize;

    let claims = Claims {
        sub: user_id.to_string(),
        username: username.to_string(),
        iat: now,
        exp: now + 7 * 24 * 3600, // 7 天有效期
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(jwt_secret.as_bytes()),
    )
}

/// 验证密码复杂度
fn validate_password(password: &str) -> Result<(), String> {
    if password.len() < 8 {
        return Err("密码至少需要 8 个字符".to_string());
    }
    if password.len() > 128 {
        return Err("密码最多 128 个字符".to_string());
    }
    Ok(())
}

/// 验证用户名格式（仅允许 ASCII 字母数字和 _ -）
fn validate_username(username: &str) -> Result<(), String> {
    if username.len() < 3 {
        return Err("用户名至少需要 3 个字符".to_string());
    }
    if username.len() > 64 {
        return Err("用户名最多 64 个字符".to_string());
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("用户名只能包含字母、数字、下划线和连字符".to_string());
    }
    Ok(())
}

async fn hash_password(password: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || hash(password, DEFAULT_COST))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn verify_password(password: String, password_hash: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || verify(password, &password_hash))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// POST /api/auth/register
pub async fn register(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RegisterRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), (StatusCode, Json<ErrorResponse>)> {
    // 验证用户名格式
    validate_username(&req.username).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_USERNAME", &e)),
        )
    })?;

    // 验证密码
    validate_password(&req.password).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse::new("INVALID_PASSWORD", &e)),
        )
    })?;

    // 检查用户名是否已存在
    let exists = user::username_exists(&state.db_pool, &req.username)
        .await
        .map_err(|e| {
            tracing::error!("Database error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "内部服务错误")),
            )
        })?;

    if exists {
        return Err((
            StatusCode::CONFLICT,
            Json(ErrorResponse::new("USERNAME_EXISTS", "用户名已存在")),
        ));
    }

    // 哈希密码
    let password_hash = hash_password(req.password.clone()).await.map_err(|e| {
        tracing::error!("Bcrypt error: {:?}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("INTERNAL_ERROR", "内部服务错误")),
        )
    })?;

    // 创建用户
    let user_row = user::create_user(&state.db_pool, &req.username, &password_hash)
        .await
        .map_err(|e| {
            tracing::error!("Create user error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "创建用户失败")),
            )
        })?;

    // 生成 JWT
    let token = generate_token(
        &user_row.id.to_string(),
        &user_row.username,
        &state.config.jwt_secret,
    )
    .map_err(|e| {
        tracing::error!("JWT generation error: {:?}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("INTERNAL_ERROR", "生成令牌失败")),
        )
    })?;

    tracing::info!("User registered: {} ({})", user_row.username, user_row.id);

    Ok((
        StatusCode::CREATED,
        Json(AuthResponse {
            token,
            user: UserInfo {
                id: user_row.id.clone(),
                username: user_row.username,
            },
        }),
    ))
}

/// POST /api/auth/login
pub async fn login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), (StatusCode, Json<ErrorResponse>)> {
    // 查找用户
    let user_row = user::find_by_username(&state.db_pool, &req.username)
        .await
        .map_err(|e| {
            tracing::error!("Database error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse::new("INTERNAL_ERROR", "内部服务错误")),
            )
        })?;

    let user_row = match user_row {
        Some(u) => u,
        None => {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(ErrorResponse::new(
                    "INVALID_CREDENTIALS",
                    "用户名或密码错误",
                )),
            ));
        }
    };

    // 验证密码
    let valid = verify_password(req.password.clone(), user_row.password_hash.clone())
        .await
        .unwrap_or(false);
    if !valid {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse::new(
                "INVALID_CREDENTIALS",
                "用户名或密码错误",
            )),
        ));
    }

    // 生成 JWT
    let token = generate_token(
        &user_row.id.to_string(),
        &user_row.username,
        &state.config.jwt_secret,
    )
    .map_err(|e| {
        tracing::error!("JWT generation error: {:?}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse::new("INTERNAL_ERROR", "生成令牌失败")),
        )
    })?;

    tracing::info!("User logged in: {} ({})", user_row.username, user_row.id);

    Ok((
        StatusCode::OK,
        Json(AuthResponse {
            token,
            user: UserInfo {
                id: user_row.id.clone(),
                username: user_row.username,
            },
        }),
    ))
}

/// GET /api/auth/me — 返回当前登录用户信息
pub async fn whoami(user: crate::api::middleware::AuthenticatedUser) -> Json<UserInfo> {
    Json(UserInfo {
        id: user.user_id,
        username: user.username,
    })
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    /// 不同于运行时，测试中直接测试校验逻辑和 JWT 生成
    #[test]
    fn test_validate_password() {
        assert!(validate_password("short").is_err()); // < 8
        assert!(validate_password("12345678").is_ok()); // =8
        assert!(validate_password("a".repeat(129).as_str()).is_err()); // > 128
        assert!(validate_password("a".repeat(128).as_str()).is_ok()); // =128
    }

    #[test]
    fn test_validate_username() {
        assert!(validate_username("ab").is_err()); // < 3
        assert!(validate_username("abc").is_ok()); // =3
        assert!(validate_username("a".repeat(65).as_str()).is_err()); // > 64
        assert!(validate_username("user_name").is_ok()); // 下划线
        assert!(validate_username("user-name").is_ok()); // 连字符
        assert!(validate_username("user name").is_err()); // 空格
        assert!(validate_username("用户").is_err()); // 中文
        assert!(validate_username("user@name").is_err()); // 特殊字符
    }

    #[test]
    fn test_generate_token() {
        let token = generate_token(
            "550e8400-e29b-41d4-a716-446655440000",
            "testuser",
            "secret_key_123",
        )
        .unwrap();

        // Token 是三段的 JWT 格式
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);

        // 验证可解码
        use jsonwebtoken::{decode, DecodingKey, Validation};
        let token_data = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("secret_key_123".as_bytes()),
            &Validation::default(),
        )
        .unwrap();

        assert_eq!(
            token_data.claims.sub,
            "550e8400-e29b-41d4-a716-446655440000"
        );
        assert_eq!(token_data.claims.username, "testuser");
        assert!(token_data.claims.exp > token_data.claims.iat); // 过期时间在签发之后
    }

    #[test]
    fn test_token_with_wrong_secret() {
        use jsonwebtoken::{decode, DecodingKey, Validation};

        let token = generate_token("user-id", "testuser", "correct_secret").unwrap();

        // 用错误的密钥解码
        let result = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("wrong_secret".as_bytes()),
            &Validation::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_token_expiration() {
        let token = generate_token("user-id", "testuser", "secret").unwrap();

        use jsonwebtoken::{decode, DecodingKey, Validation};
        let token_data = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("secret".as_bytes()),
            &Validation::default(),
        )
        .unwrap();

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as usize;

        // 过期时间应在签发时间后约 7 天
        let expected_exp = token_data.claims.iat + 7 * 24 * 3600;
        assert_eq!(token_data.claims.exp, expected_exp);
        // 过期时间应在未来
        assert!(token_data.claims.exp > now);
    }

    #[test]
    fn test_expired_token() {
        use jsonwebtoken::{encode, EncodingKey, Header};

        // 构造一个已过期的 token
        let claims = Claims {
            sub: "user-id".into(),
            username: "test".into(),
            iat: 1000,
            exp: 1000, // 立即过期
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret("secret".as_bytes()),
        )
        .unwrap();

        use jsonwebtoken::{decode, DecodingKey, Validation};
        let mut validation = Validation::default();
        validation.validate_exp = true;

        let result = decode::<Claims>(
            &token,
            &DecodingKey::from_secret("secret".as_bytes()),
            &validation,
        );
        assert!(result.is_err()); // 过期 token 应解码失败
    }

    #[test]
    fn test_error_response_format() {
        let err = ErrorResponse::new("USERNAME_EXISTS", "用户名已存在");
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains("error"));
        assert!(json.contains("USERNAME_EXISTS"));
        assert!(json.contains("message"));
        assert!(json.contains("用户名已存在"));
    }
}
