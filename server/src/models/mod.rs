//! 数据模型模块
//!
//! 数据库模型定义和 CRUD 操作。
//! 注意：与 `shared::models` 的关系：
//! - `shared::models` 定义纯数据结构（用于序列化传输）
//! - `server::models` 定义数据库模型（用于 sqlx 查询）

pub mod user;
pub mod device;
