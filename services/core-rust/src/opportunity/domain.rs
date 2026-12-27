use crate::{
    market::domain::{MarketPair, OrderBookSnapshot},
    regime::domain::Observation,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub providers: Vec<String>,
    pub assets: Vec<String>,
    pub pairs: Vec<String>,
    pub batch_size: usize,
    pub max_active: usize,
    pub interval_seconds: u64,
    pub probe_quote: Decimal,
    pub fee_bps_per_side: Option<Decimal>,
    pub max_cost_bps: Decimal,
    pub min_score: u32,
    pub weights: [u32; 6],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            providers: vec!["binance".into(), "bybit".into(), "solana".into()],
            assets: vec![],
            pairs: vec![],
            batch_size: 20,
            max_active: 5000,
            interval_seconds: 30,
            probe_quote: 100.into(),
            fee_bps_per_side: None,
            max_cost_bps: 50.into(),
            min_score: 55,
            weights: [25, 15, 15, 20, 15, 10],
        }
    }
}
impl Config {
    pub fn load() -> Result<Self, String> {
        let c: Self = match std::env::var("ORBIT_OPPORTUNITY_CONFIG") {
            Ok(s) => serde_json::from_str(&s).map_err(|_| "invalid opportunity configuration")?,
            Err(_) => Self::default(),
        };
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=100).contains(&self.batch_size)
            || !(1..=5000).contains(&self.max_active)
            || !(5..=3600).contains(&self.interval_seconds)
            || self.probe_quote <= Decimal::ZERO
            || self.max_cost_bps <= Decimal::ZERO
            || self
                .fee_bps_per_side
                .is_some_and(|v| v < Decimal::ZERO || v > 1000.into())
            || self.min_score > 100
            || self.weights.iter().map(|v| u64::from(*v)).sum::<u64>() != 100
            || self.providers.is_empty()
            || self
                .providers
                .iter()
                .any(|p| !["binance", "bybit", "solana"].contains(&p.as_str()))
        {
            return Err("invalid opportunity configuration".into());
        }
        Ok(())
    }
    pub fn id(&self) -> String {
        let s = serde_json::to_string(self).expect("configuration serialization");
        let h = s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        format!("o1-{h:016x}")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Trend,
    Momentum,
    Breakout,
    MeanReversion,
    Volatility,
}
impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Self::Trend => "trend",
            Self::Momentum => "momentum",
            Self::Breakout => "breakout",
            Self::MeanReversion => "mean_reversion",
            Self::Volatility => "volatility",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Bullish,
    Bearish,
    Observational,
}
impl Direction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bullish => "bullish",
            Self::Bearish => "bearish",
            Self::Observational => "observational",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Signal {
    pub category: Category,
    pub direction: Direction,
    pub stage: String,
    pub evidence: BTreeMap<String, Decimal>,
    pub strength: u32,
    pub agreement: u32,
    pub compatible: bool,
}
#[derive(Clone, Debug)]
pub struct Context {
    pub pair: MarketPair,
    pub current: Observation,
    pub previous: Option<Observation>,
    pub higher: Vec<Observation>,
    pub price: Decimal,
    pub book: Option<OrderBookSnapshot>,
    pub healthy: bool,
    pub now: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Feasibility {
    pub book_received_ms: Option<i64>,
    pub spread_bps: Option<Decimal>,
    pub slippage_bps: Option<Decimal>,
    pub impact_bps: Option<Decimal>,
    pub fee_bps: Option<Decimal>,
    pub network_bps: Option<Decimal>,
    pub round_trip_bps: Option<Decimal>,
    pub depth_sufficient: bool,
    pub reasons: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Score {
    pub preliminary: u32,
    pub evidence_strength: u32,
    pub components: BTreeMap<String, u32>,
    pub uncertainty: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Opportunity {
    pub id: String,
    pub asset: String,
    pub pair: String,
    pub provider: String,
    pub market_type: String,
    pub provenance: String,
    pub category: Category,
    pub direction: Direction,
    pub stage: String,
    pub timeframe: String,
    pub higher_timeframes: Vec<String>,
    pub higher_sources: BTreeMap<String, (i64, i64)>,
    pub source_definition: String,
    pub discovered_ms: i64,
    pub updated_ms: i64,
    pub source_ms: i64,
    pub available_ms: i64,
    pub reference_price: Decimal,
    pub discovery_price: Decimal,
    pub indicators: BTreeMap<String, Decimal>,
    pub regime: BTreeMap<String, crate::regime::domain::Evidence>,
    pub compatible: bool,
    pub feasibility: Feasibility,
    pub volatility: Option<Decimal>,
    pub downside_proxy: Option<Decimal>,
    pub score: Score,
    pub scoring_version: String,
    pub expected_value: Option<Decimal>,
    pub status: String,
    pub reasons: Vec<String>,
}
/// Interface for a future independently validated outcome dataset.
#[derive(Clone, Debug)]
pub struct OutcomeEstimate {
    pub wins: u64,
    pub losses: u64,
    pub average_win: Decimal,
    pub average_loss: Decimal,
    pub expected_cost: Decimal,
    pub relevant: bool,
}
pub fn expected_value(e: &OutcomeEstimate, minimum: u64) -> Option<(Decimal, Decimal)> {
    let n = e.wins.checked_add(e.losses)?;
    if !e.relevant
        || minimum == 0
        || n < minimum
        || n == 0
        || e.average_win < Decimal::ZERO
        || e.average_loss < Decimal::ZERO
        || e.expected_cost < Decimal::ZERO
    {
        return None;
    }
    let pw = Decimal::from(e.wins).checked_div(Decimal::from(n))?;
    let gross = pw
        .checked_mul(e.average_win)?
        .checked_sub((Decimal::ONE - pw).checked_mul(e.average_loss)?)?;
    Some((gross, gross.checked_sub(e.expected_cost)?))
}
