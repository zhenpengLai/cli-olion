//! 多CLI远程管理系统 — 公网服务器入口 (SQLite)

mod api;
mod config;
mod db;
mod models;
mod relay;
mod websocket;

use anyhow::Result;
use axum::{
    middleware,
    routing::{get, post, put},
    Router,
};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

pub struct AppState {
    pub config: config::ServerConfig,
    pub db_pool: sqlx::SqlitePool,
    pub ws_hub: websocket::hub::ConnectionManager,
    pub rate_limiter: api::security::RateLimiter,
    /// In-memory pending requests (替代 Redis)
    pub pending_requests: tokio::sync::RwLock<
        std::collections::HashMap<String, crate::relay::forwarder::PendingRequest>,
    >,
}

async fn health_check() -> &'static str {
    "OK"
}

async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info".into()),
        )
        .with_target(false)
        .init();

    dotenvy::dotenv().ok();
    let config = config::ServerConfig::from_env();
    tracing::info!(?config, "Starting server");

    let db_pool = db::sqlite::create_pool(&config.database_path).await?;
    db::sqlite::health_check(&db_pool).await?;
    tracing::info!("SQLite connected ({})", config.database_path);

    let state = Arc::new(AppState {
        config: config.clone(),
        db_pool,
        ws_hub: websocket::hub::ConnectionManager::new(),
        rate_limiter: api::security::RateLimiter::new(100, 60),
        pending_requests: tokio::sync::RwLock::new(std::collections::HashMap::new()),
    });

    let cleanup_state = state.clone();
    tokio::spawn(async move {
        let interval_secs = cleanup_state.config.request_ttl_secs.clamp(5, 60);
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
        loop {
            interval.tick().await;
            let mut pending = cleanup_state.pending_requests.write().await;
            let removed = relay::forwarder::prune_expired_pending_requests(&mut pending);
            if removed > 0 {
                tracing::debug!("Pruned {} expired pending request(s)", removed);
            }
        }
    });

    // CORS: 允许 H5 移动端跨域请求
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", get(health_check))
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
            get(api::device::get_device).route_layer(middleware::from_fn_with_state(
                state.clone(),
                api::middleware::jwt_auth,
            )),
        )
        .route(
            "/api/devices/{device_id}/bind",
            post(api::device::bind_device).route_layer(middleware::from_fn_with_state(
                state.clone(),
                api::middleware::jwt_auth,
            )),
        )
        .route(
            "/api/devices/{device_id}/rename",
            put(api::device::rename_device).route_layer(middleware::from_fn_with_state(
                state.clone(),
                api::middleware::jwt_auth,
            )),
        )
        .route(
            "/api/auth/me",
            get(api::auth::whoami).route_layer(middleware::from_fn_with_state(
                state.clone(),
                api::middleware::jwt_auth,
            )),
        )
        .route(
            "/ws/device",
            get(websocket::device_handler::device_ws_handler),
        )
        .route("/ws/app", get(websocket::app_handler::app_ws_handler))
        .layer(cors)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            api::security::rate_limit,
        ))
        .layer(middleware::from_fn(api::security::request_logger))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    tracing::info!("Server listening on {}", config.bind_addr);
    axum::serve(listener, app).await?;
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        tracing::error!(error = %err, "Server fatal error");
        std::process::exit(1);
    }
}
