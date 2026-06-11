//! 设备管理 API

use crate::api::middleware::AuthenticatedUser;
use crate::models::device as dm;
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct RegisterDeviceRequest {
    pub device_id: String,
    pub device_name: String,
}

#[derive(Debug, Serialize)]
pub struct DeviceResponse {
    pub device_id: String,
    pub user_id: Option<String>,
    pub device_name: String,
    pub last_seen: String,
    pub online: bool,
    pub created_at: String,
}

impl From<dm::DeviceRow> for DeviceResponse {
    fn from(r: dm::DeviceRow) -> Self {
        DeviceResponse {
            device_id: r.device_id,
            user_id: r.user_id,
            device_name: r.device_name,
            last_seen: r.last_seen,
            online: r.online,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

pub async fn register_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Json(req): Json<RegisterDeviceRequest>,
) -> Result<(StatusCode, Json<DeviceResponse>), (StatusCode, Json<ErrorResponse>)> {
    if req.device_id.trim().is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "INVALID_DEVICE_ID",
            "设备ID不能为空",
        );
    }
    if req.device_name.trim().is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "INVALID_DEVICE_NAME",
            "设备名称不能为空",
        );
    }

    let d = dm::upsert_device(
        &state.db_pool,
        &req.device_id,
        &req.device_name,
        Some(&user.user_id),
    )
    .await
    .map_err(|e| internal_err(e))?;
    Ok((StatusCode::CREATED, Json(DeviceResponse::from(d))))
}

pub async fn bind_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Path(device_id): Path<String>,
) -> Result<(StatusCode, Json<DeviceResponse>), (StatusCode, Json<ErrorResponse>)> {
    let d = dm::bind_device(&state.db_pool, &device_id, &user.user_id)
        .await
        .map_err(|e| internal_err(e))?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    error: "DEVICE_NOT_FOUND".into(),
                    message: "设备不存在".into(),
                }),
            )
        })?;
    Ok((StatusCode::OK, Json(DeviceResponse::from(d))))
}

pub async fn list_devices(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
) -> Result<Json<Vec<DeviceResponse>>, (StatusCode, Json<ErrorResponse>)> {
    let devices = dm::list_by_user(&state.db_pool, &user.user_id)
        .await
        .map_err(|e| internal_err(e))?;
    Ok(Json(
        devices.into_iter().map(DeviceResponse::from).collect(),
    ))
}

pub async fn get_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Path(device_id): Path<String>,
) -> Result<Json<DeviceResponse>, (StatusCode, Json<ErrorResponse>)> {
    let d = dm::find_by_device_id(&state.db_pool, &device_id)
        .await
        .map_err(|e| internal_err(e))?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    error: "DEVICE_NOT_FOUND".into(),
                    message: "设备不存在".into(),
                }),
            )
        })?;
    if d.user_id.as_deref() != Some(&user.user_id) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ErrorResponse {
                error: "FORBIDDEN".into(),
                message: "无权访问".into(),
            }),
        ));
    }
    Ok(Json(DeviceResponse::from(d)))
}

#[derive(Debug, Deserialize)]
pub struct RenameDeviceRequest {
    pub device_name: String,
}

pub async fn rename_device(
    State(state): State<Arc<AppState>>,
    user: AuthenticatedUser,
    Path(device_id): Path<String>,
    Json(req): Json<RenameDeviceRequest>,
) -> Result<Json<DeviceResponse>, (StatusCode, Json<ErrorResponse>)> {
    if req.device_name.trim().is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "INVALID_DEVICE_NAME",
            "设备名称不能为空",
        );
    }
    // 验证设备属于当前用户
    if !dm::belongs_to_user(&state.db_pool, &device_id, &user.user_id)
        .await
        .map_err(|e| internal_err(e))?
    {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "无权操作此设备");
    }
    let d = dm::upsert_device(
        &state.db_pool,
        &device_id,
        req.device_name.trim(),
        Some(&user.user_id),
    )
    .await
    .map_err(|e| internal_err(e))?;
    Ok(Json(DeviceResponse::from(d)))
}

fn err<T>(s: StatusCode, e: &str, m: &str) -> Result<T, (StatusCode, Json<ErrorResponse>)> {
    Err((
        s,
        Json(ErrorResponse {
            error: e.into(),
            message: m.into(),
        }),
    ))
}
fn internal_err(e: impl std::fmt::Debug) -> (StatusCode, Json<ErrorResponse>) {
    tracing::error!("{:?}", e);
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: "INTERNAL_ERROR".into(),
            message: "内部错误".into(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_device_response_from_row() {
        let r = dm::DeviceRow {
            device_id: "d1".into(),
            user_id: Some("u1".into()),
            device_name: "PC".into(),
            last_seen: "2026-01-01".into(),
            online: true,
            created_at: "2026-01-01".into(),
        };
        let resp = DeviceResponse::from(r);
        assert_eq!(resp.device_id, "d1");
        assert!(resp.user_id.is_some());
    }
}
