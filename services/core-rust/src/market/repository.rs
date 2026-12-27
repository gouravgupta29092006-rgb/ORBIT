use super::domain::*;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};

#[derive(Default)]
pub struct Batch {
    pub assets: Vec<Asset>,
    pub pairs: Vec<MarketPair>,
    pub tickers: Vec<MarketTicker>,
    pub candles: Vec<MarketCandle>,
    pub trades: Vec<MarketTrade>,
    pub books: Vec<OrderBookSnapshot>,
    pub pools: Vec<DexPool>,
    pub quality: Vec<QualityEvent>,
}

pub async fn register(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO market_providers(id,payload) VALUES(?,?)")
        .bind(id)
        .bind(json(&serde_json::json!({"id":id}))?)
        .execute(pool)
        .await?;
    Ok(())
}
fn json<T: Serialize>(value: &T) -> Result<String, sqlx::Error> {
    serde_json::to_string(value).map_err(|e| sqlx::Error::Protocol(e.to_string()))
}
pub async fn health(pool: &SqlitePool, value: &ProviderHealth) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let payload = json(value)?;
    sqlx::query("INSERT INTO provider_health(provider,payload) VALUES(?,?) ON CONFLICT(provider) DO UPDATE SET payload=excluded.payload")
        .bind(&value.provider).bind(&payload).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO market_sync_state(provider,payload) VALUES(?,?) ON CONFLICT(provider) DO UPDATE SET payload=excluded.payload")
        .bind(&value.provider).bind(payload).execute(&mut *tx).await?;
    tx.commit().await
}
pub async fn persist(
    pool: &SqlitePool,
    mut batch: Batch,
    retention_days: i64,
) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    for a in batch.assets {
        sqlx::query("INSERT INTO market_assets(id,symbol,payload) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET symbol=excluded.symbol,payload=json_set(excluded.payload,'$.created_ms',json_extract(market_assets.payload,'$.created_ms'))")
            .bind(&a.id).bind(&a.symbol).bind(json(&a)?).execute(&mut *tx).await?;
    }
    for p in batch.pairs {
        sqlx::query("INSERT INTO market_pairs(id,provider,symbol,base_id,quote_id,payload) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET symbol=excluded.symbol,base_id=excluded.base_id,quote_id=excluded.quote_id,payload=excluded.payload")
            .bind(&p.id).bind(&p.provider).bind(&p.symbol).bind(&p.base_id).bind(&p.quote_id).bind(json(&p)?).execute(&mut *tx).await?;
    }
    for t in batch.tickers {
        if !t.validate()
            || !t
                .pair_id
                .split_once(':')
                .is_some_and(|(p, id)| !p.is_empty() && !id.is_empty())
            || t.source_ms
                .is_some_and(|s| !valid_source_time(s, t.received_ms))
        {
            batch.quality.push(QualityEvent {
                provider: t.pair_id.split(':').next().unwrap_or_default().into(),
                code: "invalid_ticker".into(),
                reference: Some(t.pair_id),
                received_ms: t.received_ms,
            });
            continue;
        }
        let result = sqlx::query("INSERT INTO market_tickers(pair_id,received_ms,payload) VALUES(?,?,?) ON CONFLICT(pair_id) DO UPDATE SET received_ms=excluded.received_ms,payload=excluded.payload WHERE excluded.received_ms > market_tickers.received_ms AND (json_extract(market_tickers.payload,'$.source_ms') IS NULL OR json_extract(excluded.payload,'$.source_ms') > json_extract(market_tickers.payload,'$.source_ms'))")
            .bind(&t.pair_id).bind(t.received_ms).bind(json(&t)?).execute(&mut *tx).await?;
        if result.rows_affected() == 0 && t.source_ms.is_some() {
            let stored: String =
                sqlx::query_scalar("SELECT payload FROM market_tickers WHERE pair_id=?")
                    .bind(&t.pair_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let stored: MarketTicker =
                serde_json::from_str(&stored).map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
            if t.source_ms >= stored.source_ms && t.received_ms >= stored.received_ms {
                continue;
            }
            let provider = t.pair_id.split(':').next().unwrap_or_default();
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "out_of_order_ticker".into(),
                reference: Some(t.pair_id.clone()),
                received_ms: t.received_ms,
            });
        }
    }
    for c in batch.candles {
        if let Err(code) = c.validate() {
            batch.quality.push(QualityEvent {
                provider: c.provider.clone(),
                code: code.into(),
                reference: Some(c.pair_id.clone()),
                received_ms: c.received_ms,
            });
            continue;
        }
        if !c
            .pair_id
            .strip_prefix(&c.provider)
            .is_some_and(|s| s.starts_with(':') && s.len() > 1)
        {
            batch.quality.push(QualityEvent {
                provider: c.provider,
                code: "candle_provider_mismatch".into(),
                reference: Some(c.pair_id),
                received_ms: c.received_ms,
            });
            continue;
        }
        let result = sqlx::query("INSERT INTO market_candles(pair_id,interval,open_ms,complete,received_ms,payload) VALUES(?,?,?,?,?,?) ON CONFLICT(pair_id,interval,open_ms) DO UPDATE SET complete=excluded.complete,received_ms=excluded.received_ms,payload=excluded.payload WHERE market_candles.complete=0 AND excluded.received_ms > market_candles.received_ms AND json_extract(excluded.payload,'$.source_ms') > json_extract(market_candles.payload,'$.source_ms')")
            .bind(&c.pair_id).bind(c.interval.name()).bind(c.open_ms).bind(c.complete).bind(c.received_ms).bind(json(&c)?).execute(&mut *tx).await?;
        if result.rows_affected() == 0 && c.complete {
            let raw: String = sqlx::query_scalar(
                "SELECT payload FROM market_candles WHERE pair_id=? AND interval=? AND open_ms=?",
            )
            .bind(&c.pair_id)
            .bind(c.interval.name())
            .bind(c.open_ms)
            .fetch_one(&mut *tx)
            .await?;
            let stored: MarketCandle =
                serde_json::from_str(&raw).map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
            if stored.complete && !stored.same_values(&c) {
                batch.quality.push(QualityEvent {
                    provider: c.provider.clone(),
                    code: "completed_candle_conflict".into(),
                    reference: Some(c.pair_id.clone()),
                    received_ms: c.received_ms,
                });
            }
        }
    }
    for t in batch.trades {
        if !t.validate() {
            batch.quality.push(QualityEvent {
                provider: t.provider,
                code: "invalid_trade".into(),
                reference: Some(t.pair_id),
                received_ms: t.received_ms,
            });
            continue;
        }
        sqlx::query("INSERT OR IGNORE INTO market_trades(pair_id,trade_id,received_ms,payload) VALUES(?,?,?,?)")
            .bind(&t.pair_id).bind(&t.trade_id).bind(t.received_ms).bind(json(&t)?).execute(&mut *tx).await?;
    }
    for b in batch.books {
        if !b.validate() {
            batch.quality.push(QualityEvent {
                provider: b.provider,
                code: "invalid_book".into(),
                reference: Some(b.pair_id),
                received_ms: b.received_ms,
            });
            continue;
        }
        sqlx::query("INSERT INTO market_orderbooks(pair_id,received_ms,payload) VALUES(?,?,?) ON CONFLICT(pair_id) DO UPDATE SET received_ms=excluded.received_ms,payload=excluded.payload WHERE excluded.received_ms > market_orderbooks.received_ms AND (json_extract(market_orderbooks.payload,'$.source_ms') IS NULL OR json_extract(excluded.payload,'$.source_ms') > json_extract(market_orderbooks.payload,'$.source_ms')) AND (json_extract(market_orderbooks.payload,'$.source_ms') IS NOT NULL OR json_extract(market_orderbooks.payload,'$.sequence') IS NULL OR CAST(json_extract(excluded.payload,'$.sequence') AS INTEGER) >= CAST(json_extract(market_orderbooks.payload,'$.sequence') AS INTEGER))")
            .bind(&b.pair_id).bind(b.received_ms).bind(json(&b)?).execute(&mut *tx).await?;
    }
    for p in batch.pools {
        sqlx::query("INSERT INTO dex_pools(pair_id,received_ms,payload) VALUES(?,?,?) ON CONFLICT(pair_id) DO UPDATE SET received_ms=excluded.received_ms,payload=excluded.payload WHERE excluded.received_ms > dex_pools.received_ms")
            .bind(&p.pair_id).bind(p.received_ms).bind(json(&p)?).execute(&mut *tx).await?;
    }
    let quality_count = batch.quality.len();
    for q in batch.quality {
        sqlx::query("INSERT INTO data_quality_events(provider,received_ms,payload) VALUES(?,?,?)")
            .bind(&q.provider)
            .bind(q.received_ms)
            .bind(json(&q)?)
            .execute(&mut *tx)
            .await?;
    }
    let cutoff = now_ms().saturating_sub(retention_days * 86_400_000);
    for statement in [
        "DELETE FROM market_trades WHERE received_ms < ?",
        "DELETE FROM data_quality_events WHERE received_ms < ?",
    ] {
        sqlx::query(statement)
            .bind(cutoff)
            .execute(&mut *tx)
            .await?;
    }
    // Keep the trailing 1,001 completed inputs across interval boundaries.
    sqlx::query("DELETE FROM market_candles WHERE open_ms < ? AND open_ms < ? - 1002 * CASE interval WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 ELSE 86400000 END")
        .bind(cutoff).bind(now_ms()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(quality_count)
}

