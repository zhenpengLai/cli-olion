//! 多CLI远程管理系统 — 公网服务器入口
//!
//! 启动 Axum HTTP 服务，注册路由。

mod api;
mod config;
mod db;
mod models;
mod relay;
mod websocket;

use anyhow::Result;
use axum::{middleware, routing::{get, post}, Router};
use std::sync::Arc;

/// 全局应用状态
pub struct AppState {
    /// 服务端配置
    pub config: config::ServerConfig,
    /// PostgreSQL 连接池
    pub db_pool: sqlx::PgPool,
    /// Redis 多路复用连接
    pub redis_conn: redis::aio::MultiplexedConnection,
    /// WebSocket 连接管理器
    pub ws_hub: websocket::hub::ConnectionManager,
}

/// 健康检查端点
async fn health_check() -> &'static str {
    "OK"
}

/// 启动服务器
async fn run() -> Result<()> {
    // 初始化 tracing 日志
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info,tower_http=info".into()),
        )
        .json()
        .init();

    // 加载 .env 文件（本地开发用，Docker 部署时通过环境变量注入）
    dotenvy::dotenv().ok();

    let config = config::ServerConfig::from_env();

    tracing::info!("Connecting to PostgreSQL...");
    let db_pool = db::postgres::create_pool(&config.database_url, 10).await?;
    db::postgres::health_check(&db_pool).await?;
    tracing::info!("PostgreSQL connected and migrated");

    tracing::info!("Connecting to Redis...");
    let redis_conn = db::redis::create_connection(&config.redis_url).await?;
    db::redis::health_check(&redis_conn).await?;
    tracing::info!("Redis connected");

    let state = Arc::new(AppState {
        config: config.clone(),
        db_pool,
        redis_conn,
        ws_hub: websocket::hub::ConnectionManager::new(),
    });

    // 构建路由
    let app = Router::new()
        .route("/health", get(health_check))
        // 认证（公开端点）
        .route("/api/auth/register", post(api::auth::register))
        .route("/api/auth/login", post(api::auth::login))
        // 设备管理（需 JWT 认证）
        .route(
            "/api/devices",
            post(api::device::register_device)
                .get(api::device::list_devices)
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    api::middleware::jwt_auth,
                )),
        )
        .route(
            "/api/devices/{device_id}",
            get(api::device::get_device)
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    api::middleware::jwt_auth,
                )),
        )
        .route(
            "/api/devices/{device_id}/bind",
            post(api::device::bind_device)
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    api::middleware::jwt_auth,
                )),
        )
        // WebSocket 端点
        .route(
            "/ws/device",
            get(websocket::device_handler::device_ws_handler),
        )
        .route(
            "/ws/app",
            get(websocket::app_handler::app_ws_handler),
        )
        .with_state(state);

    let bind_addr = config.bind_addr.clone();
    tracing::info!("Server starting on {}", bind_addr);

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        tracing::error!("Server exited with error: {:?}", err);
        std::process::exit(1);
    }
}
