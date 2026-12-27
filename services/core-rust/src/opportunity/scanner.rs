use super::domain::*;
use crate::{
    market::domain::{Interval, MarketPair, OrderBookSnapshot},
    regime::domain::Observation,
};
use sqlx::SqlitePool;

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Progress {
    pub cursor: String,
    pub scanned: u64,
    pub total: u64,
    pub without_features: u64,
    pub cycles: u64,
    pub last_scan_ms: i64,
    pub failures: u64,
    pub status: String,
    pub config_id: String,
}
pub async fn progress(pool: &SqlitePool) -> Result<Progress, String> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT payload FROM opportunity_scanner WHERE singleton=1")
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    raw.map(|s| serde_json::from_str(&s).map_err(err))
        .unwrap_or_else(|| Ok(Progress::default()))
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn healthy(raw: &str, now: i64) -> bool {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .is_some_and(|h| {
            h["status"] == "connected"
                && h["ingestion_status"] == "success"
                && h["quality_status"] == "valid"
                && h["freshness_status"] == "fresh"
                && h["last_observation_ms"]
                    .as_i64()
                    .zip(h["stale_after_ms"].as_i64())
                    .is_some_and(|(t, ttl)| t <= now && now - t <= ttl && ttl > 0)
        })
}
pub async fn pairs(
    pool: &SqlitePool,
    c: &Config,
    cursor: &str,
) -> Result<(Vec<MarketPair>, u64, u64), String> {
    let providers = serde_json::to_string(&c.providers).map_err(err)?;
    let assets = serde_json::to_string(&c.assets).map_err(err)?;
    let pairs = serde_json::to_string(&c.pairs).map_err(err)?;
    let thresholds = crate::regime::domain::Thresholds::load()?;
    let definition = crate::regime::repository::definition_id(pool, &thresholds).await?;
    let universe="FROM market_pairs p JOIN market_assets a ON a.id=p.base_id WHERE p.provider IN (SELECT value FROM json_each(?1)) AND (json_array_length(?2)=0 OR p.base_id IN (SELECT value FROM json_each(?2)) OR a.symbol IN (SELECT value FROM json_each(?2))) AND (json_array_length(?3)=0 OR p.id IN (SELECT value FROM json_each(?3)))";
    let all: i64 = sqlx::query_scalar(&format!("SELECT count(*) {universe}"))
        .bind(&providers)
        .bind(&assets)
        .bind(&pairs)
        .fetch_one(pool)
        .await
        .map_err(err)?;
    let filter =
        format!("{universe} AND EXISTS (SELECT 1 FROM regime_observations r WHERE r.pair_id=p.id AND r.definition_id=?4)");
    let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) {filter}"))
        .bind(&providers)
        .bind(&assets)
        .bind(&pairs)
        .bind(&definition)
        .fetch_one(pool)
        .await
        .map_err(err)?;
    let rows: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT p.payload {filter} AND p.id>?5 ORDER BY p.id LIMIT ?6"
    ))
    .bind(providers)
    .bind(assets)
    .bind(pairs)
    .bind(definition)
    .bind(cursor)
    .bind(c.batch_size as i64)
    .fetch_all(pool)
    .await
    .map_err(err)?;
    Ok((
        rows.iter()
            .map(|v| serde_json::from_str(v).map_err(err))
            .collect::<Result<_, _>>()?,
        count as u64,
        (all - count).max(0) as u64,
    ))
}
pub async fn contexts(
    pool: &SqlitePool,
    pair: &MarketPair,
    now: i64,
) -> Result<Vec<Context>, String> {
    let thresholds = crate::regime::domain::Thresholds::load()?;
    let def = crate::regime::repository::definition_id(pool, &thresholds).await?;
    let health: Option<String> =
        sqlx::query_scalar("SELECT payload FROM provider_health WHERE provider=?")
            .bind(&pair.provider)
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    let healthy = health.as_deref().is_some_and(|h| self::healthy(h, now));
    let raw: Option<String> =
        sqlx::query_scalar("SELECT payload FROM market_orderbooks WHERE pair_id=?")
            .bind(&pair.id)
            .fetch_optional(pool)
            .await
            .map_err(err)?;
    let book: Option<OrderBookSnapshot> = raw.and_then(|s| serde_json::from_str(&s).ok());
    let mut result = Vec::new();
    for tf in Interval::ALL {
        let dirty: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM quant_dirty WHERE pair_id=? AND interval=?)",
        )
        .bind(&pair.id)
        .bind(tf.name())
        .fetch_one(pool)
        .await
        .map_err(err)?;
        if dirty {
            continue;
        }
        let rows:Vec<(String,String)>=sqlx::query_as("SELECT r.payload,c.payload FROM regime_observations r JOIN market_candles c ON c.pair_id=r.pair_id AND c.interval=r.interval AND c.open_ms=r.close_ms-?1 AND c.complete=1 WHERE r.pair_id=?2 AND r.interval=?3 AND r.definition_id=?4 AND r.close_ms<=?5 AND json_extract(r.payload,'$.available_ms')<=?5 ORDER BY r.close_ms DESC LIMIT 2")
            .bind(tf.ms()).bind(&pair.id).bind(tf.name()).bind(&def).bind(now).fetch_all(pool).await.map_err(err)?;
        let mut observations = Vec::new();
        for (r, c) in rows {
            let o: Observation = serde_json::from_str(&r).map_err(err)?;
            let candle: serde_json::Value = serde_json::from_str(&c).map_err(err)?;
            let price: rust_decimal::Decimal =
                serde_json::from_value(candle["close"].clone()).map_err(err)?;
            observations.push((o, price));
        }
        if let Some((current, price)) = observations.first().cloned() {
            let previous = observations
                .get(1)
                .filter(|(o, _)| current.close_ms - o.close_ms == tf.ms())
                .map(|(o, _)| o.clone());
            result.push(Context {
                pair: pair.clone(),
                current,
                previous,
                higher: vec![],
                price,
                book: book.clone(),
                healthy,
                now,
            });
        }
    }
    let all = result.clone();
    for ctx in &mut result {
        let step: Interval = ctx.current.timeframe.parse()?;
        ctx.higher = all
            .iter()
            .filter(|x| {
                let other = x
                    .current
                    .timeframe
                    .parse::<Interval>()
                    .map_or(0, |v| v.ms());
                other > step.ms()
                    && x.current.quality == "valid"
                    && x.current.close_ms <= ctx.current.close_ms
                    && now - x.current.close_ms <= 3 * other
            })
            .map(|x| x.current.clone())
            .collect();
    }
    Ok(result)
}
pub async fn scan(pool: &SqlitePool, c: &Config, now: i64) -> Result<Progress, String> {
    let mut p = progress(pool).await?;
    if p.config_id != c.id() {
        super::repository::invalidate_all(pool, now).await?;
        super::repository::store_config(pool, c).await?;
        p = Progress {
            config_id: c.id(),
            ..Default::default()
        };
    }
    let (pairs, total, without_features) = pairs(pool, c, &p.cursor).await?;
    if p.cursor.is_empty() {
        p.failures = 0;
    }
    p.total = total;
    p.without_features = without_features;
    p.status = "scanning".into();
    for pair in &pairs {
        match contexts(pool, pair, now).await {
            Ok(contexts) => {
                if let Err(e) =
                    super::repository::evaluate_pair(pool, pair, &contexts, c, now).await
                {
                    p.failures += 1;
                    tracing::warn!(pair=%pair.id,error=%e,"opportunity persistence failed");
                }
            }
            Err(e) => {
                p.failures += 1;
                tracing::warn!(provider=%pair.provider,error=%e,"opportunity input failed");
            }
        }
        p.cursor = pair.id.clone();
        p.scanned += 1;
    }
    if pairs.len() < c.batch_size || p.scanned >= total {
        p.cursor.clear();
        p.scanned = 0;
        p.cycles += 1;
        p.status = "cycle_complete".into();
    }
    p.last_scan_ms = now;
    super::repository::rank(pool, now).await?;
    sqlx::query("INSERT INTO opportunity_scanner VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET payload=excluded.payload")
        .bind(serde_json::to_string(&p).map_err(err)?).execute(pool).await.map_err(err)?;
    Ok(p)
}
