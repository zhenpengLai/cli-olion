//! 设备管理 API
//!
//! ## 端点
//! - `POST   /api/devices`                       — 注册/更新设备
//! - `POST   /api/devices/{device_id}/bind`      — 绑定设备到当前用户
//! - `GET    /api/devices`                       — 获取当前用户的设备列表
//! - `GET    /api/devices/{device_id}`           — 获取单个设备信息
//!
//! 所有端点均需 JWT 认证。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::api::middleware::AuthenticatedUser;
use crate::models::device as device_model;
use crate::AppState;

/// 注册设备请求体
#[derive(Debug, Deserialize)]
pub struct RegisterDeviceRequest {
    /// 客户端生成的设备唯一标识（UUID v4）
    pub device_id: String,
    /// 用户自定义设备名称
    pub device_name: String,
}

/// 设备信息响应体
#[derive(Debug, Serialize)]
pub struct DeviceResponse {
    pub device_id: String,
    pub user_id: Option<String>,
    pub device_name: String,
    pub last_seen: String, // ISO 8601
    pub online: bool,
    pub created_at: String,
}

impl From<device_model::DeviceRow> for DeviceResponse {
    fn from(row: device_model::DeviceRow) -> Self {
        DeviceResponse {
            device_id: row.device_id,
            user_id: row.user_id.map(|id| id.to_string()),
            device_name: row.device_name,
            last_seen: row.last_seen.to_rfc3339(),
            online: row.online,
            created_at: row.created_at.to_rfc3339(),
        }
    }
}

/// 错误响应
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

/// POST /api/devices — 注册新设备
pub async fn register_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Json(req): Json<RegisterDeviceRequest>,
) -> Result<(StatusCode, Json<DeviceResponse>), (StatusCode, Json<ErrorResponse>)> {
    // 验证设备 ID
    if req.device_id.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "INVALID_DEVICE_ID".into(),
                message: "设备ID不能为空".into(),
            }),
        ));
    }

    // 验证设备名称
    if req.device_name.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "INVALID_DEVICE_NAME".into(),
                message: "设备名称不能为空".into(),
            }),
        ));
    }
    if req.device_name.len() > 128 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "INVALID_DEVICE_NAME".into(),
                message: "设备名称最多 128 个字符".into(),
            }),
        ));
    }

    let user_id = uuid::Uuid::parse_str(&user.user_id).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "INTERNAL_ERROR".into(),
                message: "用户ID格式错误".into(),
            }),
        )
    })?;

    let device = device_model::upsert_device(
        &state.db_pool,
        &req.device_id,
        &req.device_name,
        Some(user_id),
    )
    .await
    .map_err(|e| {
        tracing::error!("Register device error: {:?}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "INTERNAL_ERROR".into(),
                message: "注册设备失败".into(),
            }),
        )
    })?;

    tracing::info!(
        "Device registered: {} by user {}",
        device.device_id,
        user.username
    );

    Ok((StatusCode::CREATED, Json(DeviceResponse::from(device))))
}

/// POST /api/devices/{device_id}/bind — 绑定设备到当前用户
pub async fn bind_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Path(device_id): Path<String>,
) -> Result<(StatusCode, Json<DeviceResponse>), (StatusCode, Json<ErrorResponse>)> {
    if device_id.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "INVALID_DEVICE_ID".into(),
                message: "设备ID不能为空".into(),
            }),
        ));
    }

    let user_id = uuid::Uuid::parse_str(&user.user_id).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "INTERNAL_ERROR".into(),
                message: "用户ID格式错误".into(),
            }),
        )
    })?;

    let device = device_model::bind_device(&state.db_pool, &device_id, user_id)
        .await
        .map_err(|e| {
            tracing::error!("Bind device error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "INTERNAL_ERROR".into(),
                    message: "绑定设备失败".into(),
                }),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    error: "DEVICE_NOT_FOUND".into(),
                    message: "设备不存在".into(),
                }),
            )
        })?;

    tracing::info!(
        "Device bound: {} to user {}",
        device.device_id,
        user.username
    );

    Ok((StatusCode::OK, Json(DeviceResponse::from(device))))
}

/// GET /api/devices — 获取已绑定设备列表
pub async fn list_devices(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
) -> Result<Json<Vec<DeviceResponse>>, (StatusCode, Json<ErrorResponse>)> {
    let user_id = uuid::Uuid::parse_str(&user.user_id).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "INTERNAL_ERROR".into(),
                message: "用户ID格式错误".into(),
            }),
        )
    })?;

    let devices = device_model::list_by_user(&state.db_pool, user_id)
        .await
        .map_err(|e| {
            tracing::error!("List devices error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "INTERNAL_ERROR".into(),
                    message: "获取设备列表失败".into(),
                }),
            )
        })?;

    Ok(Json(
        devices.into_iter().map(DeviceResponse::from).collect(),
    ))
}

/// GET /api/devices/{device_id} — 获取单个设备信息
pub async fn get_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Path(device_id): Path<String>,
) -> Result<Json<DeviceResponse>, (StatusCode, Json<ErrorResponse>)> {
    let device = device_model::find_by_device_id(&state.db_pool, &device_id)
        .await
        .map_err(|e| {
            tracing::error!("Get device error: {:?}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "INTERNAL_ERROR".into(),
                    message: "获取设备信息失败".into(),
                }),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    error: "DEVICE_NOT_FOUND".into(),
                    message: "设备不存在".into(),
                }),
            )
        })?;

    // 安全校验：只能查看自己绑定的设备
    let user_id = uuid::Uuid::parse_str(&user.user_id).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "INTERNAL_ERROR".into(),
                message: "用户ID格式错误".into(),
            }),
        )
    })?;

    if device.user_id != Some(user_id) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse {
                error: "FORBIDDEN".into(),
                message: "无权访问此设备".into(),
            }),
        ));
    }

    Ok(Json(DeviceResponse::from(device)))
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_device_response_from_row() {
        use chrono::Utc;
        let row = device_model::DeviceRow {
            device_id: "dev-1".into(),
            user_id: Some(uuid::Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap()),
            device_name: "My PC".into(),
            last_seen: Utc::now(),
            online: true,
            created_at: Utc::now(),
        };

        let resp = DeviceResponse::from(row);
        assert_eq!(resp.device_id, "dev-1");
        assert_eq!(resp.device_name, "My PC");
        assert_eq!(resp.online, true);
        assert!(resp.user_id.is_some());
        assert!(!resp.last_seen.is_empty());
        assert!(!resp.created_at.is_empty());
    }

    #[test]
    fn test_device_response_unbound() {
        use chrono::Utc;
        let row = device_model::DeviceRow {
            device_id: "dev-2".into(),
            user_id: None,
            device_name: "Unbound PC".into(),
            last_seen: Utc::now(),
            online: false,
            created_at: Utc::now(),
        };

        let resp = DeviceResponse::from(row);
        assert!(resp.user_id.is_none());
        assert_eq!(resp.online, false);
    }

    #[test]
    fn test_error_response_format() {
        let err = ErrorResponse {
            error: "DEVICE_NOT_FOUND".into(),
            message: "设备不存在".into(),
        };
        assert_eq!(err.error, "DEVICE_NOT_FOUND");
        assert_eq!(err.message, "设备不存在");
    }
}
