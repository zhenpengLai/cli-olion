//! 服务端配置 — 从环境变量加载

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    /// SQLite 数据库文件路径
    pub database_path: String,
    pub jwt_secret: String,
    pub heartbeat_timeout_secs: u64,
    pub heartbeat_interval_secs: u64,
    pub request_ttl_secs: u64,
    pub ws_max_frame_size: usize,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        ServerConfig {
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into()),
            database_path: std::env::var("DATABASE_PATH")
                .unwrap_or_else(|_| "data/cli_remote.db".into()),
            jwt_secret: std::env::var("JWT_SECRET").expect("JWT_SECRET must be set"),
            heartbeat_timeout_secs: env_u64("HEARTBEAT_TIMEOUT_SECS", 90),
            heartbeat_interval_secs: env_u64("HEARTBEAT_INTERVAL_SECS", 30),
            request_ttl_secs: env_u64("REQUEST_TTL_SECS", 60),
            ws_max_frame_size: env_usize("WS_MAX_FRAME_SIZE", 65536),
        }
    }
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    static M: Mutex<()> = Mutex::new(());
    fn set(k: &str, v: &str) {
        std::env::set_var(k, v);
    }

    #[test]
    fn test_defaults() {
        let _l = M.lock().unwrap_or_else(|e| e.into_inner());
        set("JWT_SECRET", "s");
        set("DATABASE_PATH", "test.db");
        let c = ServerConfig::from_env();
        assert_eq!(c.bind_addr, "127.0.0.1:3000");
        assert_eq!(c.heartbeat_timeout_secs, 90);
    }
    #[test]
    #[should_panic(expected = "JWT_SECRET must be set")]
    fn test_missing_jwt() {
        let _l = M.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("JWT_SECRET");
        ServerConfig::from_env();
    }
}
