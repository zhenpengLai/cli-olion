//! WebSocket 连接管理器
//!
//! 管理所有设备和 App 的 WebSocket 连接。
//! 对应设计.txt 第 4.3 节 ConnectionManager 结构。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, RwLock};

/// 每个 WebSocket 连接允许排队的待发送消息数。
///
/// 终端输出可能非常密集，使用有界队列避免慢客户端导致服务器内存无限增长。
pub const WS_CHANNEL_CAPACITY: usize = 1024;

/// 单点发送最多等待的时间。
///
/// 设备或 App 长时间不消费消息时，不能让命令转发链路一直挂起。
const WS_SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// WebSocket 消息 — 控制消息走 Text，数据流走 Binary
#[derive(Debug, Clone)]
pub enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
}

impl WsMessage {
    pub fn text(s: impl Into<String>) -> Self {
        WsMessage::Text(s.into())
    }
    pub fn binary(data: Vec<u8>) -> Self {
        WsMessage::Binary(data)
    }
}

/// 设备连接发送器
pub type DeviceSender = mpsc::Sender<WsMessage>;

/// App 连接发送器
pub type AppSender = mpsc::Sender<WsMessage>;

/// WebSocket 连接管理器
///
/// 使用 Arc<RwLock<HashMap>> 管理连接映射。
/// 设备端和 App 端各自维护独立的 sender map。
#[derive(Clone, Default)]
pub struct ConnectionManager {
    /// device_id -> 设备端 WebSocket 消息发送通道
    device_senders: Arc<RwLock<HashMap<String, DeviceSender>>>,
    /// app_conn_id -> App 端 WebSocket 消息发送通道
    app_senders: Arc<RwLock<HashMap<String, AppSender>>>,
    /// device_id -> 订阅该设备的 app_conn_id 列表（用于事件广播）
    device_subscribers: Arc<RwLock<HashMap<String, Vec<String>>>>,
}

impl ConnectionManager {
    /// 创建新的连接管理器
    pub fn new() -> Self {
        ConnectionManager {
            device_senders: Arc::new(RwLock::new(HashMap::new())),
            app_senders: Arc::new(RwLock::new(HashMap::new())),
            device_subscribers: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// 注册设备连接
    pub async fn register_device(&self, device_id: String, tx: DeviceSender) {
        tracing::info!("Device connected: {}", device_id);
        self.device_senders.write().await.insert(device_id, tx);
    }

    /// 注册 App 连接
    pub async fn register_app(&self, conn_id: String, tx: AppSender) {
        tracing::info!("App connected: {}", conn_id);
        self.app_senders.write().await.insert(conn_id, tx);
    }

    /// 注销设备连接
    pub async fn unregister_device(&self, device_id: &str) {
        tracing::info!("Device disconnected: {}", device_id);
        self.device_senders.write().await.remove(device_id);
        // 清理该设备的所有订阅
        self.device_subscribers.write().await.remove(device_id);
    }

    /// 注销 App 连接，并清理其所有订阅
    pub async fn unregister_app(&self, conn_id: &str) {
        tracing::info!("App disconnected: {}", conn_id);
        self.app_senders.write().await.remove(conn_id);

        // 从所有设备的订阅列表中移除该 App
        let mut subscribers = self.device_subscribers.write().await;
        for subs in subscribers.values_mut() {
            subs.retain(|id| id != conn_id);
        }
        // 清理空列表
        subscribers.retain(|_, v| !v.is_empty());
    }

    /// App 订阅某个设备的输出事件
    pub async fn subscribe_device(&self, app_conn_id: &str, device_id: &str) {
        tracing::info!("App {} subscribed to device {}", app_conn_id, device_id);
        let mut subs = self.device_subscribers.write().await;
        let list = subs.entry(device_id.to_string()).or_default();
        if !list.iter().any(|id| id == app_conn_id) {
            list.push(app_conn_id.to_string());
        }
    }

    /// App 取消订阅某个设备
    pub async fn unsubscribe_device(&self, app_conn_id: &str, device_id: &str) {
        tracing::info!("App {} unsubscribed from device {}", app_conn_id, device_id);
        let mut subs = self.device_subscribers.write().await;
        if let Some(list) = subs.get_mut(device_id) {
            list.retain(|id| id != app_conn_id);
            if list.is_empty() {
                subs.remove(device_id);
            }
        }
    }

    /// 发送消息到指定设备
    pub async fn send_to_device(&self, device_id: &str, msg: WsMessage) -> Result<(), SendError> {
        let sender = {
            let senders = self.device_senders.read().await;
            senders
                .get(device_id)
                .cloned()
                .ok_or(SendError::DeviceNotFound)?
        };
        tokio::time::timeout(WS_SEND_TIMEOUT, sender.send(msg))
            .await
            .map_err(|_| SendError::ChannelFull)?
            .map_err(|_| SendError::ChannelClosed)?;
        Ok(())
    }

    /// 发送文本消息到指定设备 (便捷方法)
    pub async fn send_text_to_device(
        &self,
        device_id: &str,
        text: impl Into<String>,
    ) -> Result<(), SendError> {
        self.send_to_device(device_id, WsMessage::text(text)).await
    }

    /// 发送消息到指定 App
    pub async fn send_to_app(&self, app_conn_id: &str, msg: WsMessage) -> Result<(), SendError> {
        let sender = {
            let senders = self.app_senders.read().await;
            senders
                .get(app_conn_id)
                .cloned()
                .ok_or(SendError::AppNotFound)?
        };
        tokio::time::timeout(WS_SEND_TIMEOUT, sender.send(msg))
            .await
            .map_err(|_| SendError::ChannelFull)?
            .map_err(|_| SendError::ChannelClosed)?;
        Ok(())
    }

    /// 发送文本消息到指定 App (便捷方法)
    pub async fn send_text_to_app(
        &self,
        app_conn_id: &str,
        text: impl Into<String>,
    ) -> Result<(), SendError> {
        self.send_to_app(app_conn_id, WsMessage::text(text)).await
    }

    /// 广播消息到订阅某个设备的所有 App
    pub async fn broadcast_to_device_subscribers(&self, device_id: &str, msg: WsMessage) {
        let targets = {
            let subs = self.device_subscribers.read().await;
            let Some(app_ids) = subs.get(device_id) else {
                return;
            };
            let senders = self.app_senders.read().await;
            app_ids
                .iter()
                .filter_map(|app_id| {
                    senders
                        .get(app_id)
                        .cloned()
                        .map(|sender| (app_id.clone(), sender))
                })
                .collect::<Vec<_>>()
        };

        for (app_id, sender) in targets {
            match sender.try_send(msg.clone()) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!("Dropping WS message for slow app {}", app_id);
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    tracing::warn!("Failed to send to app {} (channel closed)", app_id);
                }
            }
        }
    }

