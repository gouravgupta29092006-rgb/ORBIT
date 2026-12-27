use super::{classifier, domain::*, transitions::Tracker};
use crate::{
    market::domain::{now_ms, Interval},
    quant,
};
use rust_decimal::Decimal;
use sqlx::{Row, SqlitePool};
use std::collections::BTreeMap;

pub async fn definition_id(pool: &SqlitePool, t: &Thresholds) -> Result<String, String> {
    let quant: Option<String> =
        sqlx::query_scalar("SELECT definition_id FROM quant_active WHERE singleton=1")
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    Ok(format!(
        "{}:{}",
        t.id(),
        quant.as_deref().unwrap_or("uninitialized")
    ))
}

pub async fn groups(pool: &SqlitePool) -> Result<Vec<(String, String)>, String> {
    sqlx::query_as("SELECT DISTINCT pair_id,interval FROM quant_features f JOIN quant_active a ON a.definition_id=f.definition_id WHERE NOT EXISTS (SELECT 1 FROM quant_dirty d WHERE d.pair_id=f.pair_id AND d.interval=f.interval) ORDER BY pair_id,interval LIMIT 1000")
        .fetch_all(pool).await.map_err(|e| e.to_string())
}
pub async fn rebuild(
    pool: &SqlitePool,
    pair: &str,
    tf: &str,
    t: &Thresholds,
) -> Result<(), String> {
    let step: Interval = tf.parse()?;
    let def: String =
        sqlx::query_scalar("SELECT definition_id FROM quant_active WHERE singleton=1")
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
    let params: String = sqlx::query_scalar("SELECT parameters FROM quant_definitions WHERE id=?")
        .bind(&def)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    let p: quant::Parameters = serde_json::from_str(&params).map_err(|e| e.to_string())?;
    let regime_def = format!("{}:{def}", t.id());
    let rows=sqlx::query("SELECT f.close_ms,f.available_ms,f.name,CASE WHEN f.status='complete' THEN f.value END AS value,c.payload FROM quant_features f JOIN quant_active a ON a.definition_id=f.definition_id JOIN market_candles c ON c.pair_id=f.pair_id AND c.interval=f.interval AND c.open_ms=f.open_ms AND c.complete=1 WHERE f.pair_id=?1 AND f.interval=?2 AND f.close_ms IN (SELECT DISTINCT close_ms FROM quant_features WHERE pair_id=?1 AND interval=?2 AND definition_id=?3 AND close_ms<=?4 AND available_ms<=?4 ORDER BY close_ms DESC LIMIT 101) AND f.available_ms<=?4 ORDER BY f.close_ms,f.name")
      .bind(pair).bind(tf).bind(&def).bind(now_ms()).fetch_all(pool).await.map_err(|e|e.to_string())?;
    let mut frames: BTreeMap<i64, (i64, Decimal, BTreeMap<String, Decimal>)> = BTreeMap::new();
    for row in rows {
        let close: i64 = row.get("close_ms");
        let available: i64 = row.get("available_ms");
        let raw: String = row.get("payload");
        let candle: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let price: Decimal =
            serde_json::from_value(candle["close"].clone()).map_err(|e| e.to_string())?;
        let entry = frames
            .entry(close)
            .or_insert((available, price, BTreeMap::new()));
        entry.0 = entry.0.max(available);
        let value: Option<String> = row.get("value");
        if let Some(v) = value.and_then(|s| s.parse::<Decimal>().ok()) {
            let name: String = row.get("name");
            entry.2.insert(name, v);
        }
    }
    let events:Vec<(i64,String)>=sqlx::query_as("SELECT received_ms,payload FROM data_quality_events WHERE provider=? AND received_ms>=? AND received_ms<=? ORDER BY received_ms")
      .bind(pair.split(':').next().unwrap_or_default()).bind(frames.keys().next().copied().unwrap_or(0)-step.ms())
      .bind(frames.keys().next_back().copied().unwrap_or(0)).fetch_all(pool).await.map_err(|e|e.to_string())?;
    let issues: Vec<i64> = events
        .into_iter()
        .filter_map(|(time, raw)| {
            let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
            if v["reference"].is_null() || v["reference"] == pair {
                Some(time)
            } else {
                None
            }
        })
        .collect();
    let mut sig = String::new();
    let book: Option<String> =
        sqlx::query_scalar("SELECT payload FROM market_orderbooks WHERE pair_id=?")
            .bind(pair)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
    let book: Option<crate::market::domain::OrderBookSnapshot> =
        book.and_then(|s| serde_json::from_str(&s).ok());
    let first = frames.keys().next().copied().unwrap_or(0);
    let mut tracker = Tracker::new();
    let mut observations = Vec::new();
    let mut changes = Vec::new();
    let prior:Option<String>=sqlx::query_scalar("SELECT payload FROM regime_observations WHERE pair_id=? AND interval=? AND definition_id=? AND close_ms=?")
      .bind(pair).bind(tf).bind(&regime_def).bind(first-step.ms()).fetch_optional(pool).await.map_err(|e|e.to_string())?;
    if let Some(mut o) = prior.and_then(|s| serde_json::from_str::<Observation>(&s).ok()) {
        tracker.apply(&mut o, t.persistence);
    }
    let mut prev: Option<(i64, BTreeMap<String, Decimal>)> = None;
    for (close, (available, price, mut features)) in frames {
        if let Some((last, ref f)) = prev {
            if close - last == step.ms() {
                for key in ["donchian_upper", "donchian_lower", "macd"] {
                    if let Some(v) = f.get(key) {
                        features.insert(format!("prev_{key}"), *v);
                    }
                }
            } else {
                tracker = Tracker::new();
            }
        }
        let original = features.clone();
        if let Some(v) = features.get(&format!("rsi_{}", p.rsi)).copied() {
            features.insert("rsi_14".into(), v);
        }
        let mut spread = None;
        let mut depth = None;
        if let Some(b) = book.as_ref().filter(|b| {
            b.pair_id == pair
                && Some(b.provider.as_str()) == pair.split(':').next()
                && b.validate()
                && b.received_ms <= close
                && close - b.received_ms <= 3 * step.ms()
        }) {
            let bid = b.bids[0].0 .0;
            let ask = b.asks[0].0 .0;
            if let Some(mid) = ask.checked_add(bid).and_then(|v| v.checked_div(2.into())) {
                spread = (ask - bid)
                    .checked_div(mid)
                    .and_then(|v| v.checked_mul(10000.into()));
            }
            let bid_depth = b.bids.iter().try_fold(Decimal::ZERO, |a, (px, q)| {
                a.checked_add(px.0.checked_mul(q.0)?)
            });
            let ask_depth = b.asks.iter().try_fold(Decimal::ZERO, |a, (px, q)| {
                a.checked_add(px.0.checked_mul(q.0)?)
            });
            depth = bid_depth.zip(ask_depth).map(|(bid, ask)| bid.min(ask));
        }
        let required = features.contains_key(&format!("adx_{}", p.adx))
            && features.contains_key("macd")
            && features.contains_key("ewma_volatility")
            && p.ema
                .iter()
                .all(|n| features.contains_key(&format!("ema_{n}")));
        let input = Input {
            pair: pair.into(),
            timeframe: tf.into(),
            close_ms: close,
            available_ms: available,
            close: price,
            features: features.clone(),
            quality: if issues.iter().any(|x| *x > close - step.ms() && *x <= close) {
                "unreliable"
            } else if required {
                "valid"
            } else {
                "insufficient_data"
            }
            .into(),
            spread_bps: spread,
            depth_quote: depth,
        };
        if input.quality != "valid" {
            tracker = Tracker::new();
        }
        sig.push_str(&serde_json::to_string(&input).map_err(|e| e.to_string())?);
        let mut o = Observation {
            pair: pair.into(),
            timeframe: tf.into(),
            close_ms: close,
            available_ms: available,
            definition_id: regime_def.clone(),
            quality: input.quality.clone(),
            dimensions: classifier::classify(&input, t, &p.ema, p.adx),
            indicators: features,
            calculated_ms: now_ms(),
        };
        changes.extend(tracker.apply(&mut o, t.persistence));
        observations.push(o);
        prev = Some((close, original));
    }
    let hash = sig
        .bytes()
        .chain(regime_def.bytes())
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
    let signature = format!("{hash:016x}");
    let old: Option<String> = sqlx::query_scalar(
        "SELECT signature FROM regime_runs WHERE pair_id=? AND interval=? AND error IS NULL",
    )
    .bind(pair)
    .bind(tf)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    if old.as_ref() == Some(&signature) {
        return Ok(());
    }
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    for table in ["regime_observations", "regime_transitions"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE pair_id=? AND interval=? AND definition_id=? AND close_ms>=?"))
          .bind(pair).bind(tf).bind(&regime_def).bind(first).execute(&mut *tx).await.map_err(|e|e.to_string())?;
    }
    for o in observations {
        sqlx::query("INSERT INTO regime_observations VALUES(?,?,?,?,?)")
            .bind(pair)
            .bind(tf)
            .bind(o.close_ms)
            .bind(&regime_def)
            .bind(serde_json::to_string(&o).map_err(|e| e.to_string())?)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    }
    for c in changes {
        sqlx::query("INSERT INTO regime_transitions VALUES(?,?,?,?,?,?)")
            .bind(pair)
            .bind(tf)
            .bind(c.close_ms)
            .bind(&regime_def)
            .bind(&c.dimension)
            .bind(serde_json::to_string(&c).map_err(|e| e.to_string())?)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    }
    sqlx::query("INSERT INTO regime_runs VALUES(?,?,?,?,?) ON CONFLICT(pair_id,interval) DO UPDATE SET signature=excluded.signature,error=NULL,updated_ms=excluded.updated_ms")
      .bind(pair).bind(tf).bind(signature).bind(Option::<String>::None).bind(now_ms()).execute(&mut *tx).await.map_err(|e|e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())
}
