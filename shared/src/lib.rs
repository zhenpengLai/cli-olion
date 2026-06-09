//! 多CLI远程管理系统 — 共享类型定义
//!
//! 该 crate 定义服务器、被控端（Tauri 桌面）、控制端（Tauri App）
//! 之间所有通信协议的类型。

pub mod models;
pub mod protocol;
pub mod rpc;