    /// 广播文本消息到订阅者 (便捷方法)
    pub async fn broadcast_text_to_subscribers(&self, device_id: &str, text: impl Into<String>) {
        self.broadcast_to_device_subscribers(device_id, WsMessage::text(text))
            .await
    }

    /// 检查设备是否在线
    pub async fn is_device_online(&self, device_id: &str) -> bool {
        self.device_senders.read().await.contains_key(device_id)
    }

    /// 获取当前在线设备数
    pub async fn device_count(&self) -> usize {
        self.device_senders.read().await.len()
    }

    /// 获取当前在线 App 数
    pub async fn app_count(&self) -> usize {
        self.app_senders.read().await.len()
    }

    /// 获取某个设备的订阅者数量
    pub async fn subscriber_count(&self, device_id: &str) -> usize {
        self.device_subscribers
            .read()
            .await
            .get(device_id)
            .map(|v| v.len())
            .unwrap_or(0)
    }
}

/// 发送错误
#[derive(Debug)]
pub enum SendError {
    /// 目标设备不存在（未连接或离线）
    DeviceNotFound,
    /// 目标 App 不存在
    AppNotFound,
    /// 通道已关闭（接收端断开）
    ChannelClosed,
    /// 通道已满且目标端长期没有消费
    ChannelFull,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::DeviceNotFound => write!(f, "Device not found"),
            SendError::AppNotFound => write!(f, "App not found"),
            SendError::ChannelClosed => write!(f, "Channel closed"),
            SendError::ChannelFull => write!(f, "Channel full"),
        }
    }
}

impl std::error::Error for SendError {}

