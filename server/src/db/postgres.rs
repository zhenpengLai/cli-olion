//! PostgreSQL 连接池管理与迁移

use anyhow::Result;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::migrate::Migrator;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// 创建 PostgreSQL 连接池并执行迁移
///
/// # 参数
/// - `database_url`: PostgreSQL 连接字符串
/// - `max_connections`: 连接池最大连接数
pub async fn create_pool(database_url: &str, max_connections: u32) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(database_url)
        .await?;

    // 执行迁移
    MIGRATOR.run(&pool).await?;

    Ok(pool)
}

/// 健康检查：ping 数据库
pub async fn health_check(pool: &PgPool) -> Result<()> {
    sqlx::query("SELECT 1")
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    // 注意：这些测试需要实际的 PostgreSQL 连接
    // 在 CI 中通过 testcontainers 或 Docker Compose 提供

    /// 测试 pool 创建（需要 DATABASE_URL 环境变量）
    /// 使用 #[ignore] 标记，仅在明确指定时运行
    #[tokio::test]
    #[ignore = "requires running PostgreSQL"]
    async fn test_create_pool() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = super::create_pool(&url, 2).await;
        assert!(pool.is_ok(), "Failed to create pool: {:?}", pool.err());
    }

    #[tokio::test]
    #[ignore = "requires running PostgreSQL"]
    async fn test_health_check() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = super::create_pool(&url, 2).await.unwrap();
        let result = super::health_check(&pool).await;
        assert!(result.is_ok());
    }
}