pub struct Query {
    pub limit: i64,
    pub offset: i64,
    pub provider: Option<String>,
    pub pair: Option<String>,
    pub interval: Option<String>,
    pub search: Option<String>,
}
pub async fn list(pool: &SqlitePool, kind: &str, q: &Query) -> Result<Vec<Value>, sqlx::Error> {
    let sql = match kind {
        "providers" => "SELECT payload FROM market_providers ORDER BY id LIMIT ?1 OFFSET ?2",
        "health" => "SELECT payload FROM provider_health ORDER BY provider LIMIT ?1 OFFSET ?2",
        "assets" => "SELECT payload FROM market_assets WHERE (?3 IS NULL OR symbol LIKE '%' || ?3 || '%') ORDER BY id LIMIT ?1 OFFSET ?2",
        "pairs" => "SELECT p.payload FROM market_pairs p JOIN market_assets b ON b.id=p.base_id JOIN market_assets q ON q.id=p.quote_id WHERE (?3 IS NULL OR p.provider=?3) AND (?4 IS NULL OR p.symbol LIKE '%' || ?4 || '%' OR b.symbol LIKE '%' || ?4 || '%' OR q.symbol LIKE '%' || ?4 || '%') ORDER BY p.id LIMIT ?1 OFFSET ?2",
        "tickers" => "SELECT json_set(t.payload,'$.symbol',p.symbol,'$.provider',p.provider,'$.base_symbol',b.symbol,'$.quote_symbol',q.symbol) FROM market_tickers t JOIN market_pairs p ON p.id=t.pair_id JOIN market_assets b ON b.id=p.base_id JOIN market_assets q ON q.id=p.quote_id WHERE (?3 IS NULL OR p.provider=?3) AND (?4 IS NULL OR t.pair_id=?4) AND (?5 IS NULL OR p.symbol LIKE '%' || ?5 || '%' OR b.symbol LIKE '%' || ?5 || '%' OR q.symbol LIKE '%' || ?5 || '%') ORDER BY t.pair_id LIMIT ?1 OFFSET ?2",
        "candles" => "SELECT payload FROM market_candles WHERE pair_id=?3 AND interval=?4 ORDER BY open_ms DESC LIMIT ?1 OFFSET ?2",
        "trades" => "SELECT payload FROM market_trades WHERE pair_id=?3 ORDER BY received_ms DESC,trade_id LIMIT ?1 OFFSET ?2",
        "orderbooks" => "SELECT payload FROM market_orderbooks WHERE pair_id=?3 ORDER BY received_ms DESC LIMIT ?1 OFFSET ?2",
        "pools" => "SELECT payload FROM dex_pools ORDER BY pair_id LIMIT ?1 OFFSET ?2",
        "data-quality" => "SELECT payload FROM data_quality_events ORDER BY id DESC LIMIT ?1 OFFSET ?2",
        _ => return Err(sqlx::Error::Protocol("unknown market resource".into())),
    };
    let mut query = sqlx::query(sql).bind(q.limit + 1).bind(q.offset);
    match kind {
        "assets" => {
            query = query.bind(&q.search);
        }
        "pairs" => {
            query = query.bind(&q.provider).bind(&q.search);
        }
        "tickers" => {
            query = query.bind(&q.provider).bind(&q.pair).bind(&q.search);
        }
        "candles" => {
            query = query.bind(&q.pair).bind(&q.interval);
        }
        "trades" | "orderbooks" => {
            query = query.bind(&q.pair);
        }
        _ => {}
    }
    let rows = query.fetch_all(pool).await?;
    rows.into_iter()
        .map(|row| {
            let raw: String = row.try_get(0)?;
            serde_json::from_str(&raw).map_err(|e| sqlx::Error::Protocol(e.to_string()))
        })
        .collect()
}
pub async fn detail(pool: &SqlitePool, kind: &str, id: &str) -> Result<Option<Value>, sqlx::Error> {
    let sql = match kind {
        "assets" => "SELECT payload FROM market_assets WHERE id=?",
        "pairs" => "SELECT payload FROM market_pairs WHERE id=?",
        _ => return Ok(None),
    };
    let raw: Option<String> = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_optional(pool)
        .await?;
    raw.map(|v| serde_json::from_str(&v).map_err(|e| sqlx::Error::Protocol(e.to_string())))
        .transpose()
}
