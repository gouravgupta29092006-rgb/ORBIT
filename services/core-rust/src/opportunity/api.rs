use super::{domain::Config, scanner};
use crate::{market::domain::now_ms, AppState};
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
struct Filters {
    asset: Option<String>,
    pair: Option<String>,
    provider: Option<String>,
    category: Option<String>,
    direction: Option<String>,
    timeframe: Option<String>,
    status: Option<String>,
    min_score: Option<u32>,
    start: Option<i64>,
    end: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
}
type Res = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn bad() -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"invalid_query"})),
    )
}
fn fail() -> (StatusCode, Json<Value>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error":"opportunities_unavailable"})),
    )
}
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-.".contains(&b))
}
fn validate(f: &Filters) -> bool {
    [&f.asset, &f.pair, &f.provider]
        .into_iter()
        .flatten()
        .all(|s| valid_id(s))
        && f.category.as_deref().is_none_or(|s| {
            [
                "trend",
                "momentum",
                "breakout",
                "mean_reversion",
                "volatility",
            ]
            .contains(&s)
        })
        && f.direction
            .as_deref()
            .is_none_or(|s| ["bullish", "bearish", "observational"].contains(&s))
        && f.status.as_deref().is_none_or(|s| {
            [
                "discovered",
                "evaluating",
                "qualifying",
                "ranked",
                "rejected",
                "expired",
                "invalidated",
                "superseded",
            ]
            .contains(&s)
        })
        && f.timeframe
            .as_deref()
            .is_none_or(|s| s.parse::<crate::market::domain::Interval>().is_ok())
        && f.min_score.is_none_or(|v| v <= 100)
        && (1..=500).contains(&f.limit.unwrap_or(100))
        && (0..=1_000_000).contains(&f.offset.unwrap_or(0))
        && [f.start, f.end]
            .into_iter()
            .flatten()
            .all(|v| v > 0 && v <= now_ms())
        && !f.start.zip(f.end).is_some_and(|(a, b)| a > b)
}
async fn list_inner(s: AppState, p: Result<Query<Filters>, QueryRejection>, ranked: bool) -> Res {
    let Query(f) = p.map_err(|_| bad())?;
    if !validate(&f) || ranked && f.status.as_deref().is_some_and(|v| v != "ranked") {
        return Err(bad());
    }
    let definition = crate::regime::repository::definition_id(
        &s.pool,
        &crate::regime::domain::Thresholds::load().map_err(|_| fail())?,
    )
    .await
    .map_err(|_| fail())?;
    let status = if ranked {
        Some("ranked".to_string())
    } else {
        f.status
    };
    let sql="SELECT json_set(o.payload,'$.rank',o.rank) FROM opportunities o WHERE (?1 IS NULL OR o.asset=?1) AND (?2 IS NULL OR o.pair_id=?2) AND (?3 IS NULL OR o.provider=?3) AND (?4 IS NULL OR o.category=?4) AND (?5 IS NULL OR o.direction=?5) AND (?6 IS NULL OR o.timeframe=?6) AND (?7 IS NULL OR o.status=?7) AND o.score>=?8 AND (?9 IS NULL OR o.discovered_ms>=?9) AND (?10 IS NULL OR o.discovered_ms<=?10) AND (o.status!='ranked' OR (json_extract(o.payload,'$.source_definition')=?14 AND NOT EXISTS (SELECT 1 FROM quant_dirty d WHERE d.pair_id=o.pair_id AND d.interval=o.timeframe) AND json_extract(o.payload,'$.source_ms')<=?11 AND ?11-json_extract(o.payload,'$.source_ms')<=3*CASE o.timeframe WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 ELSE 0 END AND EXISTS (SELECT 1 FROM provider_health h WHERE h.provider=o.provider AND json_extract(h.payload,'$.status')='connected' AND json_extract(h.payload,'$.ingestion_status')='success' AND json_extract(h.payload,'$.quality_status')='valid' AND json_extract(h.payload,'$.freshness_status')='fresh' AND json_extract(h.payload,'$.last_observation_ms') BETWEEN ?11-json_extract(h.payload,'$.stale_after_ms') AND ?11))) ORDER BY o.score DESC,o.id ASC LIMIT ?12 OFFSET ?13";
    let rows: Vec<String> = sqlx::query_scalar(sql)
        .bind(f.asset)
        .bind(f.pair)
        .bind(f.provider)
        .bind(f.category)
        .bind(f.direction)
        .bind(f.timeframe)
        .bind(status)
        .bind(i64::from(f.min_score.unwrap_or(0)))
        .bind(f.start)
        .bind(f.end)
        .bind(now_ms())
        .bind(f.limit.unwrap_or(100))
        .bind(f.offset.unwrap_or(0))
        .bind(definition)
        .fetch_all(&s.pool)
        .await
        .map_err(|_| fail())?;
    let data: Vec<Value> = rows
        .iter()
        .map(|v| serde_json::from_str(v).map_err(|_| fail()))
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({"data":data})))
}
async fn list(State(s): State<AppState>, p: Result<Query<Filters>, QueryRejection>) -> Res {
    list_inner(s, p, false).await
}
async fn rankings(State(s): State<AppState>, p: Result<Query<Filters>, QueryRejection>) -> Res {
    list_inner(s, p, true).await
}
fn oid(id: &str) -> bool {
    id.len() == 20 && id.starts_with("opp-") && id[4..].bytes().all(|b| b.is_ascii_hexdigit())
}
async fn detail(State(s): State<AppState>, Path(id): Path<String>) -> Res {
    if !oid(&id) {
        return Err(bad());
    }
    let raw: Option<String> =
        sqlx::query_scalar("SELECT json_set(payload,'$.rank',rank) FROM opportunities WHERE id=?")
            .bind(id)
            .fetch_optional(&s.pool)
            .await
            .map_err(|_| fail())?;
    let value = raw.ok_or((StatusCode::NOT_FOUND, Json(json!({"error":"not_found"}))))?;
    Ok(Json(serde_json::from_str(&value).map_err(|_| fail())?))
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    limit: Option<i64>,
    offset: Option<i64>,
}
async fn history(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Page>, QueryRejection>,
) -> Res {
    let Query(p) = p.map_err(|_| bad())?;
    if !oid(&id)
        || !(1..=500).contains(&p.limit.unwrap_or(100))
        || !(0..=1_000_000).contains(&p.offset.unwrap_or(0))
    {
        return Err(bad());
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM opportunities WHERE id=?)")
        .bind(&id)
        .fetch_one(&s.pool)
        .await
        .map_err(|_| fail())?;
    if !exists {
        return Err((StatusCode::NOT_FOUND, Json(json!({"error":"not_found"}))));
    }
    let events:Vec<(i64,Option<String>,String,String)>=sqlx::query_as("SELECT at_ms,from_status,to_status,reason FROM opportunity_events WHERE opportunity_id=? ORDER BY sequence DESC LIMIT ? OFFSET ?")
      .bind(&id).bind(p.limit.unwrap_or(100)).bind(p.offset.unwrap_or(0)).fetch_all(&s.pool).await.map_err(|_|fail())?;
    let snapshots:Vec<(i64,Option<i64>,String)>=sqlx::query_as("SELECT at_ms,rank,payload FROM opportunity_snapshots WHERE opportunity_id=? ORDER BY sequence DESC LIMIT ? OFFSET ?")
      .bind(&id).bind(p.limit.unwrap_or(100)).bind(p.offset.unwrap_or(0)).fetch_all(&s.pool).await.map_err(|_|fail())?;
    let snaps:Vec<_>=snapshots.into_iter().map(|(at,rank,p)|json!({"at_ms":at,"rank":rank,"opportunity":serde_json::from_str::<Value>(&p).unwrap_or(Value::Null)})).collect();
    Ok(Json(
        json!({"events":events.into_iter().map(|(at,from,to,reason)|json!({"at_ms":at,"from":from,"to":to,"reason":reason})).collect::<Vec<_>>(),"snapshots":snaps}),
    ))
}
async fn health(State(s): State<AppState>) -> Res {
    let p = scanner::progress(&s.pool).await.map_err(|_| fail())?;
    let config = Config::load().map_err(|_| fail())?;
    let age = now_ms().saturating_sub(p.last_scan_ms);
    let mut providers = std::collections::BTreeMap::new();
    for provider in &config.providers {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT payload FROM provider_health WHERE provider=?")
                .bind(provider)
                .fetch_optional(&s.pool)
                .await
                .map_err(|_| fail())?;
        providers.insert(
            provider.clone(),
            raw.as_deref()
                .is_some_and(|v| scanner::healthy(v, now_ms())),
        );
    }
    Ok(Json(
        json!({"status":if p.last_scan_ms==0{"waiting"}else if age>config.interval_seconds as i64*3000 || p.failures>0{"degraded"}else{"ready"},
        "cursor":p.cursor,"scanned":p.scanned,"total":p.total,"cycles":p.cycles,"last_scan_ms":p.last_scan_ms,
        "failures":p.failures,"without_features":p.without_features,"provider_healthy":providers,"config_id":p.config_id}),
    ))
}
async fn summary(State(s): State<AppState>) -> Res {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status,count(*) FROM opportunities GROUP BY status")
            .fetch_all(&s.pool)
            .await
            .map_err(|_| fail())?;
    Ok(Json(
        json!({"statuses":rows.into_iter().collect::<std::collections::BTreeMap<_,_>>(),"score_type":"preliminary_evidence","expected_value":null}),
    ))
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list))
        .route("/rankings", get(rankings))
        .route("/summary", get(summary))
        .route("/scanner/health", get(health))
        .route("/{id}", get(detail))
        .route("/{id}/history", get(history))
}
