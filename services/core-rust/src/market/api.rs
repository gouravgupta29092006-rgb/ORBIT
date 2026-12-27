use super::{
    domain::{now_ms, Interval},
    repository::{self, Query as DbQuery},
};
use crate::AppState;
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
    limit: Option<i64>,
    offset: Option<i64>,
    provider: Option<String>,
    pair: Option<String>,
    interval: Option<String>,
    search: Option<String>,
}
type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"error":{"code":code}})))
}
fn invalid() -> (StatusCode, Json<Value>) {
    error(StatusCode::BAD_REQUEST, "invalid_query")
}
fn internal() -> (StatusCode, Json<Value>) {
    error(StatusCode::INTERNAL_SERVER_ERROR, "database_error")
}
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-. ".contains(&b))
}
async fn list(
    State(state): State<AppState>,
    Path(kind): Path<String>,
    params: Result<Query<Params>, QueryRejection>,
) -> ApiResult {
    let Query(p) = params.map_err(|_| invalid())?;
    if !matches!(
        kind.as_str(),
        "providers"
            | "health"
            | "assets"
            | "pairs"
            | "tickers"
            | "candles"
            | "trades"
            | "orderbooks"
            | "pools"
            | "data-quality"
    ) {
        return Err(error(StatusCode::NOT_FOUND, "not_found"));
    }
    let limit = p.limit.unwrap_or(50);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit)
        || !(0..=100_000).contains(&offset)
        || p.provider
            .as_deref()
            .is_some_and(|s| !matches!(s, "binance" | "bybit" | "solana"))
        || p.pair.as_deref().is_some_and(|s| !safe(s))
        || p.search
            .as_deref()
            .is_some_and(|s| !safe(s) || s.len() > 64)
        || p.interval
            .as_deref()
            .is_some_and(|s| s.parse::<Interval>().is_err())
        || (p.provider.is_some() && !matches!(kind.as_str(), "pairs" | "tickers"))
        || (p.search.is_some() && !matches!(kind.as_str(), "assets" | "pairs" | "tickers"))
        || (p.pair.is_some()
            && !matches!(
                kind.as_str(),
                "tickers" | "candles" | "trades" | "orderbooks"
            ))
        || (p.interval.is_some() && kind != "candles")
        || (matches!(kind.as_str(), "candles" | "trades" | "orderbooks") && p.pair.is_none())
        || (kind == "candles" && p.interval.is_none())
    {
        return Err(invalid());
    }
    let q = DbQuery {
        limit,
        offset,
        provider: p.provider,
        pair: p.pair,
        interval: p.interval,
        search: p.search,
    };
    let mut data = repository::list(&state.pool, &kind, &q)
        .await
        .map_err(|_| internal())?;
    let more = data.len() > limit as usize;
    data.truncate(limit as usize);
    if kind == "health" {
        for h in &mut data {
            let freshness = h["last_observation_ms"]
                .as_i64()
                .zip(h["stale_after_ms"].as_i64())
                .map_or("unknown", |(last, ttl)| {
                    if now_ms().saturating_sub(last) > ttl {
                        "stale"
                    } else {
                        "fresh"
                    }
                });
            h["freshness_status"] = json!(freshness);
            h["stale"] = json!(freshness != "fresh");
            if h["status"] == "connected" && freshness != "fresh" {
                h["status"] = json!("stale");
            }
        }
    }
    if kind == "tickers" {
        let health = repository::list(
            &state.pool,
            "health",
            &DbQuery {
                limit: 10,
                offset: 0,
                provider: None,
                pair: None,
                interval: None,
                search: None,
            },
        )
        .await
        .map_err(|_| internal())?;
        for t in &mut data {
            if t["provider"] == "solana" {
                t["provenance"] = json!("dexscreener_estimate");
                t["verification"] = json!("unverified");
            }
            let ttl = health
                .iter()
                .find(|h| h["provider"] == t["provider"])
                .and_then(|h| h["stale_after_ms"].as_i64())
                .unwrap_or(0);
            let source = t["source_ms"].as_i64();
            let time = source.or_else(|| t["received_ms"].as_i64()).unwrap_or(0);
            t["stale"] = json!(time <= 0 || now_ms().saturating_sub(time) > ttl);
            t["freshness_basis"] = json!(if source.is_some() {
                "source"
            } else {
                "receipt"
            });
        }
    }
    if kind == "orderbooks" {
        for b in &mut data {
            b["snapshot_type"] = json!("rest_snapshot");
        }
    }
    Ok(Json(
        json!({"data":data,"limit":limit,"offset":offset,"next_offset":if more {Some(offset+limit)} else {None}}),
    ))
}
async fn health(
    State(state): State<AppState>,
    params: Result<Query<Params>, QueryRejection>,
) -> ApiResult {
    list(State(state), Path("health".into()), params).await
}
async fn detail(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
) -> ApiResult {
    if !matches!(kind.as_str(), "assets" | "pairs") {
        return Err(error(StatusCode::NOT_FOUND, "not_found"));
    }
    if !safe(&id) {
        return Err(invalid());
    }
    let value = repository::detail(&state.pool, &kind, &id)
        .await
        .map_err(|_| internal())?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "not_found"))?;
    Ok(Json(json!({"data":value})))
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers/health", get(health))
        .route("/{kind}", get(list))
        .route("/{kind}/{id}", get(detail))
}
