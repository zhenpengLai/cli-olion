//! HTTP REST API 模块
//!
//! 拆分文件：
//! - `auth.rs` — 用户注册/登录
//! - `device.rs` — 设备绑定/列表
//! - `middleware.rs` — JWT 认证中间件

pub mod auth;
pub mod device;
pub mod middleware;
pub mod security;
