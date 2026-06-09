//! 服务端配置
//!
//! 所有配置项通过环境变量读取。
//! 调用 `dotenvy::dotenv()` 应在程序入口处完成，
//! `ServerConfig::from_env()` 仅从当前环境读取。

/// 服务端配置
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// 服务绑定地址，如 "0.0.0.0:3000"
    pub bind_addr: String,
    /// PostgreSQL 连接字符串
    pub database_url: String,
    /// Redis 连接字符串
    pub redis_url: String,
    /// JWT 签名密钥 (HS256)
    pub jwt_secret: String,
    /// 心跳超时秒数（超过此时间无消息则断开）
    pub heartbeat_timeout_secs: u64,
    /// 心跳间隔秒数
    pub heartbeat_interval_secs: u64,
    /// 请求超时秒数（Redis中暂存的pending request）
    pub request_ttl_secs: u64,
    /// WebSocket 最大单帧大小（字节）
    pub ws_max_frame_size: usize,
}

impl ServerConfig {
    /// 从当前进程环境变量加载配置，缺失必填字段会 panic
    ///
    /// 注意：调用方应首先执行 `dotenvy::dotenv()` 以加载 `.env` 文件。
    pub fn from_env() -> Self {
        ServerConfig {
            bind_addr: std::env::var("BIND_ADDR")
                .unwrap_or_else(|_| "0.0.0.0:3000".to_string()),
            database_url: std::env::var("DATABASE_URL")
                .expect("DATABASE_URL must be set"),
            redis_url: std::env::var("REDIS_URL")
                .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string()),
            jwt_secret: std::env::var("JWT_SECRET")
                .expect("JWT_SECRET must be set"),
            heartbeat_timeout_secs: std::env::var("HEARTBEAT_TIMEOUT_SECS")
                .unwrap_or_else(|_| "90".to_string())
                .parse()
                .expect("HEARTBEAT_TIMEOUT_SECS must be a number"),
            heartbeat_interval_secs: std::env::var("HEARTBEAT_INTERVAL_SECS")
                .unwrap_or_else(|_| "30".to_string())
                .parse()
                .expect("HEARTBEAT_INTERVAL_SECS must be a number"),
            request_ttl_secs: std::env::var("REQUEST_TTL_SECS")
                .unwrap_or_else(|_| "60".to_string())
                .parse()
                .expect("REQUEST_TTL_SECS must be a number"),
            ws_max_frame_size: std::env::var("WS_MAX_FRAME_SIZE")
                .unwrap_or_else(|_| "65536".to_string())
                .parse()
                .expect("WS_MAX_FRAME_SIZE must be a number"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// 测试互斥锁：环境变量测试不能并行执行（env var 是全局状态）
    static ENV_TEST_MUTEX: Mutex<()> = Mutex::new(());

    /// 为测试安全设置环境变量的辅助函数
    fn with_test_env<F>(vars: &[(&str, &str)], test_fn: F)
    where
        F: FnOnce(),
    {
        // 处理 Mutex 被 should_panic 测试毒化的情况
        let _lock = ENV_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());

        // 保存并设置环境变量
        let mut saved: Vec<(&str, Option<String>)> = Vec::new();
        for (key, val) in vars {
            saved.push((key, std::env::var(key).ok()));
            std::env::set_var(key, val);
        }

        test_fn();

        // 恢复
        for (key, original) in saved {
            match original {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    #[test]
    fn test_default_values() {
        with_test_env(
            &[
                ("DATABASE_URL", "postgres://localhost/test"),
                ("JWT_SECRET", "test_secret"),
            ],
            || {
                let config = ServerConfig::from_env();
                assert_eq!(config.bind_addr, "0.0.0.0:3000");
                assert_eq!(config.redis_url, "redis://127.0.0.1:6379");
                assert_eq!(config.heartbeat_timeout_secs, 90);
                assert_eq!(config.heartbeat_interval_secs, 30);
                assert_eq!(config.request_ttl_secs, 60);
                assert_eq!(config.ws_max_frame_size, 65536);
            },
        );
    }

    #[test]
    fn test_custom_values() {
        with_test_env(
            &[
                ("DATABASE_URL", "postgres://localhost/test"),
                ("JWT_SECRET", "test_secret"),
                ("BIND_ADDR", "127.0.0.1:8080"),
                ("HEARTBEAT_TIMEOUT_SECS", "120"),
                ("WS_MAX_FRAME_SIZE", "32768"),
            ],
            || {
                let config = ServerConfig::from_env();
                assert_eq!(config.bind_addr, "127.0.0.1:8080");
                assert_eq!(config.heartbeat_timeout_secs, 120);
                assert_eq!(config.ws_max_frame_size, 32768);
            },
        );
    }

    #[test]
    fn test_config_clone() {
        with_test_env(
            &[
                ("DATABASE_URL", "postgres://localhost/test"),
                ("JWT_SECRET", "test_secret"),
            ],
            || {
                let config1 = ServerConfig::from_env();
                let config2 = config1.clone();
                assert_eq!(config1.bind_addr, config2.bind_addr);
                assert_eq!(config1.database_url, config2.database_url);
            },
        );
    }

    #[test]
    fn test_config_debug_format() {
        with_test_env(
            &[
                ("DATABASE_URL", "postgres://localhost/test"),
                ("JWT_SECRET", "test_secret"),
            ],
            || {
                let config = ServerConfig::from_env();
                let debug_str = format!("{:?}", config);
                assert!(debug_str.contains("test_secret"));
            },
        );
    }

    #[test]
    #[should_panic(expected = "DATABASE_URL must be set")]
    fn test_missing_required_fields_panics() {
        let _lock = ENV_TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());

        // 清除必填项
        std::env::remove_var("DATABASE_URL");
        std::env::remove_var("JWT_SECRET");
        let _config = ServerConfig::from_env();
    }
}
