use super::{
    domain::*,
    providers::{DexScreener, DexSource, SpotAdapter},
    repository::{self, Batch},
};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    time::Duration,
};
use tokio::{sync::watch, task::JoinHandle, time::sleep};

pub struct MarketConfig {
    pub providers: BTreeSet<String>,
    pub poll_seconds: u64,
    pub backfill: usize,
    pub retention_days: i64,
    pub symbols: Vec<String>,
    pub tokens: Vec<String>,
    pub intervals: Vec<Interval>,
    pub binance: String,
    pub bybit: String,
    pub dex: String,
}
impl MarketConfig {
    pub fn from_env() -> Result<Self, String> {
        let csv = |key: &str, default: &str| -> Vec<String> {
            env::var(key)
                .unwrap_or_else(|_| default.into())
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let number = |key: &str, default: u64, min: u64, max: u64| -> Result<u64, String> {
            let n = env::var(key)
                .unwrap_or_else(|_| default.to_string())
                .parse::<u64>()
                .map_err(|_| format!("invalid {key}"))?;
            if !(min..=max).contains(&n) {
                return Err(format!("invalid {key}"));
            }
            Ok(n)
        };
        let providers: BTreeSet<_> = csv("ORBIT_MARKET_PROVIDERS", "binance,bybit,solana")
            .into_iter()
            .collect();
        if providers
            .iter()
            .any(|s| !matches!(s.as_str(), "binance" | "bybit" | "solana"))
        {
            return Err("invalid provider".into());
        }
        let symbols = csv("ORBIT_MARKET_SYMBOLS", "BTCUSDT,ETHUSDT");
        if symbols.is_empty()
            || symbols.len() > 10
            || symbols.iter().any(|s| {
                s.len() > 32
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            })
        {
            return Err("invalid market symbols".into());
        }
        let tokens = csv(
            "ORBIT_SOLANA_TOKENS",
            "So11111111111111111111111111111111111111112",
        );
        if tokens.len() > 10 {
            return Err("too many Solana tokens".into());
        }
        let mut intervals = Vec::new();
        for value in csv("ORBIT_MARKET_INTERVALS", "1m,5m,15m,1h,4h,1d") {
            let interval = value.parse::<Interval>()?;
            if !intervals.contains(&interval) {
                intervals.push(interval);
            }
        }
        if intervals.is_empty() {
            return Err("no candle intervals".into());
        }
        if env::var("ORBIT_DEX_SOURCE").unwrap_or_else(|_| "dexscreener".into()) != "dexscreener" {
            return Err("unsupported Solana data source".into());
        }
        Ok(Self {
            providers,
            poll_seconds: number("ORBIT_MARKET_POLL_SECONDS", 60, 30, 3600)?,
            backfill: number("ORBIT_MARKET_BACKFILL", 500, 2, 5000)? as usize,
            retention_days: number("ORBIT_MARKET_RETENTION_DAYS", 90, 1, 3650)? as i64,
            symbols,
            tokens,
            intervals,
            binance: env::var("ORBIT_BINANCE_URL")
                .unwrap_or_else(|_| "https://data-api.binance.vision".into()),
            bybit: env::var("ORBIT_BYBIT_URL").unwrap_or_else(|_| "https://api.bybit.com".into()),
            dex: env::var("ORBIT_DEX_URL").unwrap_or_else(|_| "https://api.dexscreener.com".into()),
        })
    }
}
enum Adapter {
    Spot(SpotAdapter),
    Dex(DexScreener),
}
impl Adapter {
    fn network_status(&self) -> &'static str {
        match self {
            Self::Spot(s) => s.network_status(),
            Self::Dex(d) => d.network_status(),
        }
    }
    async fn collect(&mut self, initial: bool) -> Result<Batch, String> {
        match self {
            Self::Spot(s) => s.collect(initial).await,
            Self::Dex(d) => d.collect().await,
        }
    }
}
fn quality(batch: &mut Batch, provider: &str, stale_ms: i64) {
    let now = now_ms();
    batch.tickers.retain(|t| {
        let invalid = !t.validate()
            || !t
                .pair_id
                .strip_prefix(provider)
                .is_some_and(|s| s.starts_with(':') && s.len() > 1)
            || !t
                .source_ms
                .is_none_or(|s| valid_source_time(s, t.received_ms))
            || t.source_ms
                .is_some_and(|s| s > now + 300_000 || now - s > stale_ms);
        if invalid {
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "invalid_stale_or_future_ticker".into(),
                reference: Some(t.pair_id.clone()),
                received_ms: now,
            });
        }
        !invalid
    });
    if provider == "solana" && !batch.pools.is_empty() && batch.tickers.is_empty() {
        batch.quality.push(QualityEvent {
            provider: provider.into(),
            code: "missing_estimated_tickers".into(),
            reference: None,
            received_ms: now,
        });
    }
    batch.books.retain(|b| {
        let valid = b.validate()
            && b.provider == provider
            && b.source_ms
                .is_none_or(|s| now.saturating_sub(s) <= stale_ms);
        if !valid {
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "invalid_or_stale_book".into(),
                reference: Some(b.pair_id.clone()),
                received_ms: now,
            });
        }
        valid
    });
    batch.trades.retain(|t| {
        let valid = t.validate() && t.provider == provider;
        if !valid {
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "invalid_trade".into(),
                reference: Some(t.pair_id.clone()),
                received_ms: now,
            });
        }
        valid
    });
    batch.candles.retain(|c| {
        let valid = c.provider == provider && c.validate().is_ok();
        if !valid {
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "invalid_candle".into(),
                reference: Some(c.pair_id.clone()),
                received_ms: now,
            });
        }
        valid
    });
    let mut times: BTreeMap<(String, String), BTreeSet<i64>> = BTreeMap::new();
    for c in &batch.candles {
        let opens = times
            .entry((c.pair_id.clone(), c.interval.name().into()))
            .or_default();
        if !opens.insert(c.open_ms) {
            batch.quality.push(QualityEvent {
                provider: provider.into(),
                code: "duplicate_candle".into(),
                reference: Some(c.pair_id.clone()),
                received_ms: now,
            });
        }
    }
    for ((pair, interval), opens) in times {
        let Ok(interval) = interval.parse::<Interval>() else {
            continue;
        };
        let mut previous = None;
        for open in opens {
            if previous.is_some_and(|p| open - p > interval.ms()) {
                batch.quality.push(QualityEvent {
                    provider: provider.into(),
                    code: "missing_interval".into(),
                    reference: Some(pair.clone()),
                    received_ms: now,
                });
            }
            previous = Some(open);
        }
    }
}

