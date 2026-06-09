//! 设备模型 — 数据库 CRUD 操作

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// 数据库设备行
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DeviceRow {
    pub device_id: String,
    pub user_id: Option<Uuid>,
    pub device_name: String,
    pub last_seen: DateTime<Utc>,
    pub online: bool,
    pub created_at: DateTime<Utc>,
}

/// 注册新设备（或更新已存在设备的信息）
pub async fn upsert_device(
    pool: &PgPool,
    device_id: &str,
    device_name: &str,
    user_id: Option<Uuid>,
) -> Result<DeviceRow> {
    let row = sqlx::query_as::<_, DeviceRow>(
        r#"INSERT INTO devices (device_id, user_id, device_name)
           VALUES ($1, $2, $3)
           ON CONFLICT (device_id)
           DO UPDATE SET device_name = EXCLUDED.device_name, user_id = COALESCE(devices.user_id, EXCLUDED.user_id), last_seen = NOW()
           RETURNING *"#
    )
    .bind(device_id)
    .bind(user_id)
    .bind(device_name)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// 绑定设备到用户
pub async fn bind_device(
    pool: &PgPool,
    device_id: &str,
    user_id: Uuid,
) -> Result<Option<DeviceRow>> {
    let row = sqlx::query_as::<_, DeviceRow>(
        "UPDATE devices SET user_id = $2 WHERE device_id = $1 RETURNING *"
    )
    .bind(device_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 更新设备在线状态
pub async fn update_online_status(
    pool: &PgPool,
    device_id: &str,
    online: bool,
) -> Result<()> {
    sqlx::query(
        "UPDATE devices SET online = $2, last_seen = NOW() WHERE device_id = $1"
    )
    .bind(device_id)
    .bind(online)
    .execute(pool)
    .await?;
    Ok(())
}

/// 获取用户绑定的设备列表
pub async fn list_by_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<DeviceRow>> {
    let rows = sqlx::query_as::<_, DeviceRow>(
        "SELECT * FROM devices WHERE user_id = $1 ORDER BY last_seen DESC"
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// 通过 device_id 查找设备
pub async fn find_by_device_id(pool: &PgPool, device_id: &str) -> Result<Option<DeviceRow>> {
    let row = sqlx::query_as::<_, DeviceRow>(
        "SELECT * FROM devices WHERE device_id = $1"
    )
    .bind(device_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 检查设备是否属于指定用户
pub async fn belongs_to_user(
    pool: &PgPool,
    device_id: &str,
    user_id: Uuid,
) -> Result<bool> {
    let belongs = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM devices WHERE device_id = $1 AND user_id = $2)"
    )
    .bind(device_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(belongs)
}

/// 将离线超过指定秒数的设备标记为离线
pub async fn mark_stale_devices_offline(
    pool: &PgPool,
    timeout_secs: i64,
) -> Result<u64> {
    let result = sqlx::query(
        "UPDATE devices SET online = FALSE
         WHERE online = TRUE
         AND last_seen < NOW() - ($1 || ' seconds')::INTERVAL"
    )
    .bind(timeout_secs)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires running PostgreSQL with migrations"]
    async fn test_device_lifecycle() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = sqlx::PgPool::connect(&url).await.unwrap();

        let user_id = Uuid::new_v4();

        // 注册设备
        let device = upsert_device(&pool, "dev-test-1", "My PC", None)
            .await
            .unwrap();
        assert_eq!(device.device_id, "dev-test-1");
        assert_eq!(device.device_name, "My PC");
        assert!(device.user_id.is_none());

        // 绑定到用户
        let bound = bind_device(&pool, "dev-test-1", user_id).await.unwrap();
        assert!(bound.is_some());
        assert_eq!(bound.unwrap().user_id, Some(user_id));

        // 检查归属
        assert!(
            belongs_to_user(&pool, "dev-test-1", user_id)
                .await
                .unwrap()
        );
        assert!(
            !belongs_to_user(&pool, "dev-test-1", Uuid::new_v4())
                .await
                .unwrap()
        );

        // 更新在线状态
        update_online_status(&pool, "dev-test-1", true).await.unwrap();
        let found = find_by_device_id(&pool, "dev-test-1").await.unwrap();
        assert!(found.is_some());
        assert!(found.unwrap().online);

        // 列表
        let devices = list_by_user(&pool, user_id).await.unwrap();
        assert_eq!(devices.len(), 1);
    }

    #[tokio::test]
    #[ignore = "requires running PostgreSQL with migrations"]
    async fn test_device_not_found() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = sqlx::PgPool::connect(&url).await.unwrap();

        let result = find_by_device_id(&pool, "nonexistent-device").await.unwrap();
        assert!(result.is_none());

        let result = bind_device(&pool, "nonexistent-device", Uuid::new_v4()).await.unwrap();
        assert!(result.is_none());
    }
}
