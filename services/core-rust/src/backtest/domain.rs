use crate::{market::domain::Interval, opportunity::domain::Category};
use rust_decimal::Decimal as D;
use serde::{Deserialize, Serialize};

pub const VERSION: &str = "backtest-1";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Strategy {
    pub name: String,
    pub version: String,
    pub detector: Category,
    pub timeframes: Vec<String>,
    pub stop_fraction: D,
    pub take_fraction: D,
    pub trailing_fraction: Option<D>,
    pub max_hold_bars: usize,
    pub allocation_fraction: D,
    pub max_positions: usize,
    pub asset_fraction: D,
    pub correlated_fraction: D,
    pub correlation_threshold: D,
    pub reserve_fraction: D,
    pub max_drawdown: D,
    pub max_loss: D,
    pub reentry_bars: usize,
}
impl Default for Strategy {
    fn default() -> Self {
        Self {
            name: "trend".into(),
            version: "1".into(),
            detector: Category::Trend,
            timeframes: Interval::ALL.iter().map(|v| v.name().into()).collect(),
            stop_fraction: D::new(2, 2),
            take_fraction: D::new(4, 2),
            trailing_fraction: None,
            max_hold_bars: 12,
            allocation_fraction: D::new(1, 1),
            max_positions: 3,
            asset_fraction: D::new(2, 1),
            correlated_fraction: D::new(3, 1),
            correlation_threshold: D::new(8, 1),
            reserve_fraction: D::new(1, 1),
            max_drawdown: D::new(2, 1),
            max_loss: D::new(2, 1),
            reentry_bars: 1,
        }
    }
}
pub fn strategies() -> Vec<Strategy> {
    use Category::*;
    [
        ("trend", Trend),
        ("momentum", Momentum),
        ("breakout", Breakout),
        ("mean_reversion", MeanReversion),
        ("volatility", Volatility),
    ]
    .into_iter()
    .map(|(name, detector)| Strategy {
        name: name.into(),
        detector,
        ..Default::default()
    })
    .collect()
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderModel {
    Market,
    Limit,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Execution {
    pub model: OrderModel,
    pub fee_bps: D,
    pub spread_bps: D,
    pub slippage_bps: D,
    pub impact_bps: D,
    pub delay_ms: i64,
    pub limit_offset_bps: D,
    pub volume_fraction: D,
    pub publication_lag_ms: i64,
    pub min_notional: D,
    pub quantity_step: Option<D>,
}
impl Default for Execution {
    fn default() -> Self {
        Self {
            model: OrderModel::Market,
            fee_bps: 10.into(),
            spread_bps: 10.into(),
            slippage_bps: 5.into(),
            impact_bps: 5.into(),
            delay_ms: 1000,
            limit_offset_bps: 5.into(),
            volume_fraction: D::new(5, 1),
            publication_lag_ms: 5000,
            min_notional: D::ZERO,
            quantity_step: None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Criteria {
    pub min_trades: usize,
    pub min_coverage: D,
    pub max_drawdown: D,
    pub min_net_return: D,
    pub max_stress_degradation: D,
    pub min_positive_windows: usize,
}
impl Default for Criteria {
    fn default() -> Self {
        Self {
            min_trades: 30,
            min_coverage: D::ONE,
            max_drawdown: D::new(2, 1),
            min_net_return: D::ZERO,
            max_stress_degradation: D::new(5, 2),
            min_positive_windows: 2,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperimentConfig {
    pub strategy: String,
    pub pairs: Vec<String>,
    pub timeframes: Vec<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub capital: D,
    pub execution: Execution,
    pub criteria: Criteria,
    pub allow_backfill_assumption: bool,
    pub embargo_bars: usize,
    pub walk_windows: usize,
    #[serde(default)]
    pub strategy_override: Option<Strategy>,
}
impl ExperimentConfig {
    pub fn validate(&self, now: i64) -> Result<Strategy, String> {
        let baseline = strategies()
            .into_iter()
            .find(|s| s.name == self.strategy)
            .ok_or("unknown strategy")?;
        let strategy = self
            .strategy_override
            .clone()
            .unwrap_or_else(|| baseline.clone());
        if strategy.name != baseline.name
            || strategy.detector != baseline.detector
            || strategy.version.is_empty()
            || strategy.version.len() > 32
            || strategy.timeframes.is_empty()
            || strategy
                .timeframes
                .iter()
                .any(|v| v.parse::<Interval>().is_err())
            || self
                .timeframes
                .iter()
                .any(|v| !strategy.timeframes.contains(v))
            || [
                strategy.stop_fraction,
                strategy.take_fraction,
                strategy.allocation_fraction,
                strategy.asset_fraction,
                strategy.correlated_fraction,
                strategy.correlation_threshold,
                strategy.max_drawdown,
                strategy.max_loss,
            ]
            .iter()
            .any(|v| *v <= D::ZERO || *v > D::ONE)
            || strategy.reserve_fraction < D::ZERO
            || strategy.reserve_fraction >= D::ONE
            || strategy
                .trailing_fraction
                .is_some_and(|v| v <= D::ZERO || v >= D::ONE)
            || !(1..=200).contains(&strategy.max_hold_bars)
            || !(1..=20).contains(&strategy.max_positions)
            || strategy.reentry_bars > 200
        {
            return Err("invalid strategy configuration".into());
        }
        let unique =
            |v: &[String]| v.iter().collect::<std::collections::HashSet<_>>().len() == v.len();
        if self.pairs.is_empty()
            || self.timeframes.is_empty()
            || self.pairs.len() * self.timeframes.len() > 6
            || !unique(&self.pairs)
            || !unique(&self.timeframes)
            || self.pairs.iter().any(|p| {
                p.len() > 128
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b":_-.".contains(&b))
                    || !(p.starts_with("binance:") || p.starts_with("bybit:"))
            })
            || self
                .timeframes
                .iter()
                .any(|t| t.parse::<Interval>().is_err())
            || self.start_ms <= 0
            || self.end_ms <= self.start_ms
            || self.end_ms > now
            || self.capital <= D::ZERO
            || self.capital > 1_000_000_000_000u64.into()
            || !(2..=5).contains(&self.walk_windows)
            || self.embargo_bars > 200
            || self.execution.delay_ms < 0
            || self.execution.publication_lag_ms < 0
            || self.execution.delay_ms > 86_400_000
            || self.execution.publication_lag_ms > 86_400_000
            || [
                self.execution.fee_bps,
                self.execution.spread_bps,
                self.execution.slippage_bps,
                self.execution.impact_bps,
                self.execution.limit_offset_bps,
            ]
            .iter()
            .any(|v| *v < D::ZERO || *v > 1000.into())
            || self.execution.volume_fraction <= D::ZERO
            || self.execution.volume_fraction > D::ONE
            || self.execution.min_notional < D::ZERO
            || self.execution.quantity_step.is_some_and(|v| v <= D::ZERO)
            || self.criteria.min_trades == 0
            || self.criteria.min_trades > 10000
            || self.criteria.min_coverage <= D::ZERO
            || self.criteria.min_coverage > D::ONE
            || self.criteria.max_drawdown <= D::ZERO
            || self.criteria.max_drawdown > D::ONE
            || self.criteria.max_stress_degradation < D::ZERO
            || self.criteria.min_positive_windows > self.walk_windows
        {
            return Err("invalid experiment configuration".into());
        }
        for tf in &self.timeframes {
            let step = tf.parse::<Interval>()?.ms();
            if (self.end_ms - self.start_ms) / step > 1200 {
                return Err("maximum 1200 requested bars per series".into());
            }
        }
        Ok(strategy)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Coverage {
    pub pair: String,
    pub timeframe: String,
    pub expected: u64,
    pub present: u64,
    pub missing: u64,
    pub duplicates: u64,
    pub invalid: u64,
    pub incomplete: u64,
    pub late: u64,
    pub warmup: u64,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
    pub assumed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Series {
    pub pair: String,
    pub asset: String,
    pub metadata: Option<crate::market::domain::MarketPair>,
    pub timeframe: String,
    pub candles: Vec<crate::market::domain::MarketCandle>,
    pub coverage: Coverage,
}
#[derive(Clone, Debug)]
pub struct Frame {
    pub candle: crate::market::domain::MarketCandle,
    pub decision_ms: i64,
    pub regime: crate::regime::domain::Observation,
    pub previous: Option<crate::regime::domain::Observation>,
    pub higher: Vec<crate::regime::domain::Observation>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Trade {
    pub pair: String,
    pub timeframe: String,
    pub entry_ms: i64,
    pub exit_ms: i64,
    pub entry: D,
    pub exit: D,
    pub quantity: D,
    pub gross_pnl: D,
    pub net_pnl: D,
    pub fees: D,
    pub execution_cost: D,
    pub regime: String,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OrderEvent {
    pub at_ms: i64,
    pub pair: String,
    pub side: String,
    pub status: String,
    pub quantity: D,
    pub price: Option<D>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Equity {
    pub at_ms: i64,
    pub equity: D,
    pub cash: D,
    pub reserved: D,
    pub invested: D,
    pub drawdown: D,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Run {
    pub trades: Vec<Trade>,
    pub orders: Vec<OrderEvent>,
    pub equity: Vec<Equity>,
    pub metrics: serde_json::Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Window {
    pub kind: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub metrics: serde_json::Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResultSet {
    pub status: String,
    pub statistical_validation_passed: bool,
    pub reasons: Vec<String>,
    pub coverage: Vec<Coverage>,
    pub run: Run,
    pub windows: Vec<Window>,
    pub stress: serde_json::Value,
    pub sensitivity: serde_json::Value,
    pub breakdown: serde_json::Value,
}
