use super::domain::*;
use crate::market::domain::{Interval, MarketCandle};
use sqlx::SqlitePool;
pub const WARMUP: usize = 250;
pub async fn load(pool: &SqlitePool, c: &ExperimentConfig) -> Result<Vec<Series>, String> {
    let mut series = Vec::new();
    for pair in &c.pairs {
        for tf in &c.timeframes {
            let step: Interval = tf.parse()?;
            let before:Vec<String>=sqlx::query_scalar("SELECT payload FROM market_candles WHERE pair_id=? AND interval=? AND complete=1 AND open_ms<? ORDER BY open_ms DESC LIMIT ?")
                .bind(pair).bind(tf).bind(c.start_ms).bind(WARMUP as i64).fetch_all(pool).await.map_err(|e|e.to_string())?;
            let range:Vec<String>=sqlx::query_scalar("SELECT payload FROM market_candles WHERE pair_id=? AND interval=? AND open_ms>=? AND open_ms<? ORDER BY open_ms LIMIT 1201")
                .bind(pair).bind(tf).bind(c.start_ms).bind(c.end_ms).fetch_all(pool).await.map_err(|e|e.to_string())?;
            if range.len() > 1200 {
                return Err("too many stored candles".into());
            }
            let mut raw = before;
            raw.reverse();
            raw.extend(range);
            let candles: Vec<MarketCandle> = raw
                .iter()
                .map(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
                .collect::<Result<_, _>>()?;
            let mut s = assess(pair, step, c, candles);
            let raw: Option<String> =
                sqlx::query_scalar("SELECT payload FROM market_pairs WHERE id=?")
                    .bind(pair)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if let Some(raw) = raw {
                let meta: crate::market::domain::MarketPair =
                    serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                s.asset = meta
                    .base_id
                    .split(':')
                    .nth(1)
                    .unwrap_or(&meta.base_id)
                    .into();
                s.metadata = Some(meta);
            }
            series.push(s);
        }
    }
    let quotes: std::collections::HashSet<_> = series
        .iter()
        .filter_map(|s| s.metadata.as_ref())
        .map(|p| p.quote_id.split(':').nth(1).unwrap_or(&p.quote_id))
        .collect();
    if quotes.len() > 1 {
        return Err("all pairs must share a quote currency".into());
    }
    Ok(series)
}
pub fn assess(pair: &str, tf: Interval, c: &ExperimentConfig, raw: Vec<MarketCandle>) -> Series {
    let step = tf.ms();
    let first = if c.start_ms % step == 0 {
        c.start_ms
    } else {
        c.start_ms + (step - c.start_ms % step)
    };
    let expected = ((c.end_ms - first).max(0) / step) as u64;
    let mut coverage = Coverage {
        pair: pair.into(),
        timeframe: tf.name().into(),
        expected,
        ..Default::default()
    };
    let mut candles = Vec::new();
    let mut last = None;
    for bar in raw {
        let in_range = bar.open_ms >= first && bar.close_ms <= c.end_ms;
        if last == Some(bar.open_ms) {
            if in_range {
                coverage.duplicates += 1;
            }
            continue;
        }
        if last.is_some_and(|v| v > bar.open_ms) {
            if in_range {
                coverage.invalid += 1;
            }
            continue;
        }
        last = Some(bar.open_ms);
        if !bar.complete {
            if in_range {
                coverage.incomplete += 1;
            }
            continue;
        }
        if bar.pair_id != pair
            || bar.interval != tf
            || bar.validate().is_err()
            || !["binance", "bybit"].contains(&bar.provider.as_str())
            || !pair.starts_with(&format!("{}:", bar.provider))
        {
            if in_range {
                coverage.invalid += 1;
            }
            continue;
        }
        let deadline = bar.close_ms.saturating_add(c.execution.publication_lag_ms);
        if bar.received_ms > deadline || bar.source_ms.is_some_and(|s| s > deadline) {
            if in_range {
                coverage.late += 1;
            }
            if !c.allow_backfill_assumption {
                continue;
            }
            coverage.assumed = true;
        }
        if in_range {
            coverage.present += 1;
            coverage.first_ms.get_or_insert(bar.open_ms);
            coverage.last_ms = Some(bar.close_ms);
        } else if bar.open_ms < first {
            coverage.warmup += 1;
        }
        candles.push(bar);
    }
    coverage.missing = expected.saturating_sub(coverage.present);
    Series {
        pair: pair.into(),
        asset: pair.into(),
        metadata: None,
        timeframe: tf.name().into(),
        candles,
        coverage,
    }
}
pub fn fingerprint<T: serde::Serialize>(v: &T) -> Result<String, String> {
    let bytes = serde_json::to_vec(v).map_err(|e| e.to_string())?;
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("{h:016x}"))
}
