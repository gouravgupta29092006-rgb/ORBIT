use axum::http::HeaderValue;
use orbit_core::{migrate, router, AppState};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::{env, error::Error, net::SocketAddr, path::PathBuf, sync::Arc};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let bind: SocketAddr = env::var("ORBIT_CORE_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()?;
    if !bind.ip().is_loopback() {
        return Err("ORBIT_CORE_BIND must be a loopback address".into());
    }
    let origin = env::var("ORBIT_WEB_ORIGIN").unwrap_or_else(|_| "http://127.0.0.1:5173".into());
    validate_origin(&origin)?;
    let token = env::var("ORBIT_API_TOKEN").ok().filter(|s| !s.is_empty());
    if token.as_ref().is_some_and(|s| s.len() < 32) {
        return Err("ORBIT_API_TOKEN must contain at least 32 bytes".into());
    }
    let path =
        PathBuf::from(env::var("ORBIT_DB_PATH").unwrap_or_else(|_| "data/orbit.sqlite3".into()));
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(10))
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;
    migrate(&pool).await?;
    let state = AppState {
        pool,
        bind,
        origin: HeaderValue::from_str(&origin)?,
        api_token: token.map(Arc::from),
    };
    let listener = tokio::net::TcpListener::bind(bind).await?;
    orbit_core::backtest::repository::recover(&state.pool).await?;
    let config = orbit_core::market::engine::MarketConfig::from_env()
        .map_err(|e| format!("market configuration: {e}"))?;
    let (stop, receiver) = tokio::sync::watch::channel(false);
    let regime_thresholds = orbit_core::regime::domain::Thresholds::load()
        .map_err(|e| format!("regime configuration: {e}"))?;
    let opportunity_config = orbit_core::opportunity::domain::Config::load()
        .map_err(|e| format!("opportunity configuration: {e}"))?;
    let quant = orbit_core::quant::Parameters::from_env()
        .map_err(|e| format!("quant configuration: {e}"))?;
    let quant_task = orbit_core::quant::service::start(state.pool.clone(), quant, receiver.clone())
        .await
        .map_err(|e| format!("quant startup: {e}"))?;
    let regime_task =
        orbit_core::regime::service::start(state.pool.clone(), regime_thresholds, receiver.clone());
    let opportunity_task = orbit_core::opportunity::service::start(
        state.pool.clone(),
        opportunity_config,
        receiver.clone(),
    );
    let mut tasks = orbit_core::market::engine::start(state.pool.clone(), config, receiver)
        .await
        .map_err(|e| format!("market startup: {e}"))?;
    tasks.push(quant_task);
    tasks.push(regime_task);
    tasks.push(opportunity_task);
    tracing::info!(%bind, "core listening");
    let result = axum::serve(listener, router(state))
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = stop.send(true);
        })
        .await;
    for task in tasks {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(15), task).await;
    }
    result?;
    Ok(())
}

fn validate_origin(origin: &str) -> Result<(), Box<dyn Error>> {
    let uri: axum::http::Uri = origin.parse()?;
    let authority = uri.authority().ok_or("origin requires an authority")?;
    let host = authority.host().trim_matches(['[', ']']);
    let loopback = host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if uri.scheme_str() != Some("http")
        || !loopback
        || authority.port_u16().is_none()
        || uri.path() != "/"
        || uri.query().is_some()
        || authority.as_str().contains('@')
    {
        return Err("ORBIT_WEB_ORIGIN must be a loopback HTTP origin with a port".into());
    }
    Ok(())
}
