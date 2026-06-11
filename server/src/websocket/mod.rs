//! WebSocket 服务模块
//!
//! 拆分文件：
//! - `hub.rs` — 连接管理器 ConnectionManager
//! - `device_handler.rs` — 被控端 WS 处理
//! - `app_handler.rs` — 控制端 WS 处理

pub mod app_handler;
pub mod device_handler;
pub mod hub;
