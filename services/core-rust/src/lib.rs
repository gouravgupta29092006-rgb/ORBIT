use axum::{
    extract::State,
    http::{header, HeaderValue, Method, StatusCode},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use sqlx::SqlitePool;
use std::{net::SocketAddr, sync::Arc};
use subtle::ConstantTimeEq;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub mod backtest;
pub mod market;
pub mod opportunity;
pub mod quant;
pub mod regime;
pub const AGENT_ROLES: [&str; 10] = [
    "Market Scanner",
    "Technical Analyst",
    "Token Security Analyst",
    "Liquidity Analyst",
    "On-Chain Analyst",
    "Social Intelligence Analyst",
    "Manipulation Detector",
    "Strategy Analyst",
    "Portfolio Risk Analyst",
    "Execution Monitor",
];

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub bind: SocketAddr,
    pub origin: HeaderValue,
    pub api_token: Option<Arc<str>>,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    service: &'static str,
}

async fn health(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    if sqlx::query("SELECT 1").execute(&state.pool).await.is_err() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Health {
                status: "degraded",
                service: "core",
            }),
        );
    }
    (
        StatusCode::OK,
        Json(Health {
            status: "ok",
            service: "core",
        }),
    )
}

#[derive(Serialize)]
struct SystemStatus {
    mode: &'static str,
    live_trading: &'static str,
    execution: &'static str,
    version: &'static str,
}

async fn system_status() -> Json<SystemStatus> {
    Json(SystemStatus {
        mode: "paper",
        live_trading: "disabled",
        execution: "unavailable",
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(Serialize)]
struct AgentStatus {
    role: &'static str,
    status: &'static str,
}

async fn agents_status() -> Json<Vec<AgentStatus>> {
    Json(
        AGENT_ROLES
            .iter()
            .map(|role| AgentStatus {
                role,
                status: "not_implemented",
            })
            .collect(),
    )
}

#[derive(Serialize)]
struct PublicConfig {
    bind: String,
    allowed_origin: String,
    mode: &'static str,
}

async fn system_config(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<PublicConfig>, StatusCode> {
    let expected = state.api_token.as_deref().ok_or(StatusCode::UNAUTHORIZED)?;
    let supplied = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !bool::from(expected.as_bytes().ct_eq(supplied.as_bytes())) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(Json(PublicConfig {
        bind: state.bind.to_string(),
        allowed_origin: state.origin.to_str().unwrap_or_default().to_owned(),
        mode: "paper",
    }))
}

pub fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(state.origin.clone())
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/system/status", get(system_status))
        .route("/api/v1/system/config", get(system_config))
        .route("/api/v1/agents/status", get(agents_status))
        .nest("/api/v1/markets", market::api::router())
        .nest("/api/v1/quant", quant::api::router())
        .nest("/api/v1/regimes", regime::api::router())
        .nest("/api/v1/opportunities", opportunity::api::router())
        .nest("/api/v1/backtests", backtest::api::router())
        .with_state(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http().make_span_with(|request: &axum::http::Request<axum::body::Body>| {
            tracing::info_span!("http_request", method = %request.method(), path = request.uri().path())
        }))
}

pub async fn migrate(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("../../database/migrations").run(pool).await
}
