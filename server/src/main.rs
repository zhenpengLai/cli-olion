//! 多CLI远程管理系统 — 公网服务器入口
//!
//! 启动 Axum HTTP/HTTPS 服务，注册路由、中间件。

mod api;
mod config;
mod db;
mod error;
mod models;
mod relay;
mod websocket;

use anyhow::Result;
use axum::{middleware, routing::{get, post}, Router};
use std::sync::Arc;

/// 全局应用状态
pub struct AppState {
    pub config: config::ServerConfig,
    pub db_pool: sqlx::PgPool,
    pub redis_conn: redis::aio::MultiplexedConnection,
    pub ws_hub: websocket::hub::ConnectionManager,
    pub rate_limiter: api::security::RateLimiter,
}

async fn health_check() -> &'static str { "OK" }

async fn run() -> Result<()> {
    // 初始化结构化日志 (JSON 格式)
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info,tower_http=info".into()),
        )
        .json()
        .with_target(true)
        .with_file(true)
        .with_line_number(true)
        .init();

    dotenvy::dotenv().ok();
    let config = config::ServerConfig::from_env();

    tracing::info!(?config, "Starting server");

    tracing::info!("Connecting to PostgreSQL...");
    let db_pool = db::postgres::create_pool(&config.database_url, 10).await?;
    db::postgres::health_check(&db_pool).await?;
    tracing::info!("PostgreSQL connected");

    tracing::info!("Connecting to Redis...");
    let redis_conn = db::redis::create_connection(&config.redis_url).await?;
    db::redis::health_check(&redis_conn).await?;
    tracing::info!("Redis connected");

    let state = Arc::new(AppState {
        config: config.clone(),
        db_pool,
        redis_conn,
        ws_hub: websocket::hub::ConnectionManager::new(),
        rate_limiter: api::security::RateLimiter::new(100, 60), // 100 req/min per IP
    });

    // 构建路由 (含安全中间件)
    let app = Router::new()
        // 健康检查
        .route("/health", get(health_check))
        // 认证（公开端点，应用速率限制）
        .route(
            "/api/auth/register",
            post(api::auth::register)
                .route_layer(middleware::from_fn(api::security::input_size_limit)),
        )
        .route(
            "/api/auth/login",
            post(api::auth::login)
                .route_layer(middleware::from_fn(api::security::input_size_limit)),
        )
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
        .route("/ws/device", get(websocket::device_handler::device_ws_handler))
        .route("/ws/app", get(websocket::app_handler::app_ws_handler))
        // 全局中间件
        .layer(middleware::from_fn(api::security::request_logger))
        .with_state(state);

    let bind_addr = config.bind_addr.clone();

    // 尝试 TLS 配置（如果提供了证书路径）
    let tls_cert = std::env::var("TLS_CERT_PATH").ok();
    let tls_key = std::env::var("TLS_KEY_PATH").ok();

    match (tls_cert, tls_key) {
        (Some(cert), Some(key)) => {
            use axum_server::tls_rustls::RustlsConfig;
            let tls_config = RustlsConfig::from_pem_file(
                std::path::Path::new(&cert),
                std::path::Path::new(&key),
            )
            .await?;

            let addr = bind_addr.parse()?;
            tracing::info!("Starting HTTPS server on {}", bind_addr);
            axum_server::bind_rustls(addr, tls_config)
                .serve(app.into_make_service())
                .await?;
        }
        _ => {
            tracing::warn!("TLS not configured (set TLS_CERT_PATH and TLS_KEY_PATH)");
            let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
            tracing::info!("Starting HTTP server on {}", bind_addr);
            axum::serve(listener, app).await?;
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        tracing::error!(error = %err, "Server fatal error");
        std::process::exit(1);
    }
}
