use super::{domain::*, repository::Batch};
use reqwest::{Client, StatusCode, Url};
use rust_decimal::Decimal;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::time::sleep;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
pub struct Http {
    client: Client,
    base: Url,
    network: Arc<AtomicU8>,
}
impl Http {
    pub fn new(base: &str) -> Result<Self> {
        let base = Url::parse(base).map_err(|_| "invalid_endpoint")?;
        if (base.scheme() != "https"
            && !(base.scheme() == "http"
                && matches!(base.host_str(), Some("127.0.0.1" | "localhost"))))
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.path() != "/"
        {
            return Err("invalid_endpoint".into());
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "http_client")?;
        Ok(Self {
            client,
            base,
            network: Arc::new(AtomicU8::new(0)),
        })
    }
    fn network_status(&self) -> &'static str {
        match self.network.load(Ordering::Relaxed) {
            1 => "reachable",
            2 => "unreachable",
            _ => "unknown",
        }
    }
    async fn get(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        let mut url = self.base.join(path).map_err(|_| "invalid_path")?;
        url.query_pairs_mut().extend_pairs(params.iter().copied());
        for attempt in 0..3 {
            // Pacing also applies to backfill requests.
            sleep(Duration::from_millis(160)).await;
            let timeout = if path == "/api/v3/exchangeInfo" {
                Duration::from_secs(60)
            } else {
                Duration::from_secs(12)
            };
            let response = self.client.get(url.clone()).timeout(timeout).send().await;
            let mut response = match response {
                Ok(r) => {
                    self.network.store(1, Ordering::Relaxed);
                    r
                }
                Err(_) if attempt < 2 => {
                    self.network.store(2, Ordering::Relaxed);
                    backoff(attempt).await;
                    continue;
                }
                Err(_) => {
                    self.network.store(2, Ordering::Relaxed);
                    return Err("connection_timeout_or_error".into());
                }
            };
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS || status.as_u16() == 418 {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(30);
                // Return to the coordinator for long bans instead of blocking shutdown.
                if wait > 30 || status.as_u16() == 418 || attempt == 2 {
                    return Err(format!("rate_limited:{wait}"));
                }
                sleep(Duration::from_secs(wait.max(1))).await;
                continue;
            }
            if status.is_server_error() && attempt < 2 {
                backoff(attempt).await;
                continue;
            }
            if !status.is_success() {
                return Err(format!("http_{}", status.as_u16()));
            }
            const MAX: usize = 48 * 1024 * 1024;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| {
                if e.is_timeout() {
                    "response_timeout"
                } else {
                    "response_read"
                }
            })? {
                if bytes.len().saturating_add(chunk.len()) > MAX {
                    return Err("response_too_large".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            return serde_json::from_slice(&bytes).map_err(|_| "invalid_json".into());
        }
        Err("retry_exhausted".into())
    }
}
async fn backoff(attempt: u32) {
    sleep(Duration::from_millis(
        500 * (1 << attempt) + (now_ms() as u64 % 251),
    ))
    .await;
}
fn text(v: &Value) -> Result<String> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 160)
        .map(str::to_owned)
        .ok_or_else(|| "missing_text".into())
}
fn integer(v: &Value) -> Result<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|v| *v > 0)
        .ok_or_else(|| "invalid_timestamp".into())
}
fn amount(v: &Value) -> Result<Amount> {
    let s = v
        .as_str()
        .map(str::to_owned)
        .or_else(|| v.as_number().map(ToString::to_string))
        .ok_or("missing_decimal")?;
    Amount::from_str(&s).map_err(|_| "invalid_decimal".into())
}
fn optional(v: &Value) -> Result<Option<Amount>> {
    if v.is_null() || v.as_str() == Some("") {
        Ok(None)
    } else {
        amount(v).map(Some)
    }
}
fn positive(v: &Value) -> Result<Amount> {
    let a = amount(v)?;
    if a.positive() {
        Ok(a)
    } else {
        Err("nonpositive_price".into())
    }
}
fn array(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| "expected_array".into())
}
fn bybit_result(v: &Value) -> Result<&Value> {
    if v["retCode"].as_i64() != Some(0) {
        return Err("bybit_error".into());
    }
    v.get("result").ok_or_else(|| "missing_result".into())
}
fn asset(provider: &str, symbol: &str, time: i64) -> Asset {
    Asset {
        id: format!("{provider}:{symbol}"),
        symbol: symbol.into(),
        name: None,
        network: None,
        asset_type: "exchange_asset".into(),
        address: None,
        decimals: None,
        source: provider.into(),
        verification: "exchange_listed".into(),
        created_ms: time,
        updated_ms: time,
    }
}
fn pair(provider: &str, symbol: String, base: &str, quote: &str, time: i64) -> MarketPair {
    MarketPair {
        id: format!("{provider}:{symbol}"),
        provider: provider.into(),
        symbol,
        base_id: format!("{provider}:{base}"),
        quote_id: format!("{provider}:{quote}"),
        market_type: "spot".into(),
        status: "unknown".into(),
        price_step: None,
        quantity_step: None,
        min_quantity: None,
        min_notional: None,
        updated_ms: time,
    }
}
pub fn parse_instrument(
    provider: &str,
    v: &Value,
    time: i64,
) -> Result<(Asset, Asset, MarketPair)> {
    let symbol = text(&v["symbol"])?;
    let (base, quote, status, price, quantity, min, notional) = if provider == "binance" {
        let filters = array(&v["filters"])?;
        let filter = |name: &str, field: &str| -> Result<Option<Amount>> {
            filters
                .iter()
                .find(|f| f["filterType"] == name)
                .map(|f| optional(&f[field]))
                .transpose()
                .map(Option::flatten)
        };
        (
            text(&v["baseAsset"])?,
            text(&v["quoteAsset"])?,
            if v["status"] == "TRADING" && v["isSpotTradingAllowed"] != false {
                "trading"
            } else {
                "not_trading"
            },
            filter("PRICE_FILTER", "tickSize")?,
            filter("LOT_SIZE", "stepSize")?,
            filter("LOT_SIZE", "minQty")?,
            filter("MIN_NOTIONAL", "minNotional")?,
        )
    } else {
        (
            text(&v["baseCoin"])?,
            text(&v["quoteCoin"])?,
            if v["status"] == "Trading" {
                "trading"
            } else {
                "not_trading"
            },
            optional(&v["priceFilter"]["tickSize"])?,
            optional(&v["lotSizeFilter"]["basePrecision"])?,
            optional(&v["lotSizeFilter"]["minOrderQty"])?,
            optional(&v["lotSizeFilter"]["minOrderAmt"])?,
        )
    };
    let mut p = pair(provider, symbol, &base, &quote, time);
    p.status = status.into();
    p.price_step = price;
    p.quantity_step = quantity;
    p.min_quantity = min;
    p.min_notional = notional;
    Ok((
        asset(provider, &base, time),
        asset(provider, &quote, time),
        p,
    ))
}
pub fn parse_candle(
    provider: &str,
    pair_id: &str,
    interval: Interval,
    v: &Value,
    source: i64,
    received: i64,
) -> Result<MarketCandle> {
    let row = array(v)?;
    if row.len() < 7 {
        return Err("short_candle".into());
    }
    let open_ms = integer(&row[0])?;
    let close_ms = open_ms
        .checked_add(interval.ms())
        .ok_or("timestamp_overflow")?;
    if provider == "binance" && integer(&row[6])?.checked_add(1) != Some(close_ms) {
        return Err("candle_boundary".into());
    }
    let candle = MarketCandle {
        pair_id: pair_id.into(),
        provider: provider.into(),
        interval,
        open_ms,
        close_ms,
        open: amount(&row[1])?,
        high: amount(&row[2])?,
        low: amount(&row[3])?,
        close: amount(&row[4])?,
        volume: amount(&row[5])?,
        quote_volume: optional(&row[if provider == "binance" { 7 } else { 6 }])?,
        trade_count: if provider == "binance" {
            row.get(8).and_then(Value::as_u64)
        } else {
            None
        },
        complete: close_ms <= source,
        source_ms: Some(source),
        received_ms: received,
        inserted_ms: received,
    };
    candle.validate().map_err(str::to_owned)?;
    Ok(candle)
}

