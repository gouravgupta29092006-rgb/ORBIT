use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Amount(#[serde(with = "rust_decimal::serde::str")] pub Decimal);

impl FromStr for Amount {
    type Err = rust_decimal::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Decimal::from_str_exact(s).map(Self)
    }
}
impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl Amount {
    pub fn positive(self) -> bool {
        self.0 > Decimal::ZERO
    }
    pub fn nonnegative(self) -> bool {
        self.0 >= Decimal::ZERO
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

pub const MAX_CLOCK_SKEW_MS: i64 = 300_000;

pub fn valid_source_time(source: i64, received: i64) -> bool {
    source > 0 && received > 0 && source <= received.saturating_add(MAX_CLOCK_SKEW_MS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interval {
    #[serde(rename = "1m")]
    M1,
    #[serde(rename = "5m")]
    M5,
    #[serde(rename = "15m")]
    M15,
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "4h")]
    H4,
    #[serde(rename = "1d")]
    D1,
}
impl Interval {
    pub const ALL: [Self; 6] = [Self::M1, Self::M5, Self::M15, Self::H1, Self::H4, Self::D1];
    pub fn name(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::H1 => "1h",
            Self::H4 => "4h",
            Self::D1 => "1d",
        }
    }
    pub fn bybit(self) -> &'static str {
        match self {
            Self::M1 => "1",
            Self::M5 => "5",
            Self::M15 => "15",
            Self::H1 => "60",
            Self::H4 => "240",
            Self::D1 => "D",
        }
    }
    pub fn ms(self) -> i64 {
        match self {
            Self::M1 => 60_000,
            Self::M5 => 300_000,
            Self::M15 => 900_000,
            Self::H1 => 3_600_000,
            Self::H4 => 14_400_000,
            Self::D1 => 86_400_000,
        }
    }
}
impl FromStr for Interval {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|i| i.name() == s)
            .ok_or_else(|| "invalid interval".into())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub symbol: String,
    pub name: Option<String>,
    pub network: Option<String>,
    pub asset_type: String,
    pub address: Option<String>,
    pub decimals: Option<u32>,
    pub source: String,
    pub verification: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketPair {
    pub id: String,
    pub provider: String,
    pub symbol: String,
    pub base_id: String,
    pub quote_id: String,
    pub market_type: String,
    pub status: String,
    pub price_step: Option<Amount>,
    pub quantity_step: Option<Amount>,
    pub min_quantity: Option<Amount>,
    pub min_notional: Option<Amount>,
    pub updated_ms: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketTicker {
    pub pair_id: String,
    pub last: Amount,
    pub price_unit: String,
    pub bid: Option<Amount>,
    pub ask: Option<Amount>,
    pub bid_quantity: Option<Amount>,
    pub ask_quantity: Option<Amount>,
    pub volume_24h: Option<Amount>,
    pub volume_unit: Option<String>,
    pub change_24h_fraction: Option<Amount>,
    pub high_24h: Option<Amount>,
    pub low_24h: Option<Amount>,
    pub price_usd: Option<Amount>,
    pub source_ms: Option<i64>,
    pub received_ms: i64,
    pub inserted_ms: i64,
    pub estimated: bool,
}
impl MarketTicker {
    pub fn validate(&self) -> bool {
        self.last.positive()
            && self.received_ms > 0
            && [
                self.bid,
                self.ask,
                self.high_24h,
                self.low_24h,
                self.price_usd,
            ]
            .into_iter()
            .flatten()
            .all(Amount::positive)
            && [self.bid_quantity, self.ask_quantity, self.volume_24h]
                .into_iter()
                .flatten()
                .all(Amount::nonnegative)
            && !self.bid.zip(self.ask).is_some_and(|(bid, ask)| bid > ask)
            && !self
                .low_24h
                .zip(self.high_24h)
                .is_some_and(|(low, high)| low > high)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketCandle {
    pub pair_id: String,
    pub provider: String,
    pub interval: Interval,
    pub open_ms: i64,
    pub close_ms: i64,
    pub open: Amount,
    pub high: Amount,
    pub low: Amount,
    pub close: Amount,
    pub volume: Amount,
    pub quote_volume: Option<Amount>,
    pub trade_count: Option<u64>,
    pub complete: bool,
    pub source_ms: Option<i64>,
    pub received_ms: i64,
    pub inserted_ms: i64,
}
impl MarketCandle {
    pub fn same_values(&self, other: &Self) -> bool {
        self.open == other.open
            && self.high == other.high
            && self.low == other.low
            && self.close == other.close
            && self.volume == other.volume
            && self.quote_volume == other.quote_volume
            && self.trade_count == other.trade_count
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.open_ms <= 0
            || self.open_ms % self.interval.ms() != 0
            || self.open_ms.checked_add(self.interval.ms()) != Some(self.close_ms)
            || self.received_ms <= 0
            || self.source_ms.is_none_or(|s| {
                !valid_source_time(s, self.received_ms)
                    || self.received_ms.saturating_sub(s) > MAX_CLOCK_SKEW_MS
                    || s < self.open_ms
                    || self.complete != (self.close_ms <= s)
            })
        {
            return Err("invalid_candle_time");
        }
        if ![self.open, self.high, self.low, self.close]
            .into_iter()
            .all(Amount::positive)
            || !self.volume.nonnegative()
            || self.quote_volume.is_some_and(|v| !v.nonnegative())
            || self.low > self.open
            || self.low > self.close
            || self.high < self.open
            || self.high < self.close
            || self.low > self.high
        {
            return Err("invalid_ohlc");
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketTrade {
    pub pair_id: String,
    pub provider: String,
    pub trade_id: String,
    pub price: Amount,
    pub quantity: Amount,
    pub source_ms: i64,
    pub received_ms: i64,
    pub side: Option<String>,
}
impl MarketTrade {
    pub fn validate(&self) -> bool {
        !self.trade_id.is_empty()
            && self.trade_id.len() <= 128
            && self
                .trade_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            && self.price.positive()
            && self.quantity.nonnegative()
            && valid_source_time(self.source_ms, self.received_ms)
            && self
                .pair_id
                .strip_prefix(&self.provider)
                .is_some_and(|s| s.starts_with(':') && s.len() > 1)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OrderBookSnapshot {
    pub pair_id: String,
    pub provider: String,
    pub source_ms: Option<i64>,
    pub received_ms: i64,
    pub sequence: Option<String>,
    pub bids: Vec<(Amount, Amount)>,
    pub asks: Vec<(Amount, Amount)>,
}
impl OrderBookSnapshot {
    pub fn validate(&self) -> bool {
        let valid_side = |levels: &[(Amount, Amount)]| {
            !levels.is_empty() && levels.iter().all(|(p, q)| p.positive() && q.nonnegative())
        };
        valid_side(&self.bids)
            && valid_side(&self.asks)
            && self.bids.windows(2).all(|w| w[0].0 > w[1].0)
            && self.asks.windows(2).all(|w| w[0].0 < w[1].0)
            && self.bids[0].0 < self.asks[0].0
            && self.received_ms > 0
            && self
                .source_ms
                .is_none_or(|s| valid_source_time(s, self.received_ms))
            && self
                .pair_id
                .strip_prefix(&self.provider)
                .is_some_and(|s| s.starts_with(':') && s.len() > 1)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DexPool {
    pub pair_id: String,
    pub network: String,
    pub address: String,
    pub protocol: String,
    pub base_id: String,
    pub quote_id: String,
    pub liquidity_usd: Option<Amount>,
    pub volume_usd_24h: Option<Amount>,
    pub source_ms: Option<i64>,
    pub received_ms: i64,
    pub metadata_status: String,
    pub provenance: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderHealth {
    pub provider: String,
    pub status: String,
    pub last_success_ms: Option<i64>,
    pub last_error: Option<String>,
    pub consecutive_failures: u32,
    pub reconnect_attempts: u32,
    pub rate_limit: Option<String>,
    pub capabilities: Vec<String>,
    pub updated_ms: i64,
    pub stale: bool,
    pub stale_after_ms: i64,
    #[serde(default)]
    pub network_status: String,
    #[serde(default)]
    pub ingestion_status: String,
    #[serde(default)]
    pub quality_status: String,
    #[serde(default)]
    pub freshness_status: String,
    #[serde(default)]
    pub last_observation_ms: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QualityEvent {
    pub provider: String,
    pub code: String,
    pub reference: Option<String>,
    pub received_ms: i64,
}
