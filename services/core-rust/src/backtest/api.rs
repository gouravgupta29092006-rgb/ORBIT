use super::{data, domain::*, reconstruction, repository, validation};
use crate::{market::domain::now_ms, quant::Parameters, regime::domain::Thresholds, AppState};
use axum::{
    extract::{rejection::QueryRejection, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
type Res = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(code: StatusCode, msg: &str) -> (StatusCode, Json<Value>) {
    (code, Json(json!({"error":msg})))
}
fn bad() -> (StatusCode, Json<Value>) {
    error(StatusCode::BAD_REQUEST, "invalid_query_or_configuration")
}
fn fail() -> (StatusCode, Json<Value>) {
    error(StatusCode::INTERNAL_SERVER_ERROR, "backtest_unavailable")
}
fn valid_id(id: &str) -> bool {
    id.len() == 19 && id.starts_with("bt-") && id[3..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn authorized(s: &AppState, h: &HeaderMap) -> bool {
    s.api_token
        .as_deref()
        .zip(
            h.get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer ")),
        )
        .is_some_and(|(a, b)| bool::from(a.as_bytes().ct_eq(b.as_bytes())))
}
fn gate() -> Arc<Semaphore> {
    static G: OnceLock<Arc<Semaphore>> = OnceLock::new();
    G.get_or_init(|| Arc::new(Semaphore::new(1))).clone()
}
async fn create(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(c): Json<ExperimentConfig>,
) -> Res {
    if !authorized(&s, &headers) {
        return Err(error(StatusCode::UNAUTHORIZED, "simulation_token_required"));
    }
    let strategy = c.validate(now_ms()).map_err(|_| bad())?;
    let permit = gate()
        .try_acquire_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "simulation_busy"))?;
    let params = Parameters::from_env().map_err(|_| fail())?;
    let thresholds = Thresholds::load().map_err(|_| fail())?;
    let series = data::load(&s.pool, &c).await.map_err(|_| bad())?;
    let (id, new) = repository::create(&s.pool, &c, &strategy, &series, &params, &thresholds)
        .await
        .map_err(|_| fail())?;
    if new {
        let pool = s.pool.clone();
        let job_id = id.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let result = async {
                repository::running(&pool, &job_id).await?;
                let result = tokio::task::spawn_blocking(move || {
                    let frames = reconstruction::reconstruct(&series, &c, &params, &thresholds)?;
                    Ok::<_, String>(validation::evaluate(&series, &frames, &c, &strategy))
                })
                .await
                .map_err(|_| "simulation_worker_failed".to_string())??;
                repository::save(&pool, &job_id, result).await
            }
            .await;
            if let Err(e) = result {
                tracing::warn!(experiment=%job_id,error=%e,"backtest failed");
                let _ = repository::fail(&pool, &job_id, "simulation_failed").await;
            }
        });
    }
    Ok(Json(json!({"id":id,"created":new})))
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    limit: Option<i64>,
    offset: Option<i64>,
}
fn page(p: Result<Query<Page>, QueryRejection>) -> Result<(i64, i64), (StatusCode, Json<Value>)> {
    let Query(p) = p.map_err(|_| bad())?;
    let (n, o) = (p.limit.unwrap_or(100), p.offset.unwrap_or(0));
    if !(1..=500).contains(&n) || !(0..=1_000_000).contains(&o) {
        return Err(bad());
    }
    Ok((n, o))
}
async fn list(State(s): State<AppState>, p: Result<Query<Page>, QueryRejection>) -> Res {
    let (n, o) = page(p)?;
    let rows:Vec<String>=sqlx::query_scalar("SELECT json_object('id',id,'status',status,'created_ms',created_ms,'updated_ms',updated_ms,'summary',json(summary),'strategy',json_extract(snapshot,'$.config.strategy')) FROM backtest_experiments ORDER BY created_ms DESC,id LIMIT ? OFFSET ?")
        .bind(n).bind(o).fetch_all(&s.pool).await.map_err(|_|fail())?;
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| serde_json::from_str(r).map_err(|_| fail()))
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({"data":rows})))
}
async fn detail(State(s): State<AppState>, Path(id): Path<String>) -> Res {
    if !valid_id(&id) {
        return Err(bad());
    }
    repository::detail(&s.pool, &id)
        .await
        .map_err(|_| fail())?
        .map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "experiment_not_found"))
}
async fn items(s: AppState, id: String, p: Result<Query<Page>, QueryRejection>, kind: &str) -> Res {
    if !valid_id(&id) {
        return Err(bad());
    }
    let (n, o) = page(p)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backtest_experiments WHERE id=?)")
            .bind(&id)
            .fetch_one(&s.pool)
            .await
            .map_err(|_| fail())?;
    if !exists {
        return Err(error(StatusCode::NOT_FOUND, "experiment_not_found"));
    }
    let raw:Vec<String>=sqlx::query_scalar("SELECT payload FROM backtest_items WHERE experiment_id=? AND kind=? ORDER BY sequence LIMIT ? OFFSET ?")
        .bind(id).bind(kind).bind(n).bind(o).fetch_all(&s.pool).await.map_err(|_|fail())?;
    let rows: Vec<Value> = raw
        .iter()
        .map(|v| serde_json::from_str(v).map_err(|_| fail()))
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({"data":rows})))
}
async fn trades(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Page>, QueryRejection>,
) -> Res {
    items(s, id, p, "trades").await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EquityPage {
    limit: Option<i64>,
    offset: Option<i64>,
    stride: Option<i64>,
}
async fn equity(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<EquityPage>, QueryRejection>,
) -> Res {
    if !valid_id(&id) {
        return Err(bad());
    }
    let Query(p) = p.map_err(|_| bad())?;
    let (n, o, stride) = (
        p.limit.unwrap_or(100),
        p.offset.unwrap_or(0),
        p.stride.unwrap_or(1),
    );
    if !(1..=500).contains(&n) || !(0..=1_000_000).contains(&o) || !(1..=500).contains(&stride) {
        return Err(bad());
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM backtest_experiments WHERE id=?)")
            .bind(&id)
            .fetch_one(&s.pool)
            .await
            .map_err(|_| fail())?;
    if !exists {
        return Err(error(StatusCode::NOT_FOUND, "experiment_not_found"));
    }
    let raw: Vec<String> = sqlx::query_scalar("SELECT payload FROM backtest_items WHERE experiment_id=? AND kind='equity' AND (sequence % ? = 0 OR sequence=(SELECT max(sequence) FROM backtest_items WHERE experiment_id=? AND kind='equity')) ORDER BY sequence LIMIT ? OFFSET ?")
        .bind(&id).bind(stride).bind(&id).bind(n).bind(o).fetch_all(&s.pool).await.map_err(|_| fail())?;
    let rows: Vec<Value> = raw
        .iter()
        .map(|v| serde_json::from_str(v).map_err(|_| fail()))
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({"data":rows,"stride":stride})))
}
async fn orders(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Page>, QueryRejection>,
) -> Res {
    items(s, id, p, "orders").await
}
async fn validation_view(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Page>, QueryRejection>,
) -> Res {
    items(s, id, p, "windows").await
}
async fn summary_kind(s: AppState, id: String, kind: &str) -> Res {
    if !valid_id(&id) {
        return Err(bad());
    }
    let d = repository::detail(&s.pool, &id)
        .await
        .map_err(|_| fail())?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "experiment_not_found"))?;
    Ok(Json(if kind == "metrics" {
        d["summary"]["metrics"].clone()
    } else {
        d["summary"].clone()
    }))
}
async fn metrics(State(s): State<AppState>, Path(id): Path<String>) -> Res {
    summary_kind(s, id, "metrics").await
}
async fn strategies() -> Res {
    Ok(Json(
        json!({"data":super::domain::strategies(),"version":VERSION}),
    ))
}
async fn health(State(s): State<AppState>) -> Res {
    let running: i64 =
        sqlx::query_scalar("SELECT count(*) FROM backtest_experiments WHERE status='running'")
            .fetch_one(&s.pool)
            .await
            .map_err(|_| fail())?;
    Ok(Json(
        json!({"status":"ready","running":running,"version":VERSION,"simulation_only":true}),
    ))
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/strategies", get(strategies))
        .route("/health", get(health))
        .route("/{id}", get(detail))
        .route("/{id}/trades", get(trades))
        .route("/{id}/equity", get(equity))
        .route("/{id}/orders", get(orders))
        .route("/{id}/metrics", get(metrics))
        .route("/{id}/validation", get(validation_view))
}