pub struct SpotAdapter {
    pub id: &'static str,
    http: Http,
    symbols: Vec<String>,
    backfill: usize,
    intervals: Vec<Interval>,
    pairs: BTreeMap<String, MarketPair>,
    metadata_ms: i64,
}
impl SpotAdapter {
    pub fn network_status(&self) -> &'static str {
        self.http.network_status()
    }
    pub fn new(
        id: &'static str,
        url: &str,
        symbols: Vec<String>,
        backfill: usize,
        intervals: Vec<Interval>,
    ) -> Result<Self> {
        Ok(Self {
            id,
            http: Http::new(url)?,
            symbols,
            backfill,
            intervals,
            pairs: BTreeMap::new(),
            metadata_ms: 0,
        })
    }
    async fn bybit_instruments(&self) -> Result<Value> {
        let mut cursor: Option<String> = None;
        let mut cursors = BTreeSet::new();
        let mut rows = Vec::new();
        for _ in 0..1000 {
            let mut params = vec![("category", "spot")];
            if let Some(ref c) = cursor {
                params.push(("cursor", c.as_str()));
            }
            let raw = self
                .http
                .get("/v5/market/instruments-info", &params)
                .await?;
            let result = bybit_result(&raw)?;
            if result["category"] != "spot" {
                return Err("wrong_category".into());
            }
            let page = array(&result["list"])?;
            if rows.len().saturating_add(page.len()) > 100_000 {
                return Err("instrument_limit".into());
            }
            rows.extend(page.iter().cloned());
            match result.get("nextPageCursor") {
                None | Some(Value::Null) => return Ok(Value::Array(rows)),
                Some(Value::String(s)) if s.is_empty() => return Ok(Value::Array(rows)),
                Some(Value::String(s)) if s.len() <= 2048 && cursors.insert(s.clone()) => {
                    cursor = Some(s.clone())
                }
                _ => return Err("invalid_instrument_cursor".into()),
            }
        }
        Err("instrument_page_limit".into())
    }
    async fn refresh(&mut self, batch: &mut Batch) -> Result<()> {
        let raw = if self.id == "binance" {
            let mut v = self
                .http
                .get("/api/v3/exchangeInfo", &[("permissions", "SPOT")])
                .await?;
            v["symbols"].take()
        } else {
            self.bybit_instruments().await?
        };
        let time = now_ms();
        let mut pairs = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for v in array(&raw)? {
            match parse_instrument(self.id, v, time) {
                Ok((a, b, p)) => {
                    if !seen.insert(p.symbol.clone()) {
                        batch.quality.push(QualityEvent {
                            provider: self.id.into(),
                            code: "duplicate_instrument".into(),
                            reference: Some(p.id),
                            received_ms: time,
                        });
                        continue;
                    }
                    if self.symbols.contains(&p.symbol) {
                        pairs.insert(p.symbol.clone(), p.clone());
                    }
                    batch.assets.extend([a, b]);
                    batch.pairs.push(p);
                }
                Err(code) => batch.quality.push(QualityEvent {
                    provider: self.id.into(),
                    code,
                    reference: None,
                    received_ms: time,
                }),
            }
        }
        if pairs.is_empty() {
            return Err("no_configured_pairs".into());
        }
        self.pairs = pairs;
        self.metadata_ms = time;
        Ok(())
    }
    pub async fn collect(&mut self, initial: bool) -> Result<Batch> {
        let mut batch = Batch::default();
        // Refresh each cycle until a successful transaction has persisted metadata.
        if initial || self.metadata_ms == 0 || now_ms() - self.metadata_ms > 900_000 {
            self.refresh(&mut batch).await?;
        }
        for symbol in &self.symbols {
            let Some(p) = self.pairs.get(symbol).filter(|p| p.status == "trading") else {
                batch.quality.push(QualityEvent {
                    provider: self.id.into(),
                    code: "configured_pair_unavailable".into(),
                    reference: Some(format!("{}:{symbol}", self.id)),
                    received_ms: now_ms(),
                });
                continue;
            };
            let id = &p.id;
            let ticker = if self.id == "binance" {
                let v = self
                    .http
                    .get("/api/v3/ticker/24hr", &[("symbol", symbol)])
                    .await?;
                if v["symbol"] != symbol.as_str() {
                    return Err("symbol_mismatch".into());
                }
                let percent = amount(&v["priceChangePercent"])?;
                MarketTicker {
                    pair_id: id.clone(),
                    last: positive(&v["lastPrice"])?,
                    price_unit: "quote".into(),
                    bid: optional(&v["bidPrice"])?,
                    ask: optional(&v["askPrice"])?,
                    bid_quantity: optional(&v["bidQty"])?,
                    ask_quantity: optional(&v["askQty"])?,
                    volume_24h: optional(&v["volume"])?,
                    volume_unit: Some("base".into()),
                    change_24h_fraction: Some(Amount(percent.0 / Decimal::from(100))),
                    high_24h: optional(&v["highPrice"])?,
                    low_24h: optional(&v["lowPrice"])?,
                    price_usd: None,
                    source_ms: Some(integer(&v["closeTime"])?),
                    received_ms: now_ms(),
                    inserted_ms: now_ms(),
                    estimated: false,
                }
            } else {
                let raw = self
                    .http
                    .get(
                        "/v5/market/tickers",
                        &[("category", "spot"), ("symbol", symbol)],
                    )
                    .await?;
                let result = bybit_result(&raw)?;
                if result["category"] != "spot" {
                    return Err("wrong_category".into());
                }
                let v = array(&result["list"])?.first().ok_or("missing_ticker")?;
                if v["symbol"] != symbol.as_str() {
                    return Err("symbol_mismatch".into());
                }
                MarketTicker {
                    pair_id: id.clone(),
                    last: positive(&v["lastPrice"])?,
                    price_unit: "quote".into(),
                    bid: optional(&v["bid1Price"])?,
                    ask: optional(&v["ask1Price"])?,
                    bid_quantity: optional(&v["bid1Size"])?,
                    ask_quantity: optional(&v["ask1Size"])?,
                    volume_24h: optional(&v["volume24h"])?,
                    volume_unit: Some("base".into()),
                    change_24h_fraction: optional(&v["price24hPcnt"])?,
                    high_24h: optional(&v["highPrice24h"])?,
                    low_24h: optional(&v["lowPrice24h"])?,
                    price_usd: None,
                    source_ms: Some(integer(&raw["time"])?),
                    received_ms: now_ms(),
                    inserted_ms: now_ms(),
                    estimated: false,
                }
            };
            if ticker
                .source_ms
                .is_some_and(|s| s > ticker.received_ms + 300_000)
            {
                return Err("future_timestamp".into());
            }
            batch.tickers.push(ticker);
            for &interval in &self.intervals {
                let before = batch.candles.len();
                // Capture server time before requesting candles so a candle cannot
                // become complete merely because the request crossed a boundary.
                let source = if self.id == "binance" {
                    integer(&self.http.get("/api/v3/time", &[]).await?["serverTime"])?
                } else {
                    0
                };
                let mut remaining = if initial { self.backfill } else { 2 };
                let mut end: Option<i64> = None;
                while remaining > 0 {
                    let limit = remaining.min(1000).to_string();
                    let end_string = end.map(|n| n.to_string());
                    let mut params = vec![
                        ("symbol", symbol.as_str()),
                        (
                            "interval",
                            if self.id == "binance" {
                                interval.name()
                            } else {
                                interval.bybit()
                            },
                        ),
                        ("limit", limit.as_str()),
                    ];
                    if self.id == "bybit" {
                        params.push(("category", "spot"));
                    }
                    if let Some(ref e) = end_string {
                        params.push((
                            if self.id == "binance" {
                                "endTime"
                            } else {
                                "end"
                            },
                            e,
                        ));
                    }
                    let raw = self
                        .http
                        .get(
                            if self.id == "binance" {
                                "/api/v3/klines"
                            } else {
                                "/v5/market/kline"
                            },
                            &params,
                        )
                        .await;
                    let raw = match raw {
                        Ok(raw) => raw,
                        Err(error) if error.starts_with("rate_limited:") => return Err(error),
                        Err(_) => {
                            batch.quality.push(QualityEvent {
                                provider: self.id.into(),
                                code: "candle_fetch_failed".into(),
                                reference: Some(id.clone()),
                                received_ms: now_ms(),
                            });
                            break;
                        }
                    };
                    let snapshot = if self.id == "binance" {
                        source
                    } else {
                        integer(&raw["time"])?
                    };
                    let received = now_ms();
                    if !valid_source_time(snapshot, received)
                        || received.saturating_sub(snapshot) > MAX_CLOCK_SKEW_MS
                    {
                        batch.quality.push(QualityEvent {
                            provider: self.id.into(),
                            code: "invalid_candle_snapshot_time".into(),
                            reference: Some(id.clone()),
                            received_ms: received,
                        });
                        break;
                    }
                    let rows = if self.id == "binance" {
                        array(&raw)?
                    } else {
                        let result = bybit_result(&raw)?;
                        if result["category"] != "spot" || result["symbol"] != symbol.as_str() {
                            return Err("symbol_mismatch".into());
                        }
                        array(&result["list"])?
                    };
                    let mut oldest = None;
                    for row in rows {
                        match parse_candle(self.id, id, interval, row, snapshot, now_ms()) {
                            Ok(c) => {
                                oldest = Some(oldest.map_or(c.open_ms, |o: i64| o.min(c.open_ms)));
                                batch.candles.push(c);
                            }
                            Err(code) => batch.quality.push(QualityEvent {
                                provider: self.id.into(),
                                code,
                                reference: Some(id.clone()),
                                received_ms: now_ms(),
                            }),
                        }
                    }
                    if end.is_none() {
                        let current_open = snapshot / interval.ms() * interval.ms();
                        if oldest.is_some()
                            && !batch.candles[before..]
                                .iter()
                                .any(|c| c.open_ms >= current_open.saturating_sub(interval.ms()))
                        {
                            batch.quality.push(QualityEvent {
                                provider: self.id.into(),
                                code: "stale_candle_history".into(),
                                reference: Some(id.clone()),
                                received_ms: received,
                            });
                        }
                    }
                    remaining = remaining.saturating_sub(rows.len());
                    let Some(next) = oldest.and_then(|n| n.checked_sub(1)) else {
                        break;
                    };
                    if rows.is_empty() || end.is_some_and(|e| next >= e) {
                        break;
                    }
                    end = Some(next);
                    if rows.len() < 1000 {
                        break;
                    }
                }
                if batch.candles.len() == before {
                    batch.quality.push(QualityEvent {
                        provider: self.id.into(),
                        code: "missing_candles".into(),
                        reference: Some(id.clone()),
                        received_ms: now_ms(),
                    });
                }
            }
            match self.observations(symbol, id).await {
                Ok((book, trades)) => {
                    batch.books.push(book);
                    if trades.is_empty() {
                        batch.quality.push(QualityEvent {
                            provider: self.id.into(),
                            code: "missing_trades".into(),
                            reference: Some(id.clone()),
                            received_ms: now_ms(),
                        });
                    }
                    batch.trades.extend(trades);
                }
                Err(error) if error.starts_with("rate_limited:") => return Err(error),
                Err(error) => batch.quality.push(QualityEvent {
                    provider: self.id.into(),
                    code: format!("observations_{error}"),
                    reference: Some(id.clone()),
                    received_ms: now_ms(),
                }),
            }
        }
        Ok(batch)
    }
    async fn observations(
        &self,
        symbol: &str,
        id: &str,
    ) -> Result<(OrderBookSnapshot, Vec<MarketTrade>)> {
        let (b, t) = if self.id == "binance" {
            (
                self.http
                    .get("/api/v3/depth", &[("symbol", symbol), ("limit", "20")])
                    .await?,
                self.http
                    .get("/api/v3/trades", &[("symbol", symbol), ("limit", "20")])
                    .await?,
            )
        } else {
            (
                self.http
                    .get(
                        "/v5/market/orderbook",
                        &[("category", "spot"), ("symbol", symbol), ("limit", "20")],
                    )
                    .await?,
                self.http
                    .get(
                        "/v5/market/recent-trade",
                        &[("category", "spot"), ("symbol", symbol), ("limit", "20")],
                    )
                    .await?,
            )
        };
        let book = if self.id == "binance" {
            &b
        } else {
            bybit_result(&b)?
        };
        if self.id == "bybit" && book["s"] != symbol {
            return Err("symbol_mismatch".into());
        }
        let levels = |v: &Value| -> Result<Vec<(Amount, Amount)>> {
            array(v)?
                .iter()
                .map(|r| {
                    let r = array(r)?;
                    if r.len() < 2 {
                        return Err("invalid_level".into());
                    }
                    let q = amount(&r[1])?;
                    if !q.nonnegative() {
                        return Err("negative_quantity".into());
                    }
                    Ok((positive(&r[0])?, q))
                })
                .collect()
        };
        let snapshot = OrderBookSnapshot {
            pair_id: id.into(),
            provider: self.id.into(),
            source_ms: if self.id == "bybit" {
                Some(integer(&book["ts"])?)
            } else {
                None
            },
            received_ms: now_ms(),
            sequence: if self.id == "binance" {
                book["lastUpdateId"].as_i64().map(|v| v.to_string())
            } else {
                book["u"].as_i64().map(|v| v.to_string())
            },
            bids: levels(&book[if self.id == "binance" { "bids" } else { "b" }])?,
            asks: levels(&book[if self.id == "binance" { "asks" } else { "a" }])?,
        };
        if !snapshot.validate() {
            return Err("invalid_book".into());
        }
        let rows = if self.id == "binance" {
            array(&t)?
        } else {
            let result = bybit_result(&t)?;
            if result["category"] != "spot" {
                return Err("wrong_category".into());
            }
            array(&result["list"])?
        };
        let mut trades = Vec::new();
        for v in rows {
            let (trade_id, price, qty, time, side) = if self.id == "binance" {
                (
                    v["id"]
                        .as_i64()
                        .filter(|n| *n >= 0)
                        .ok_or("trade_id")?
                        .to_string(),
                    positive(&v["price"])?,
                    amount(&v["qty"])?,
                    integer(&v["time"])?,
                    v["isBuyerMaker"]
                        .as_bool()
                        .map(|b| if b { "sell" } else { "buy" }.to_owned()),
                )
            } else {
                if v["symbol"] != symbol {
                    return Err("symbol_mismatch".into());
                }
                (
                    text(&v["execId"])?,
                    positive(&v["price"])?,
                    amount(&v["size"])?,
                    integer(&v["time"])?,
                    v["side"].as_str().and_then(|s| match s {
                        "Buy" => Some("buy".into()),
                        "Sell" => Some("sell".into()),
                        _ => None,
                    }),
                )
            };
            if !qty.nonnegative() {
                return Err("negative_quantity".into());
            }
            let trade = MarketTrade {
                pair_id: id.into(),
                provider: self.id.into(),
                trade_id,
                price,
                quantity: qty,
                source_ms: time,
                received_ms: now_ms(),
                side,
            };
            if !trade.validate() {
                return Err("invalid_trade".into());
            }
            trades.push(trade);
        }
        Ok((snapshot, trades))
    }
}

