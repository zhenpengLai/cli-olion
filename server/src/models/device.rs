//! 设备模型 — SQLite CRUD

use anyhow::Result;
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DeviceRow {
    pub device_id: String,
    pub user_id: Option<String>,
    pub device_name: String,
    pub last_seen: String,
    pub online: bool,
    pub created_at: String,
}

pub async fn upsert_device(
    pool: &SqlitePool,
    device_id: &str,
    device_name: &str,
    user_id: Option<&str>,
) -> Result<DeviceRow> {
    let row = sqlx::query_as::<_, DeviceRow>(
        "INSERT INTO devices (device_id, user_id, device_name) VALUES (?, ?, ?)
         ON CONFLICT(device_id) DO UPDATE SET device_name=excluded.device_name, last_seen=datetime('now')
         RETURNING *"
    ).bind(device_id).bind(user_id).bind(device_name).fetch_one(pool).await?;
    Ok(row)
}

pub async fn bind_device(
    pool: &SqlitePool,
    device_id: &str,
    user_id: &str,
) -> Result<Option<DeviceRow>> {
    let row = sqlx::query_as::<_, DeviceRow>(
        "UPDATE devices SET user_id=? WHERE device_id=? RETURNING *",
    )
    .bind(user_id)
    .bind(device_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn update_online_status(pool: &SqlitePool, device_id: &str, online: bool) -> Result<()> {
    sqlx::query("UPDATE devices SET online=?, last_seen=datetime('now') WHERE device_id=?")
        .bind(online)
        .bind(device_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_by_user(pool: &SqlitePool, user_id: &str) -> Result<Vec<DeviceRow>> {
    let rows = sqlx::query_as::<_, DeviceRow>(
        "SELECT * FROM devices WHERE user_id=? ORDER BY last_seen DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn find_by_device_id(pool: &SqlitePool, device_id: &str) -> Result<Option<DeviceRow>> {
    let row = sqlx::query_as::<_, DeviceRow>("SELECT * FROM devices WHERE device_id=?")
        .bind(device_id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn belongs_to_user(pool: &SqlitePool, device_id: &str, user_id: &str) -> Result<bool> {
    let belongs = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM devices WHERE device_id=? AND user_id=?)",
    )
    .bind(device_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(belongs)
}
