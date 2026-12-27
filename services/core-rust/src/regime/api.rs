use super::{domain::*, multitimeframe};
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
    pair: Option<String>,
    timeframe: Option<String>,
    regime_type: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    limit: Option<i64>,
}
type Res = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn bad() -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":"invalid_query"})),
    )
}
fn internal() -> (StatusCode, Json<Value>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error":"regime_unavailable"})),
    )
}
fn healthy(raw: Option<String>) -> bool {
    raw.and_then(|h| serde_json::from_str::<Value>(&h).ok())
        .is_some_and(|h| {
            h["status"] == "connected"
                && h["ingestion_status"] == "success"
                && h["quality_status"] == "valid"
                && h["freshness_status"] == "fresh"
                && h["last_observation_ms"]
                    .as_i64()
                    .zip(h["stale_after_ms"].as_i64())
                    .is_some_and(|(observed, ttl)| {
                        ttl > 0 && observed <= now_ms() && now_ms().saturating_sub(observed) <= ttl
                    })
        })
}
async fn read(
    s: AppState,
    p: Result<Query<Params>, QueryRejection>,
    pair: Option<String>,
    trans: bool,
    latest: bool,
) -> Res {
    let Query(p) = p.map_err(|_| bad())?;
    if pair.is_some() && p.pair.is_some() {
        return Err(bad());
    }
    let pair = pair.or_else(|| p.pair.clone());
    if pair.as_ref().is_some_and(|x| {
        x.is_empty()
            || x.len() > 128
            || !x
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":_-.".contains(&b))
    }) || p
        .timeframe
        .as_ref()
        .is_some_and(|x| x.parse::<Interval>().is_err())
        || p.regime_type.as_ref().is_some_and(|x| {
            ![
                "trend",
                "range",
                "volatility",
                "structure",
                "liquidity",
                "quality",
            ]
            .contains(&x.as_str())
        })
        || !(1..=500).contains(&p.limit.unwrap_or(100))
        || [p.start, p.end]
            .into_iter()
            .flatten()
            .any(|v| v <= 0 || v > now_ms())
        || p.start.zip(p.end).is_some_and(|(a, b)| a > b)
    {
        return Err(bad());
    }
    let thresholds = Thresholds::load().map_err(|_| internal())?;
    let id = super::repository::definition_id(&s.pool, &thresholds)
        .await
        .map_err(|_| internal())?;
    let table = if trans {
        "regime_transitions"
    } else {
        "regime_observations"
    };
    let sql=format!("SELECT payload FROM {table} r WHERE definition_id=?1 AND (?2 IS NULL OR pair_id=?2) AND (?3 IS NULL OR interval=?3) AND (?4 IS NULL OR close_ms>=?4) AND (?5 IS NULL OR close_ms<=?5) AND (?6 IS NULL OR {}) AND (?5 IS NULL OR EXISTS (SELECT 1 FROM regime_observations o WHERE o.pair_id=r.pair_id AND o.interval=r.interval AND o.close_ms=r.close_ms AND o.definition_id=r.definition_id AND json_extract(o.payload,'$.available_ms')<=?5)) AND NOT EXISTS (SELECT 1 FROM quant_dirty d WHERE d.pair_id=r.pair_id AND d.interval=r.interval) AND (?8=0 OR close_ms=(SELECT max(x.close_ms) FROM {table} x WHERE x.pair_id=r.pair_id AND x.interval=r.interval AND x.definition_id=r.definition_id)) ORDER BY close_ms DESC LIMIT ?7",
        if trans {"dimension=?6"} else {"json_type(payload,'$.dimensions.' || ?6) IS NOT NULL"});
    let raw: Vec<String> = sqlx::query_scalar(&sql)
        .bind(id)
        .bind(&pair)
        .bind(&p.timeframe)
        .bind(p.start)
        .bind(p.end)
        .bind(&p.regime_type)
        .bind(p.limit.unwrap_or(100))
        .bind(latest)
        .fetch_all(&s.pool)
        .await
        .map_err(|_| internal())?;
    let mut rows: Vec<Value> = raw
        .iter()
        .map(|r| serde_json::from_str(r).map_err(|_| internal()))
        .collect::<Result<_, _>>()?;
    if !trans {
        for row in &mut rows {
            let step = row["timeframe"]
                .as_str()
                .and_then(|v| v.parse::<Interval>().ok())
                .map_or(0, |v| v.ms());
            let close = row["close_ms"].as_i64().unwrap_or(0);
            row["stale"] = json!(p.end.unwrap_or_else(now_ms).saturating_sub(close) > 3 * step);
            if p.end.is_none() {
                let pair = row["pair"].as_str().unwrap_or_default();
                let health:Option<String>=sqlx::query_scalar("SELECT h.payload FROM provider_health h JOIN market_pairs p ON p.provider=h.provider WHERE p.id=?")
                    .bind(pair).fetch_optional(&s.pool).await.map_err(|_|internal())?;
                let healthy = healthy(health);
                if !healthy || row["stale"] == true {
                    row["quality"] = json!(if row["stale"] == true {
                        "stale"
                    } else {
                        "unreliable"
                    });
                    row["dimensions"] = json!({"quality":{"label":row["quality"],"score":0,"supporting":[],"explanation":"Current market health or freshness is insufficient"}});
                }
            }
        }
    }
    Ok(Json(json!({"data":rows})))
}
async fn list(State(s): State<AppState>, p: Result<Query<Params>, QueryRejection>) -> Res {
    read(s, p, None, false, false).await
}
async fn pair(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Params>, QueryRejection>,
) -> Res {
    read(s, p, Some(id), false, false).await
}
async fn frames(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Params>, QueryRejection>,
) -> Res {
    read(s, p, Some(id), false, true).await
}
async fn transitions(
    State(s): State<AppState>,
    Path(id): Path<String>,
    p: Result<Query<Params>, QueryRejection>,
) -> Res {
    read(s, p, Some(id), true, false).await
}
async fn summary(State(s): State<AppState>, p: Result<Query<Params>, QueryRejection>) -> Res {
    let Query(p) = p.map_err(|_| bad())?;
    let id = p.pair.clone().ok_or_else(bad)?;
    summarize(s, id, p).await
}
async fn pair_summary(State(s): State<AppState>, Path(id): Path<String>) -> Res {
    summarize(s, id, Params::default()).await
}
async fn summarize(s: AppState, id: String, p: Params) -> Res {
    if p.regime_type.is_some()
        || p.timeframe
            .as_ref()
            .is_some_and(|v| v.parse::<Interval>().is_err())
        || p.limit.is_some_and(|v| !(1..=6).contains(&v))
        || [p.start, p.end]
            .into_iter()
            .flatten()
            .any(|v| v <= 0 || v > now_ms())
        || p.start.zip(p.end).is_some_and(|(a, b)| a > b)
    {
        return Err(bad());
    }
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-.".contains(&b))
    {
        return Err(bad());
    }
    let thresholds = Thresholds::load().map_err(|_| internal())?;
    let def = super::repository::definition_id(&s.pool, &thresholds)
        .await
        .map_err(|_| internal())?;
    let health:Option<String>=sqlx::query_scalar("SELECT h.payload FROM provider_health h JOIN market_pairs p ON p.provider=h.provider WHERE p.id=?")
      .bind(&id).fetch_optional(&s.pool).await.map_err(|_|internal())?;
    let healthy = healthy(health);
    let at = p.end.unwrap_or_else(now_ms);
    let mut rows = Vec::new();
    for tf in Interval::ALL {
        if p.timeframe.as_ref().is_some_and(|v| v != tf.name())
            || rows.len() >= p.limit.unwrap_or(6) as usize
        {
            continue;
        }
        let raw:Option<String>=sqlx::query_scalar("SELECT payload FROM regime_observations o WHERE pair_id=?1 AND interval=?2 AND definition_id=?3 AND close_ms>=?4 AND close_ms<=?5 AND json_extract(payload,'$.available_ms')<=?5 AND NOT EXISTS (SELECT 1 FROM quant_dirty d WHERE d.pair_id=o.pair_id AND d.interval=o.interval) ORDER BY close_ms DESC LIMIT 1")
          .bind(&id).bind(tf.name()).bind(&def).bind(p.start.unwrap_or(1)).bind(at).fetch_optional(&s.pool).await.map_err(|_|internal())?;
        if let Some(mut o) = raw.and_then(|x| serde_json::from_str::<Observation>(&x).ok()) {
            if !healthy && p.end.is_none() {
                o.quality = "unreliable".into();
            }
            rows.push(o);
        }
    }
    Ok(Json(multitimeframe::summarize(&rows, at)))
}
async fn health(State(s): State<AppState>) -> Res {
    let errors: i64 =
        sqlx::query_scalar("SELECT count(*) FROM regime_runs WHERE error IS NOT NULL")
            .fetch_one(&s.pool)
            .await
            .map_err(|_| internal())?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM regime_runs")
        .fetch_one(&s.pool)
        .await
        .map_err(|_| internal())?;
    Ok(Json(
        json!({"status":if errors>0 {"degraded"} else if count==0 {"waiting"} else {"ready"},"groups":count,"failed":errors}),
    ))
}
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list))
        .route("/health", get(health))
        .route("/summary", get(summary))
        .route("/{pair}", get(pair))
        .route("/{pair}/timeframes", get(frames))
        .route("/{pair}/transitions", get(transitions))
        .route("/{pair}/summary", get(pair_summary))
}