pub async fn start(
    pool: SqlitePool,
    cfg: MarketConfig,
    shutdown: watch::Receiver<bool>,
) -> Result<Vec<JoinHandle<()>>, String> {
    let mut tasks = Vec::new();
    // Validate all enabled adapters before spawning any task.
    let mut adapters = Vec::new();
    for id in ["binance", "bybit", "solana"] {
        let adapter = if !cfg.providers.contains(id) {
            None
        } else {
            Some(match id {
                "binance" => Adapter::Spot(SpotAdapter::new(
                    "binance",
                    &cfg.binance,
                    cfg.symbols.clone(),
                    cfg.backfill,
                    cfg.intervals.clone(),
                )?),
                "bybit" => Adapter::Spot(SpotAdapter::new(
                    "bybit",
                    &cfg.bybit,
                    cfg.symbols.clone(),
                    cfg.backfill,
                    cfg.intervals.clone(),
                )?),
                _ => Adapter::Dex(DexScreener::new(&cfg.dex, cfg.tokens.clone())?),
            })
        };
        repository::register(&pool, id)
            .await
            .map_err(|_| "provider registration failed")?;
        let capabilities = if id == "solana" {
            vec!["pools", "estimated_tickers"]
        } else {
            vec!["instruments", "tickers", "candles", "orderbooks", "trades"]
        };
        let health = ProviderHealth {
            provider: id.into(),
            status: if adapter.is_some() {
                "starting"
            } else {
                "disabled"
            }
            .into(),
            last_success_ms: None,
            last_error: None,
            consecutive_failures: 0,
            reconnect_attempts: 0,
            rate_limit: None,
            capabilities: capabilities.into_iter().map(str::to_owned).collect(),
            updated_ms: now_ms(),
            stale: true,
            stale_after_ms: (cfg.poll_seconds as i64) * 3000,
            network_status: "unknown".into(),
            ingestion_status: if adapter.is_some() {
                "starting"
            } else {
                "disabled"
            }
            .into(),
            quality_status: "unknown".into(),
            freshness_status: "unknown".into(),
            last_observation_ms: None,
        };
        repository::health(&pool, &health)
            .await
            .map_err(|_| "health initialization failed")?;
        if let Some(adapter) = adapter {
            adapters.push((id, adapter, health));
        }
    }
    for (id, mut adapter, mut health) in adapters {
        let pool = pool.clone();
        let mut stop = shutdown.clone();
        let period = cfg.poll_seconds;
        let retention = cfg.retention_days;
        tasks.push(tokio::spawn(async move {
            let mut initial = true;
            loop {
                if *stop.borrow() {
                    break;
                }
                let result = tokio::select! {
                    _=stop.changed()=>break,
                    result=adapter.collect(initial)=>result,
                };
                health.network_status = adapter.network_status().into();
                let result = match result {
                    Ok(mut batch) => {
                        quality(&mut batch, id, (period as i64) * 3000);
                        let operational_only = !batch.quality.is_empty()
                            && batch.quality.iter().all(|q| {
                                q.code == "candle_fetch_failed"
                                    || q.code.starts_with("observations_connection_")
                                    || q.code.starts_with("observations_http_")
                                    || q.code.starts_with("observations_rate_limited")
                            });
                        let original_events = batch.quality.len();
                        let observed = batch
                            .tickers
                            .iter()
                            .map(|t| t.source_ms.unwrap_or(t.received_ms))
                            .min();
                        repository::persist(&pool, batch, retention)
                            .await
                            .map_err(|_| "database_write".to_owned())
                            .and_then(|quality_count| {
                                if let Some(observed) = observed {
                                    let quality_status =
                                        if operational_only && quality_count == original_events {
                                            "unknown"
                                        } else if quality_count > 0 {
                                            "degraded"
                                        } else {
                                            "valid"
                                        };
                                    Ok((quality_count > 0, observed, quality_status))
                                } else {
                                    Err("no_fresh_observations".into())
                                }
                            })
                    }
                    Err(e) => Err(e),
                };
                health.updated_ms = now_ms();
                let delay = match result {
                    Ok((partial, observed, quality_status)) => {
                        initial = false;
                        health.status = if partial { "partial" } else { "connected" }.into();
                        health.ingestion_status =
                            if partial { "partial" } else { "success" }.into();
                        health.quality_status = quality_status.into();
                        health.last_observation_ms = Some(observed);
                        health.freshness_status =
                            if now_ms().saturating_sub(observed) > health.stale_after_ms {
                                "stale"
                            } else {
                                "fresh"
                            }
                            .into();
                        if !partial {
                            health.last_success_ms = Some(now_ms());
                        }
                        health.last_error = if partial {
                            Some("partial_data".into())
                        } else {
                            None
                        };
                        health.rate_limit = None;
                        health.consecutive_failures = 0;
                        health.stale = false;
                        period
                    }
                    Err(error) => {
                        initial = true;
                        health.ingestion_status = "failed".into();
                        health.quality_status = if error == "no_fresh_observations"
                            || error.starts_with("invalid_")
                            || error == "symbol_mismatch"
                            || error == "wrong_category"
                        {
                            "degraded"
                        } else {
                            "unknown"
                        }
                        .into();
                        health.freshness_status = match health.last_observation_ms {
                            Some(t) if now_ms().saturating_sub(t) <= health.stale_after_ms => {
                                "fresh"
                            }
                            Some(_) => "stale",
                            None => "unknown",
                        }
                        .into();
                        health.consecutive_failures = health.consecutive_failures.saturating_add(1);
                        health.reconnect_attempts = health.reconnect_attempts.saturating_add(1);
                        health.status = "degraded".into();
                        health.stale = true;
                        health.rate_limit = error.strip_prefix("rate_limited:").map(str::to_owned);
                        health.last_error = Some(error.clone());
                        tracing::warn!(provider=id, code=%error, "market provider cycle failed");
                        let retry = health
                            .rate_limit
                            .as_deref()
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0)
                            .min(3600);
                        period
                            .max(retry)
                            .max((5u64 << health.consecutive_failures.min(6)).min(300))
                            + (now_ms() as u64 % 3)
                    }
                };
                if repository::health(&pool, &health).await.is_err() {
                    tracing::error!(provider = id, "health persistence failed");
                }
                tokio::select! { _=stop.changed()=>break, _=sleep(Duration::from_secs(delay))=>{} }
            }
        }));
    }
    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solana_without_price_is_not_a_healthy_observation() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/solana-pools.json")).unwrap();
        let mut batch = super::super::providers::parse_dex(&fixture[0], now_ms()).unwrap();
        batch.tickers.clear();
        quality(&mut batch, "solana", 60_000);
        assert!(batch
            .quality
            .iter()
            .any(|q| q.code == "missing_estimated_tickers"));
    }

    #[test]
    fn quality_flags_stale_tickers_and_candle_gaps() {
        let now = now_ms();
        let price: Amount = "10".parse().unwrap();
        let ticker = MarketTicker {
            pair_id: "binance:BTCUSDT".into(),
            last: price,
            price_unit: "USDT".into(),
            bid: None,
            ask: None,
            bid_quantity: None,
            ask_quantity: None,
            volume_24h: None,
            volume_unit: None,
            change_24h_fraction: None,
            high_24h: None,
            low_24h: None,
            price_usd: None,
            source_ms: Some(now - 100_000),
            received_ms: now,
            inserted_ms: now,
            estimated: false,
        };
        let candle = MarketCandle {
            pair_id: ticker.pair_id.clone(),
            provider: "binance".into(),
            interval: Interval::M1,
            open_ms: 60_000,
            close_ms: 120_000,
            open: price,
            high: price,
            low: price,
            close: price,
            volume: price,
            quote_volume: None,
            trade_count: None,
            complete: true,
            source_ms: Some(now),
            received_ms: now,
            inserted_ms: now,
        };
        let mut later = candle.clone();
        later.open_ms += 120_000;
        later.close_ms += 120_000;
        let mut batch = Batch {
            tickers: vec![ticker],
            candles: vec![candle.clone(), candle, later],
            ..Default::default()
        };
        quality(&mut batch, "binance", 60_000);
        assert!(batch.tickers.is_empty());
        for code in [
            "invalid_stale_or_future_ticker",
            "duplicate_candle",
            "missing_interval",
        ] {
            assert!(batch.quality.iter().any(|event| event.code == code));
        }
    }
}
