//! 数据模型定义
//!
//! 定义系统中所有核心实体的结构体。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 用户模型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct User {
    /// 用户唯一标识
    pub id: Uuid,
    /// 用户名（唯一）
    pub username: String,
    /// 密码哈希（bcrypt），仅在服务端内部使用，序列化时排除
    #[serde(skip_serializing)]
    pub password_hash: String,
    /// 注册时间
    pub created_at: DateTime<Utc>,
}

/// 设备模型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    /// 设备唯一标识（UUID v4）
    pub device_id: String,
    /// 所属用户 ID（None 表示未绑定）
    pub user_id: Option<Uuid>,
    /// 用户自定义设备名称
    pub device_name: String,
    /// 最后心跳时间
    pub last_seen: DateTime<Utc>,
    /// 在线状态
    pub online: bool,
    /// 注册时间
    pub created_at: DateTime<Utc>,
}

/// CLI 会话状态
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    /// 正在启动
    Starting,
    /// 正在运行
    Running,
    /// 已退出
    Exited,
    /// 已被杀死
    Killed,
    /// 启动失败
    Failed,
}

/// CLI 会话信息
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CliSession {
    /// 会话唯一标识
    pub id: String,
    /// CLI 类型（如 "claude", "codex", "gemini"）
    pub cli_type: String,
    /// 会话状态
    pub status: SessionStatus,
    /// 工作目录
    pub working_dir: String,
    /// 创建时间
    pub created_at: DateTime<Utc>,
    /// 退出码（进程结束后设置）
    pub exit_code: Option<i32>,
}

/// 请求上下文（存储在 Redis 中，用于响应回传路由）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingRequest {
    /// 发起请求的 App 连接 ID
    pub app_conn_id: String,
    /// 目标设备 ID
    pub target_device: String,
    /// 创建时间（用于 TTL 判断）
    pub created_at: DateTime<Utc>,
}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_password_hash_not_serialized() {
        let user = User {
            id: Uuid::new_v4(),
            username: "testuser".into(),
            password_hash: "$2b$12$secret_hash_value".into(),
            created_at: Utc::now(),
        };
        let json = serde_json::to_string(&user).unwrap();
        // 密码哈希不应出现在序列化输出中
        assert!(!json.contains("$2b$12$"));
        assert!(!json.contains("password_hash"));
    }

    #[test]
    fn test_device_binding_optional() {
        // 未绑定的设备
        let device = Device {
            device_id: "dev-unbound".into(),
            user_id: None,
            device_name: "My PC".into(),
            last_seen: Utc::now(),
            online: false,
            created_at: Utc::now(),
        };
        let json = serde_json::to_string(&device).unwrap();
        let restored: Device = serde_json::from_str(&json).unwrap();
        assert!(restored.user_id.is_none());

        // 已绑定的设备
        let bound = r#"{"device_id":"d1","user_id":"550e8400-e29b-41d4-a716-446655440000","device_name":"PC","last_seen":"2026-01-01T00:00:00Z","online":true,"created_at":"2026-01-01T00:00:00Z"}"#;
        let device: Device = serde_json::from_str(bound).unwrap();
        assert!(device.user_id.is_some());
        assert_eq!(
            device.user_id.unwrap(),
            Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap()
        );
    }

    #[test]
    fn test_session_status_serialization() {
        let statuses = vec![
            (SessionStatus::Starting, "\"starting\""),
            (SessionStatus::Running, "\"running\""),
            (SessionStatus::Exited, "\"exited\""),
            (SessionStatus::Killed, "\"killed\""),
            (SessionStatus::Failed, "\"failed\""),
        ];
        for (status, expected) in statuses {
            let json = serde_json::to_string(&status).unwrap();
            assert_eq!(json, expected);
        }
    }

    #[test]
    fn test_cli_session_roundtrip() {
        let session = CliSession {
            id: "sess-123".into(),
            cli_type: "claude".into(),
            status: SessionStatus::Running,
            working_dir: "/home/user/project".into(),
            created_at: Utc::now(),
            exit_code: None,
        };
        let json = serde_json::to_string(&session).unwrap();
        let restored: CliSession = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.id, session.id);
        assert_eq!(restored.cli_type, "claude");
        assert_eq!(restored.status, SessionStatus::Running);
        assert_eq!(restored.working_dir, session.working_dir);
    }
}
