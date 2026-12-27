use super::{calculator::Feature, Parameters, BLOCK, CONTEXT, VERSION};
use crate::market::domain::{now_ms, Interval, MarketCandle};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};

pub const STEP: &str = "CASE interval WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END";

pub fn definition(p: &Parameters) -> (String, String) {
    let json = serde_json::to_string(p).expect("parameters serialize");
    let hash = json.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    (format!("v{VERSION}-{hash:016x}"), json)
}
pub async fn initialize(pool: &SqlitePool, p: &Parameters) -> Result<String, String> {
    let (id, json) = definition(p);
    let mut tx = pool.begin().await.map_err(err)?;
    sqlx::query("INSERT OR IGNORE INTO quant_definitions(id,version,parameters) VALUES(?,?,?)")
        .bind(&id)
        .bind(VERSION)
        .bind(&json)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    let stored: String = sqlx::query_scalar("SELECT parameters FROM quant_definitions WHERE id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(err)?;
    if stored != json {
        return Err("quant_definition_collision".into());
    }
    let previous: Option<String> =
        sqlx::query_scalar("SELECT definition_id FROM quant_active WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(err)?;
    if previous.as_ref() != Some(&id) {
        sqlx::query("DELETE FROM quant_dirty")
            .execute(&mut *tx)
            .await
            .map_err(err)?;
        let seed = format!("INSERT INTO quant_dirty(pair_id,interval,block_start) SELECT pair_id,interval,(open_ms/(256*step))*(256*step) FROM (SELECT pair_id,interval,open_ms,{STEP} AS step FROM market_candles WHERE complete=1) WHERE step IS NOT NULL GROUP BY pair_id,interval,(open_ms/(256*step))");
        sqlx::query(&seed).execute(&mut *tx).await.map_err(err)?;
        sqlx::query("INSERT INTO quant_active(singleton,definition_id) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET definition_id=excluded.definition_id")
            .bind(&id).execute(&mut *tx).await.map_err(err)?;
    }
    tx.commit().await.map_err(err)?;
    Ok(id)
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub struct Job {
    pub pair: String,
    pub interval: Interval,
    pub start: i64,
    pub revision: i64,
    pub propagate: bool,
}
pub async fn next_job(pool: &SqlitePool) -> Result<Option<Job>, String> {
    let row = sqlx::query("SELECT pair_id,interval,block_start,revision,propagate FROM quant_dirty WHERE retry_after_ms<=? ORDER BY block_start DESC LIMIT 1")
        .bind(now_ms())
        .fetch_optional(pool).await.map_err(err)?;
    row.map(|r| {
        let interval: String = r.get("interval");
        Ok(Job {
            pair: r.get("pair_id"),
            interval: interval.parse()?,
            start: r.get("block_start"),
            revision: r.get("revision"),
            propagate: r.get::<i64, _>("propagate") != 0,
        })
    })
    .transpose()
}
pub async fn inputs(pool: &SqlitePool, job: &Job) -> Result<(Vec<MarketCandle>, bool), String> {
    let step = job.interval.ms();
    let end = job.start + BLOCK * step;
    let rows: Vec<String> = sqlx::query_scalar("SELECT payload FROM market_candles WHERE pair_id=? AND interval=? AND complete=1 AND open_ms>=? AND open_ms<? ORDER BY open_ms")
        .bind(&job.pair).bind(job.interval.name()).bind(job.start.saturating_sub(CONTEXT*step).max(0)).bind(end)
        .fetch_all(pool).await.map_err(err)?;
    let mut candles = Vec::new();
    let mut future = false;
    let now = now_ms();
    for raw in rows {
        let c: MarketCandle = serde_json::from_str(&raw).map_err(err)?;
        if c.close_ms > now {
            future = true;
        } else {
            candles.push(c);
        }
    }
    Ok((candles, future))
}
#[derive(Serialize)]
struct Stored<'a> {
    name: &'a str,
    value: Option<String>,
    status: &'a str,
    open_ms: i64,
    close_ms: i64,
    input_start_ms: i64,
    input_count: usize,
    available_ms: i64,
}
pub async fn commit(
    pool: &SqlitePool,
    job: &Job,
    id: &str,
    features: &[Feature],
    future: bool,
) -> Result<(), String> {
    let step = job.interval.ms();
    let end = job.start + BLOCK * step;
    let data: Vec<_> = features
        .iter()
        .filter(|f| f.open_ms >= job.start && f.open_ms < end)
        .map(|f| Stored {
            name: &f.name,
            value: f.value.map(|v| v.to_string()),
            status: f.status,
            open_ms: f.open_ms,
            close_ms: f.close_ms,
            input_start_ms: f.input_start_ms,
            input_count: f.input_count,
            available_ms: f.available_ms,
        })
        .collect();
    let json = serde_json::to_string(&data).map_err(err)?;
    let mut tx = pool.begin().await.map_err(err)?;
    // A newly inserted candle changes revision. Never publish a stale calculation.
    let removed = sqlx::query(
        "DELETE FROM quant_dirty WHERE pair_id=? AND interval=? AND block_start=? AND revision=?",
    )
    .bind(&job.pair)
    .bind(job.interval.name())
    .bind(job.start)
    .bind(job.revision)
    .execute(&mut *tx)
    .await
    .map_err(err)?
    .rows_affected();
    if removed == 0 {
        tx.rollback().await.map_err(err)?;
        return Ok(());
    }
    sqlx::query("DELETE FROM quant_features WHERE pair_id=? AND interval=? AND definition_id=? AND open_ms>=? AND open_ms<?")
        .bind(&job.pair).bind(job.interval.name()).bind(id).bind(job.start).bind(end)
        .execute(&mut *tx).await.map_err(err)?;
    sqlx::query("INSERT INTO quant_features(pair_id,interval,definition_id,name,open_ms,close_ms,input_start_ms,input_count,available_ms,status,value,calculated_ms) SELECT ?1,?2,?3,json_extract(value,'$.name'),json_extract(value,'$.open_ms'),json_extract(value,'$.close_ms'),json_extract(value,'$.input_start_ms'),json_extract(value,'$.input_count'),json_extract(value,'$.available_ms'),json_extract(value,'$.status'),json_extract(value,'$.value'),?4 FROM json_each(?5)")
        .bind(&job.pair).bind(job.interval.name()).bind(id).bind(now_ms()).bind(json)
        .execute(&mut *tx).await.map_err(err)?;
    if job.propagate {
        let last = end + CONTEXT * step;
        sqlx::query("INSERT INTO quant_dirty(pair_id,interval,block_start,revision,propagate) SELECT DISTINCT pair_id,interval,(open_ms / ?1)*?1,1,0 FROM market_candles WHERE pair_id=?2 AND interval=?3 AND complete=1 AND open_ms>=?4 AND open_ms<?5 ON CONFLICT(pair_id,interval,block_start) DO UPDATE SET revision=revision+1")
            .bind(BLOCK*step).bind(&job.pair).bind(job.interval.name()).bind(end).bind(last)
            .execute(&mut *tx).await.map_err(err)?;
    }
    if future {
        sqlx::query("INSERT INTO quant_dirty(pair_id,interval,block_start,revision,propagate,retry_after_ms) VALUES(?,?,?,1,0,?) ON CONFLICT(pair_id,interval,block_start) DO UPDATE SET revision=revision+1")
            .bind(&job.pair).bind(job.interval.name()).bind(job.start).bind(now_ms()+5000).execute(&mut *tx).await.map_err(err)?;
    }
    tx.commit().await.map_err(err)
}

pub async fn defer(pool: &SqlitePool, job: &Job) -> Result<(), String> {
    sqlx::query("UPDATE quant_dirty SET failures=failures+1,retry_after_ms=? WHERE pair_id=? AND interval=? AND block_start=? AND revision=?")
        .bind(now_ms()+60_000).bind(&job.pair).bind(job.interval.name()).bind(job.start).bind(job.revision)
        .execute(pool).await.map_err(err)?;
    Ok(())
}

#[derive(Default)]
pub struct FeatureQuery<'a> {
    pub pair: Option<&'a str>,
    pub interval: Option<&'a str>,
    pub name: Option<&'a str>,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub as_of: Option<i64>,
    pub limit: i64,
    pub indicators: bool,
}
pub async fn features(pool: &SqlitePool, q: &FeatureQuery<'_>) -> Result<Vec<Value>, String> {
    // Dirty blocks and their dependent context are hidden until recalculated.
    let sql = "SELECT json_object('pair_id',f.pair_id,'provider',p.provider,'base_id',p.base_id,'interval',f.interval,'name',f.name,'value',f.value,'status',f.status,'open_ms',f.open_ms,'close_ms',f.close_ms,'input_start_ms',f.input_start_ms,'input_count',f.input_count,'available_ms',f.available_ms,'calculated_ms',f.calculated_ms,'definition_id',f.definition_id,'version',d.version,'parameters',json(d.parameters),'candle_status','completed') FROM quant_features f JOIN market_pairs p ON p.id=f.pair_id JOIN quant_definitions d ON d.id=f.definition_id JOIN quant_active a ON a.definition_id=f.definition_id WHERE (?1 IS NULL OR f.pair_id=?1) AND (?2 IS NULL OR f.interval=?2) AND (?3 IS NULL OR f.name=?3) AND (?4 IS NULL OR f.close_ms>=?4) AND (?5 IS NULL OR f.close_ms<=?5) AND (?6 IS NULL OR (f.close_ms<=?6 AND f.available_ms<=?6)) AND (?7=0 OR f.name NOT IN ('zscore','mad_zscore','rolling_mean','rolling_stddev','ewma_volatility')) AND NOT EXISTS (SELECT 1 FROM quant_dirty q WHERE q.pair_id=f.pair_id AND q.interval=f.interval AND q.block_start<=f.open_ms AND f.open_ms<q.block_start+1280*CASE f.interval WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END) ORDER BY f.close_ms DESC,f.pair_id,f.name LIMIT ?8";
    let rows: Vec<String> = sqlx::query_scalar(sql)
        .bind(q.pair)
        .bind(q.interval)
        .bind(q.name)
        .bind(q.start)
        .bind(q.end)
        .bind(q.as_of)
        .bind(q.indicators)
        .bind(q.limit)
        .fetch_all(pool)
        .await
        .map_err(err)?;
    rows.iter()
        .map(|r| serde_json::from_str(r).map_err(err))
        .collect()
}