// ==================== 测试 ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_register_and_unregister_device() {
        let hub = ConnectionManager::new();
        assert_eq!(hub.device_count().await, 0);

        let (tx, _rx) = mpsc::channel(WS_CHANNEL_CAPACITY);
        hub.register_device("dev-1".into(), tx).await;
        assert_eq!(hub.device_count().await, 1);
        assert!(hub.is_device_online("dev-1").await);

        hub.unregister_device("dev-1").await;
        assert_eq!(hub.device_count().await, 0);
        assert!(!hub.is_device_online("dev-1").await);
    }

    #[tokio::test]
    async fn test_register_and_unregister_app() {
        let hub = ConnectionManager::new();
        assert_eq!(hub.app_count().await, 0);

        let (tx, _rx) = mpsc::channel(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), tx).await;
        assert_eq!(hub.app_count().await, 1);

        hub.unregister_app("app-1").await;
        assert_eq!(hub.app_count().await, 0);
    }

    #[tokio::test]
    async fn test_subscribe_and_broadcast() {
        let hub = ConnectionManager::new();

        // 注册 App
        let (app_tx, mut app_rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), app_tx).await;

        // 订阅设备
        hub.subscribe_device("app-1", "dev-1").await;
        assert_eq!(hub.subscriber_count("dev-1").await, 1);

        // 广播消息
        hub.broadcast_text_to_subscribers("dev-1", r#"{"type":"event","data":"hello"}"#)
            .await;

        let received = app_rx.recv().await;
        assert!(received.is_some());
        match received.unwrap() {
            WsMessage::Text(t) => assert!(t.contains("hello")),
            _ => panic!("Expected Text message"),
        }
    }

    #[tokio::test]
    async fn test_duplicate_subscribe_is_idempotent() {
        let hub = ConnectionManager::new();

        let (app_tx, _app_rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), app_tx).await;

        hub.subscribe_device("app-1", "dev-1").await;
        hub.subscribe_device("app-1", "dev-1").await;

        assert_eq!(hub.subscriber_count("dev-1").await, 1);
    }

    #[tokio::test]
    async fn test_unsubscribe_cleans_up() {
        let hub = ConnectionManager::new();

        let (tx, _rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), tx).await;

        hub.subscribe_device("app-1", "dev-1").await;
        assert_eq!(hub.subscriber_count("dev-1").await, 1);

        hub.unsubscribe_device("app-1", "dev-1").await;
        assert_eq!(hub.subscriber_count("dev-1").await, 0);
    }

    #[tokio::test]
    async fn test_send_to_device() {
        let hub = ConnectionManager::new();

        let (tx, mut rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_device("dev-1".into(), tx).await;

        let result = hub.send_text_to_device("dev-1", r#"{"type":"ping"}"#).await;
        assert!(result.is_ok());

        let received = rx.recv().await;
        match received {
            Some(WsMessage::Text(t)) => assert_eq!(t, r#"{"type":"ping"}"#),
            _ => panic!("Expected Text message"),
        }
    }

    #[tokio::test]
    async fn test_send_to_nonexistent_device() {
        let hub = ConnectionManager::new();
        let result = hub.send_text_to_device("ghost", "{}").await;
        assert!(result.is_err());
        match result.unwrap_err() {
            SendError::DeviceNotFound => {}
            e => panic!("Expected DeviceNotFound, got {:?}", e),
        }
    }

    #[tokio::test]
    async fn test_send_to_nonexistent_app() {
        let hub = ConnectionManager::new();
        let result = hub.send_text_to_app("ghost", "{}").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_binary_message_relay() {
        let hub = ConnectionManager::new();

        let (app_tx, mut app_rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), app_tx).await;
        hub.subscribe_device("app-1", "dev-1").await;

        hub.broadcast_to_device_subscribers("dev-1", WsMessage::binary(vec![0x01, 0x02, 0x03]))
            .await;

        let received = app_rx.recv().await;
        assert!(received.is_some());
        match received.unwrap() {
            WsMessage::Binary(data) => assert_eq!(data, vec![0x01, 0x02, 0x03]),
            _ => panic!("Expected Binary message"),
        }
    }

    #[tokio::test]
    async fn test_unregister_app_cleans_subscriptions() {
        let hub = ConnectionManager::new();

        let (tx1, _rx1) = mpsc::channel(WS_CHANNEL_CAPACITY);
        let (tx2, _rx2) = mpsc::channel(WS_CHANNEL_CAPACITY);
        hub.register_app("app-1".into(), tx1).await;
        hub.register_app("app-2".into(), tx2).await;

        hub.subscribe_device("app-1", "dev-1").await;
        hub.subscribe_device("app-2", "dev-1").await;
        assert_eq!(hub.subscriber_count("dev-1").await, 2);

        // 注销 app-1，订阅应只剩 app-2
        hub.unregister_app("app-1").await;
        assert_eq!(hub.subscriber_count("dev-1").await, 1);

        // app-2 的 sender 应还存在
        assert_eq!(hub.app_count().await, 1);
    }

    #[tokio::test]
    async fn test_multiple_devices() {
        let hub = ConnectionManager::new();

        let (tx1, _rx1) = mpsc::channel(WS_CHANNEL_CAPACITY);
        let (tx2, _rx2) = mpsc::channel(WS_CHANNEL_CAPACITY);
        hub.register_device("dev-1".into(), tx1).await;
        hub.register_device("dev-2".into(), tx2).await;

        assert_eq!(hub.device_count().await, 2);
        assert!(hub.is_device_online("dev-1").await);
        assert!(hub.is_device_online("dev-2").await);

        hub.unregister_device("dev-1").await;
        assert_eq!(hub.device_count().await, 1);
        assert!(!hub.is_device_online("dev-1").await);
        assert!(hub.is_device_online("dev-2").await);
    }

    #[tokio::test]
    async fn test_channel_closed_on_send() {
        let hub = ConnectionManager::new();

        let (tx, rx) = mpsc::channel::<WsMessage>(WS_CHANNEL_CAPACITY);
        hub.register_device("dev-1".into(), tx).await;

        // 关闭接收端
        drop(rx);

        let result = hub.send_text_to_device("dev-1", "test").await;
        assert!(result.is_err());
        match result.unwrap_err() {
            SendError::ChannelClosed => {}
            e => panic!("Expected ChannelClosed, got {:?}", e),
        }
    }
}