// A replaceable source of pool observations. It makes no on-chain verification claims.
pub trait DexSource: Send + Sync {
    fn collect(&self) -> impl std::future::Future<Output = Result<Batch>> + Send;
}
pub struct DexScreener {
    http: Http,
    tokens: Vec<String>,
}
impl DexScreener {
    pub fn network_status(&self) -> &'static str {
        self.http.network_status()
    }
    pub fn new(url: &str, tokens: Vec<String>) -> Result<Self> {
        if tokens.iter().any(|s| !valid_mint(s)) {
            return Err("invalid_solana_address".into());
        }
        Ok(Self {
            http: Http::new(url)?,
            tokens,
        })
    }
}
fn valid_mint(s: &str) -> bool {
    (32..=44).contains(&s.len())
        && s.bytes()
            .all(|b| b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".contains(&b))
}
fn dex_asset(v: &Value, time: i64) -> Result<Asset> {
    let address = text(&v["address"])?;
    if !valid_mint(&address) {
        return Err("invalid_solana_address".into());
    }
    Ok(Asset {
        id: format!("solana:{address}"),
        symbol: text(&v["symbol"])?,
        name: v["name"].as_str().map(str::to_owned),
        network: Some("solana".into()),
        asset_type: "token".into(),
        address: Some(address),
        decimals: None,
        source: "dexscreener".into(),
        verification: "unverified".into(),
        created_ms: time,
        updated_ms: time,
    })
}
pub fn parse_dex(v: &Value, time: i64) -> Result<Batch> {
    if v["chainId"] != "solana" {
        return Err("wrong_chain".into());
    }
    let address = text(&v["pairAddress"])?;
    if !valid_mint(&address) {
        return Err("invalid_solana_address".into());
    }
    let base = dex_asset(&v["baseToken"], time)?;
    let quote = dex_asset(&v["quoteToken"], time)?;
    if base.id == quote.id {
        return Err("identical_assets".into());
    }
    let id = format!("solana:{address}");
    let p = MarketPair {
        id: id.clone(),
        provider: "solana".into(),
        symbol: address.clone(),
        base_id: base.id.clone(),
        quote_id: quote.id.clone(),
        market_type: "dex".into(),
        status: "observed".into(),
        price_step: None,
        quantity_step: None,
        min_quantity: None,
        min_notional: None,
        updated_ms: time,
    };
    let liquidity = optional(&v["liquidity"]["usd"])?;
    let volume = optional(&v["volume"]["h24"])?;
    if liquidity.is_some_and(|n| !n.nonnegative()) || volume.is_some_and(|n| !n.nonnegative()) {
        return Err("negative_quantity".into());
    }
    let pool = DexPool {
        pair_id: id.clone(),
        network: "solana".into(),
        address,
        protocol: text(&v["dexId"])?,
        base_id: base.id.clone(),
        quote_id: quote.id.clone(),
        liquidity_usd: liquidity,
        volume_usd_24h: volume,
        source_ms: None,
        received_ms: time,
        metadata_status: "unverified".into(),
        provenance: "dexscreener_estimate".into(),
    };
    let mut batch = Batch::default();
    batch.assets.extend([base, quote]);
    batch.pairs.push(p);
    batch.pools.push(pool);
    if let Some(price) = optional(&v["priceUsd"])? {
        if !price.positive() {
            return Err("nonpositive_price".into());
        }
        batch.tickers.push(MarketTicker {
            pair_id: id,
            last: price,
            price_unit: "USD".into(),
            bid: None,
            ask: None,
            bid_quantity: None,
            ask_quantity: None,
            volume_24h: volume,
            volume_unit: Some("USD".into()),
            change_24h_fraction: optional(&v["priceChange"]["h24"])?
                .map(|n| Amount(n.0 / Decimal::from(100))),
            high_24h: None,
            low_24h: None,
            price_usd: Some(price),
            source_ms: None,
            received_ms: time,
            inserted_ms: time,
            estimated: true,
        });
    }
    Ok(batch)
}
impl DexSource for DexScreener {
    async fn collect(&self) -> Result<Batch> {
        let mut batch = Batch::default();
        let mut seen = std::collections::BTreeSet::new();
        for token in &self.tokens {
            let raw = self
                .http
                .get(&format!("/token-pairs/v1/solana/{token}"), &[])
                .await?;
            for row in array(&raw)?.iter().take(100) {
                match parse_dex(row, now_ms()) {
                    Ok(mut b) => {
                        if !seen.insert(b.pairs[0].id.clone()) {
                            continue;
                        }
                        batch.assets.append(&mut b.assets);
                        batch.pairs.append(&mut b.pairs);
                        batch.tickers.append(&mut b.tickers);
                        batch.pools.append(&mut b.pools);
                    }
                    Err(code) => batch.quality.push(QualityEvent {
                        provider: "solana".into(),
                        code,
                        reference: None,
                        received_ms: now_ms(),
                    }),
                }
            }
        }
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::{Query, State},
        http::StatusCode,
        routing::get,
        Json, Router,
    };
    use serde_json::json;
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn bybit_pages_deduplicate_and_failed_refresh_preserves_state() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/bybit-instruments.json"))
                .unwrap();
        let first = fixture["result"]["list"][0].clone();
        let mut second = first.clone();
        second["symbol"] = json!("ETHUSDT");
        second["baseCoin"] = json!("ETH");
        let fail = Arc::new(AtomicBool::new(false));
        let state = (first, second, fail.clone());
        async fn page(
            State((first, second, fail)): State<(Value, Value, Arc<AtomicBool>)>,
            Query(params): Query<BTreeMap<String, String>>,
        ) -> (StatusCode, Json<Value>) {
            assert_eq!(params.get("category").map(String::as_str), Some("spot"));
            if let Some(cursor) = params.get("cursor") {
                assert_eq!(cursor, "next/+==");
                if fail.load(Ordering::Relaxed) {
                    return (StatusCode::BAD_REQUEST, Json(json!({})));
                }
                (
                    StatusCode::OK,
                    Json(
                        json!({"retCode":0,"result":{"category":"spot","list":[first,second],"nextPageCursor":""}}),
                    ),
                )
            } else {
                (
                    StatusCode::OK,
                    Json(
                        json!({"retCode":0,"result":{"category":"spot","list":[first],"nextPageCursor":"next/+=="}}),
                    ),
                )
            }
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new()
                    .route("/v5/market/instruments-info", get(page))
                    .with_state(state),
            )
            .await
            .unwrap();
        });
        let mut adapter = SpotAdapter::new(
            "bybit",
            &url,
            vec!["BTCUSDT".into(), "ETHUSDT".into()],
            2,
            vec![Interval::M1],
        )
        .unwrap();
        let mut batch = Batch::default();
        adapter.refresh(&mut batch).await.unwrap();
        assert_eq!(batch.pairs.len(), 2);
        assert_eq!(adapter.pairs.len(), 2);
        assert!(batch
            .quality
            .iter()
            .any(|q| q.code == "duplicate_instrument"));
        let previous_time = adapter.metadata_ms;
        fail.store(true, Ordering::Relaxed);
        let mut failed = Batch::default();
        assert!(adapter.refresh(&mut failed).await.is_err());
        assert!(failed.pairs.is_empty());
        assert_eq!(adapter.pairs.len(), 2);
        assert_eq!(adapter.metadata_ms, previous_time);
        assert_eq!(adapter.network_status(), "reachable");
        server.abort();
    }
}
