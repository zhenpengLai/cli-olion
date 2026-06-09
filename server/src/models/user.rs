//! 用户模型 — 数据库 CRUD 操作

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// 数据库用户行
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

/// 创建用户
pub async fn create_user(
    pool: &PgPool,
    username: &str,
    password_hash: &str,
) -> Result<UserRow> {
    let row = sqlx::query_as::<_, UserRow>(
        "INSERT INTO users (username, password_hash) VALUES ($1, $2) RETURNING *"
    )
    .bind(username)
    .bind(password_hash)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// 通过用户名查找用户
pub async fn find_by_username(pool: &PgPool, username: &str) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>(
        "SELECT * FROM users WHERE username = $1"
    )
    .bind(username)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 通过 ID 查找用户
pub async fn find_by_id(pool: &PgPool, id: Uuid) -> Result<Option<UserRow>> {
    let row = sqlx::query_as::<_, UserRow>(
        "SELECT * FROM users WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 检查用户名是否已存在
pub async fn username_exists(pool: &PgPool, username: &str) -> Result<bool> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE username = $1)"
    )
    .bind(username)
    .fetch_one(pool)
    .await?;
    Ok(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires running PostgreSQL with migrations"]
    async fn test_create_and_find_user() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = sqlx::PgPool::connect(&url).await.unwrap();

        let user = create_user(&pool, "testuser1", "$2b$12$hash")
            .await
            .unwrap();

        assert_eq!(user.username, "testuser1");
        assert_eq!(user.password_hash, "$2b$12$hash");
        assert!(!user.id.is_nil());

        // 查找
        let found = find_by_username(&pool, "testuser1").await.unwrap();
        assert!(found.is_some());
        assert_eq!(found.unwrap().id, user.id);

        // 查找不存在的用户
        let not_found = find_by_username(&pool, "nonexistent").await.unwrap();
        assert!(not_found.is_none());

        // 检查存在性
        assert!(username_exists(&pool, "testuser1").await.unwrap());
        assert!(!username_exists(&pool, "nonexistent").await.unwrap());
    }

    #[tokio::test]
    #[ignore = "requires running PostgreSQL with migrations"]
    async fn test_duplicate_username() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/test".into());

        let pool = sqlx::PgPool::connect(&url).await.unwrap();

        let _ = create_user(&pool, "unique_user", "hash1").await.unwrap();

        // 重复用户名应该失败
        let result = create_user(&pool, "unique_user", "hash2").await;
        assert!(result.is_err());
    }
}
