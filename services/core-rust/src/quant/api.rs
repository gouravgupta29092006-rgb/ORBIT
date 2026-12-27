use super::repository;
use crate::{
    market::domain::{now_ms, Interval},
    AppState,
};
use axum::{
    extract::{rejection::QueryRejection, Path, Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    #[serde(alias = "pair_id")]
    pair: Option<String>,
    #[serde(alias = "interval")]
    timeframe: Option<String>,
    #[serde(alias = "indicator")]
    name: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    as_of: Option<i64>,
    limit: Option<i64>,
}
type Response = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"error":{"code":code}})))
}
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-.".contains(&b))
}
async fn query(
    state: AppState,
    path: Option<String>,
    params: Result<Query<Params>, QueryRejection>,
    indicators: bool,
) -> Response {
    let Query(mut p) = params.map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_query"))?;
    if let Some(pair) = path {
        if p.pair.is_some() {
            return Err(error(StatusCode::BAD_REQUEST, "invalid_query"));
        }
        p.pair = Some(pair);
    }
    let limit = p.limit.unwrap_or(100);
    if !(1..=500).contains(&limit)
        || p.pair.as_deref().is_some_and(|s| !safe(s))
        || p.name.as_deref().is_some_and(|s| !safe(s) || s.len() > 64)
        || p.timeframe
            .as_deref()
            .is_some_and(|s| s.parse::<Interval>().is_err())
        || [p.start, p.end, p.as_of]
            .into_iter()
            .flatten()
            .any(|t| t <= 0)
        || p.start.zip(p.end).is_some_and(|(a, b)| a > b)
        || p.as_of.is_some_and(|t| t > now_ms())
    {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_query"));
    }
    let mut rows = repository::features(
        &state.pool,
        &repository::FeatureQuery {
            pair: p.pair.as_deref(),
            interval: p.timeframe.as_deref(),
            name: p.name.as_deref(),
            start: p.start,
            end: p.end,
            as_of: p.as_of,
            limit,
            indicators,
        },
    )
    .await
    .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "database_error"))?;
    let at = p.as_of.unwrap_or_else(now_ms);
    for row in &mut rows {
        let step = row["interval"]
            .as_str()
            .and_then(|s| s.parse::<Interval>().ok())
            .map_or(0, |i| i.ms());
        let close = row["close_ms"].as_i64().unwrap_or(0);
        row["stale"] = json!(at.saturating_sub(close) > 3 * step);
    }
    Ok(Json(json!({"data":rows,"limit":limit})))
}
async fn features(State(s): State<AppState>, p: Result<Query<Params>, QueryRejection>) -> Response {
    query(s, None, p, false).await
}
async fn feature_pair(
    State(s): State<AppState>,
    Path(pair): Path<String>,
    p: Result<Query<Params>, QueryRejection>,
) -> Response {
    query(s, Some(pair), p, false).await
}
async fn indicators(
    State(s): State<AppState>,
    p: Result<Query<Params>, QueryRejection>,
) -> Response {
    query(s, None, p, true).await
}
async fn indicator_pair(
    State(s): State<AppState>,
    Path(pair): Path<String>,
    p: Result<Query<Params>, QueryRejection>,
) -> Response {
    query(s, Some(pair), p, true).await
}
async fn timeframes() -> Json<Value> {
    Json(
        json!({"data":Interval::ALL.iter().map(|i| json!({"timeframe":i.name(),"duration_ms":i.ms()})).collect::<Vec<_>>() }),
    )
}
async fn health(State(s): State<AppState>) -> Response {
    let row: Option<(String, Option<i64>, Option<String>, i64)> = sqlx::query_as(
        "SELECT definition_id,last_run_ms,last_error,processed_blocks FROM quant_active WHERE singleton=1")
        .fetch_optional(&s.pool).await.map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR,"database_error"))?;
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM quant_dirty")
        .fetch_one(&s.pool)
        .await
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "database_error"))?;
    let failed: i64 = sqlx::query_scalar("SELECT count(*) FROM quant_dirty WHERE failures>0")
        .fetch_one(&s.pool)
        .await
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "database_error"))?;
    Ok(Json(match row {
        Some((id, time, err, processed)) => {
            json!({"status":if failed>0 || err.is_some() {"degraded"} else if pending>0 {"backfilling"} else {"ready"},
            "definition_id":id,"last_run_ms":time,"last_error":err,"processed_blocks":processed,"pending_blocks":pending,"failed_blocks":failed})
        }
        None => json!({"status":"uninitialised","pending_blocks":pending,"failed_blocks":failed}),
    }))
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/features", get(features))
        .route("/features/{pair}", get(feature_pair))
        .route("/indicators", get(indicators))
        .route("/indicators/{pair}", get(indicator_pair))
        .route("/timeframes", get(timeframes))
        .route("/health", get(health))
}
