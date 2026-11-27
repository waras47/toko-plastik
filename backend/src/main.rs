mod auth;
mod error;
mod ratelimit;
mod routes;
mod seed;
mod services;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{routing::get, Router};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::ratelimit::RateLimiter;

/// Failed login attempts allowed within 5 minutes. A cashier mistyping a PIN a
/// few times still gets through; guessing all 10,000 PINs would take days.
const LOGIN_FAILS_PER_USER: u32 = 10;
const LOGIN_FAILS_PER_IP: u32 = 30;
const LOGIN_WINDOW: Duration = Duration::from_secs(300);

/// A single query must never hold a connection forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt_secret: String,
    pub login_limiter: Arc<RateLimiter>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "toko_api=info,tower_http=info".into()),
        )
        .init();

    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL belum diisi (lihat .env)");
    let jwt_secret = std::env::var("JWT_SECRET").expect("JWT_SECRET belum diisi (lihat .env)");
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&db_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    seed::run(&pool).await.map_err(|e| anyhow::anyhow!(e.message))?;

    let state = AppState {
        pool,
        jwt_secret,
        login_limiter: Arc::new(RateLimiter::new(LOGIN_WINDOW)),
    };

    let app = Router::new()
        .route("/health", get(health))
        .nest("/api/v1", routes::router())
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .layer(TraceLayer::new_for_http())
        .layer(TimeoutLayer::new(REQUEST_TIMEOUT))
        .with_state(state);

    // The frontend build is served too when present, so production needs one process.
    let app = match std::fs::metadata("./static") {
        Ok(m) if m.is_dir() => app.fallback_service(
            tower_http::services::ServeDir::new("./static")
                .fallback(tower_http::services::ServeFile::new("./static/index.html")),
        ),
        _ => app,
    };

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("API jalan di http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    // ConnectInfo is what the login handler needs to limit attempts per address.
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// Healthy means able to serve a sale, and that needs the database. Answering
/// "ok" without checking makes the probe report a live system exactly when the
/// cashier cannot save anything.
async fn health(State(st): State<AppState>) -> Response {
    match sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.pool).await {
        Ok(_) => (StatusCode::OK, "ok").into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "health gagal: database tidak terjangkau");
            (StatusCode::SERVICE_UNAVAILABLE, "not ready").into_response()
        }
    }
}

/// Finish the sale in flight before exiting. Without this, a `docker restart`
/// while the cashier presses Pay cuts the request in half.
async fn shutdown_signal() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.expect("pasang handler Ctrl+C") };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("pasang handler SIGTERM")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("sinyal shutdown diterima; menyelesaikan request yang berjalan");
}
