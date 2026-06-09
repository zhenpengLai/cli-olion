//! 心跳管理与断线重连
//!
//! 提供心跳定时器和指数退避重连逻辑。

use std::time::Duration;
use tokio::sync::watch;

/// 心跳配置
#[derive(Debug, Clone)]
pub struct HeartbeatConfig {
    /// 心跳间隔
    pub interval: Duration,
    /// 超时时间（超过此时间未收到 pong 则认为断开）
    pub timeout: Duration,
    /// 重连初始延迟
    pub reconnect_base: Duration,
    /// 重连最大延迟
    pub reconnect_max: Duration,
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        HeartbeatConfig {
            interval: Duration::from_secs(30),
            timeout: Duration::from_secs(90),
            reconnect_base: Duration::from_secs(1),
            reconnect_max: Duration::from_secs(60),
        }
    }
}

/// 计算指数退避延迟
///
/// 从 base 开始，每次翻倍，不超过 max。
/// 公式：min(base * 2^(attempt-1), max)
pub fn exponential_backoff(attempt: u32, base: Duration, max: Duration) -> Duration {
    let delay = base.as_secs() * 2u64.pow(attempt.saturating_sub(1));
    Duration::from_secs(delay.min(max.as_secs()))
}

/// 心跳管理器
pub struct HeartbeatManager {
    config: HeartbeatConfig,
    cancel_tx: watch::Sender<bool>,
}

impl HeartbeatManager {
    pub fn new(config: HeartbeatConfig) -> Self {
        let (cancel_tx, _) = watch::channel(false);
        HeartbeatManager { config, cancel_tx }
    }

    pub fn cancel_sender(&self) -> watch::Sender<bool> {
        self.cancel_tx.clone()
    }

    /// 启动心跳循环
    pub async fn run<F>(&self, mut send_ping: F)
    where
        F: FnMut() -> bool, // 返回 true 表示 pong 已收到
    {
        let mut cancel_rx = self.cancel_tx.subscribe();
        let mut interval = tokio::time::interval(self.config.interval);

        loop {
            tokio::select! {
                _ = interval.tick() => {
                    // 发送 ping
                    if !send_ping() {
                        tracing::warn!("Heartbeat failed");
                    }
                }
                _ = cancel_rx.changed() => {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exponential_backoff() {
        let base = Duration::from_secs(1);
        let max = Duration::from_secs(60);

        assert_eq!(exponential_backoff(0, base, max).as_secs(), 1);
        assert_eq!(exponential_backoff(1, base, max).as_secs(), 1);
        assert_eq!(exponential_backoff(2, base, max).as_secs(), 2);
        assert_eq!(exponential_backoff(3, base, max).as_secs(), 4);
        assert_eq!(exponential_backoff(4, base, max).as_secs(), 8);
        assert_eq!(exponential_backoff(5, base, max).as_secs(), 16);
        assert_eq!(exponential_backoff(6, base, max).as_secs(), 32);
        assert_eq!(exponential_backoff(7, base, max).as_secs(), 60); // capped at max
        assert_eq!(exponential_backoff(10, base, max).as_secs(), 60); // capped
    }

    #[test]
    fn test_default_heartbeat_config() {
        let config = HeartbeatConfig::default();
        assert_eq!(config.interval, Duration::from_secs(30));
        assert_eq!(config.timeout, Duration::from_secs(90));
        assert_eq!(config.reconnect_base, Duration::from_secs(1));
        assert_eq!(config.reconnect_max, Duration::from_secs(60));
    }
}
