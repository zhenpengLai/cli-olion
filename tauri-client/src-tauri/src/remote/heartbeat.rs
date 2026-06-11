//! 心跳与重连工具函数

use std::time::Duration;

/// 指数退避延迟: min(base * 2^(attempt-1), max)
pub fn exponential_backoff(attempt: u32, base: Duration, max: Duration) -> Duration {
    let delay = base.as_secs() * 2u64.pow(attempt.saturating_sub(1));
    Duration::from_secs(delay.min(max.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_exponential_backoff() {
        let b = Duration::from_secs(1);
        let m = Duration::from_secs(60);
        assert_eq!(exponential_backoff(1, b, m).as_secs(), 1);
        assert_eq!(exponential_backoff(3, b, m).as_secs(), 4);
        assert_eq!(exponential_backoff(7, b, m).as_secs(), 60);
    }
}
