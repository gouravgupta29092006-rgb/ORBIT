use super::{domain::*, metrics};
use crate::{
    market::domain::MarketCandle,
    opportunity::{
        detectors,
        domain::{Context, Direction},
    },
};
use rust_decimal::{Decimal as D, MathematicalOps};
use std::collections::{BTreeMap, HashMap};
type Key = (String, String);
enum Event<'a> {
    Open(&'a MarketCandle),
    Close(&'a MarketCandle),
    Decision(&'a Frame),
}
struct Position {
    key: Key,
    asset: String,
    entry_ms: i64,
    reference: D,
    fill: D,
    qty: D,
    entry_fee: D,
    stop: D,
    take: D,
    peak: D,
    bars: usize,
    regime: String,
    exit_due: bool,
}
struct Pending {
    key: Key,
    at: i64,
    limit: Option<D>,
    bars: usize,
    regime: String,
}
struct Sim<'a> {
    cfg: &'a ExperimentConfig,
    strategy: &'a Strategy,
    stress: D,
    cash: D,
    peak: D,
    halted: bool,
    positions: Vec<Position>,
    pending: Vec<Pending>,
    marks: HashMap<Key, D>,
    volume: HashMap<Key, D>,
    assets: HashMap<String, String>,
    last_exit: HashMap<Key, i64>,
    returns: HashMap<Key, BTreeMap<i64, D>>,
    last_close: HashMap<Key, (i64, D)>,
    correlation_checked: u64,
    correlation_unavailable: u64,
    run: Run,
}
fn key(b: &MarketCandle) -> Key {
    (b.pair_id.clone(), b.interval.name().into())
}
// Pearson correlation of aligned, already-closed bar returns. At least 20
// observations are required. Missing or constant series remain undefined.
pub fn correlation(a: &BTreeMap<i64, D>, b: &BTreeMap<i64, D>) -> Option<D> {
    let pairs: Vec<_> = a
        .iter()
        .filter_map(|(t, x)| b.get(t).map(|y| (*x, *y)))
        .collect();
    if pairs.len() < 20 {
        return None;
    }
    let n = D::from(pairs.len() as u64);
    let mx = pairs.iter().map(|p| p.0).sum::<D>() / n;
    let my = pairs.iter().map(|p| p.1).sum::<D>() / n;
    let cov = pairs.iter().map(|(x, y)| (*x - mx) * (*y - my)).sum::<D>();
    let xx = pairs.iter().map(|(x, _)| (*x - mx) * (*x - mx)).sum::<D>();
    let yy = pairs.iter().map(|(_, y)| (*y - my) * (*y - my)).sum::<D>();
    cov.checked_div((xx * yy).sqrt()?)
}
impl Sim<'_> {
    fn equity(&self) -> D {
        self.cash
            + self
                .positions
                .iter()
                .map(|p| p.qty * self.marks.get(&p.key).copied().unwrap_or(p.reference))
                .sum::<D>()
    }
    fn price(&self, reference: D, buy: bool) -> D {
        let e = &self.cfg.execution;
        let cost = (e.spread_bps / D::from(2) + e.slippage_bps + e.impact_bps) * self.stress
            / D::from(10000);
        reference * (if buy { D::ONE + cost } else { D::ONE - cost })
    }
    fn fee(&self, notional: D) -> D {
        notional * self.cfg.execution.fee_bps * self.stress / D::from(10000)
    }
    fn order(&mut self, at: i64, k: &Key, side: &str, status: &str, qty: D, price: Option<D>) {
        self.run.orders.push(OrderEvent {
            at_ms: at,
            pair: k.0.clone(),
            side: side.into(),
            status: status.into(),
            quantity: qty,
            price,
        });
    }
    fn close(&mut self, i: usize, at: i64, reference: D, reason: &str) {
        let p = self.positions.remove(i);
        let fill = self.price(reference, false);
        let fee = self.fee(fill * p.qty);
        self.cash += fill * p.qty - fee;
        let gross = (reference - p.reference) * p.qty;
        let net = (fill - p.fill) * p.qty - p.entry_fee - fee;
        self.run.trades.push(Trade {
            pair: p.key.0.clone(),
            timeframe: p.key.1.clone(),
            entry_ms: p.entry_ms,
            exit_ms: at,
            entry: p.fill,
            exit: fill,
            quantity: p.qty,
            gross_pnl: gross,
            net_pnl: net,
            fees: p.entry_fee + fee,
            execution_cost: gross - (net + p.entry_fee + fee),
            regime: p.regime,
            reason: reason.into(),
        });
        self.order(at, &p.key, "sell", "filled", p.qty, Some(fill));
        self.last_exit.insert(p.key, at);
    }
    fn enter(&mut self, k: &Key, at: i64, reference: D, limit: Option<D>, volume: D, regime: &str) {
        let fill = self.price(reference, true);
        let eq = self.equity();
        let asset = self
            .assets
            .get(&k.0)
            .cloned()
            .unwrap_or_else(|| k.0.clone());
        let exposure = self
            .positions
            .iter()
            .filter(|p| p.asset == asset)
            .map(|p| p.qty * self.marks.get(&p.key).copied().unwrap_or(p.reference))
            .sum::<D>();
        let mut qty = (eq * self.strategy.allocation_fraction) / fill;
        if let Some(step) = self.cfg.execution.quantity_step {
            qty = (qty / step).floor() * step;
        }
        let cap = volume * self.cfg.execution.volume_fraction;
        if qty > cap {
            qty = cap;
            if let Some(step) = self.cfg.execution.quantity_step {
                qty = (qty / step).floor() * step;
            }
        }
        let cost = qty * fill;
        let fee = self.fee(cost);
        let mut correlated = D::ZERO;
        for p in &self.positions {
            let corr = self
                .returns
                .get(k)
                .zip(self.returns.get(&p.key))
                .and_then(|(a, b)| {
                    let cutoff = at.saturating_sub(self.cfg.execution.publication_lag_ms);
                    let a = a.range(..=cutoff).map(|(t, v)| (*t, *v)).collect();
                    let b = b.range(..=cutoff).map(|(t, v)| (*t, *v)).collect();
                    correlation(&a, &b)
                });
            if let Some(c) = corr {
                self.correlation_checked += 1;
                if c.abs() >= self.strategy.correlation_threshold {
                    correlated += p.qty * self.marks.get(&p.key).copied().unwrap_or(p.reference);
                }
            } else {
                self.correlation_unavailable += 1;
            }
        }
        let reject = self.halted
            || self.positions.len() >= self.strategy.max_positions
            || self.positions.iter().any(|p| p.key.0 == k.0)
            || qty <= D::ZERO
            || limit.is_some_and(|l| fill > l)
            || cost < self.cfg.execution.min_notional
            || cost + fee > self.cash - eq * self.strategy.reserve_fraction
            || exposure + cost > eq * self.strategy.asset_fraction
            || correlated + cost > eq * self.strategy.correlated_fraction
            || self.last_exit.get(k).is_some_and(|t| {
                let step =
                    k.1.parse::<crate::market::domain::Interval>()
                        .map_or(0, |v| v.ms());
                at < t.saturating_add(step * self.strategy.reentry_bars as i64)
            });
        if reject {
            self.order(at, k, "buy", "rejected_constraints", qty, None);
            return;
        }
        let target = (eq * self.strategy.allocation_fraction) / fill;
        self.cash -= cost + fee;
        self.positions.push(Position {
            key: k.clone(),
            asset,
            entry_ms: at,
            reference,
            fill,
            qty,
            entry_fee: fee,
            stop: reference * (D::ONE - self.strategy.stop_fraction),
            take: reference * (D::ONE + self.strategy.take_fraction),
            peak: reference,
            bars: 0,
            regime: regime.into(),
            exit_due: false,
        });
        self.order(
            at,
            k,
            "buy",
            if qty < target {
                "partial_fill_remainder_cancelled"
            } else {
                "filled"
            },
            qty,
            Some(fill),
        );
    }
    fn open(&mut self, b: &MarketCandle) {
        let k = key(b);
        let price = b.open.0;
        self.marks.insert(k.clone(), price);
        let mut i = 0;
        while i < self.positions.len() {
            let p = &self.positions[i];
            if p.key == k && (p.exit_due || price <= p.stop || price >= p.take) {
                self.close(i, b.open_ms, price, "gap_or_time_exit");
            } else {
                i += 1;
            }
        }
        let mut pending = std::mem::take(&mut self.pending);
        for p in pending.drain(..) {
            if p.key != k || p.at > b.open_ms {
                self.pending.push(p);
                continue;
            }
            if p.limit.is_none() {
                let vol = self.volume.get(&k).copied().unwrap_or_default();
                self.enter(&k, b.open_ms, price, None, vol, &p.regime);
            } else if p.bars < 3 {
                self.pending.push(Pending {
                    bars: p.bars + 1,
                    ..p
                });
            } else {
                self.order(b.open_ms, &k, "buy", "limit_expired", D::ZERO, None);
            }
        }
    }
    fn close_bar(&mut self, b: &MarketCandle) {
        let k = key(b);
        // Limit touches are assessed only at close. No same-bar exits after an intrabar fill.
        let pending = std::mem::take(&mut self.pending);
        for p in pending {
            if p.key == k
                && p.at <= b.open_ms
                && p.limit.is_some_and(|l| self.price(b.low.0, true) <= l)
            {
                let limit = p.limit.unwrap_or_default();
                let reference = if self.price(b.open.0, true) <= limit {
                    b.open.0
                } else {
                    let e = &self.cfg.execution;
                    limit
                        / (D::ONE
                            + (e.spread_bps / D::from(2) + e.slippage_bps + e.impact_bps)
                                * self.stress
                                / D::from(10000))
                };
                self.enter(
                    &k,
                    b.close_ms,
                    reference,
                    Some(limit),
                    b.volume.0,
                    &p.regime,
                );
            } else {
                self.pending.push(p);
            }
        }
        let mut i = 0;
        while i < self.positions.len() {
            let p = &self.positions[i];
            if p.key != k || p.entry_ms >= b.close_ms {
                i += 1;
                continue;
            }
            if b.low.0 <= p.stop {
                let stop = p.stop;
                self.close(i, b.close_ms, stop, "stop");
                continue;
            }
            if b.high.0 >= p.take {
                let take = p.take;
                self.close(i, b.close_ms, take, "take_profit");
                continue;
            }
            let p = &mut self.positions[i];
            p.bars += 1;
            if p.bars >= self.strategy.max_hold_bars {
                p.exit_due = true;
            }
            p.peak = p.peak.max(b.high.0);
            if let Some(trail) = self.strategy.trailing_fraction {
                p.stop = p.stop.max(p.peak * (D::ONE - trail));
            }
            i += 1;
        }
        if let Some((previous_ms, previous)) =
            self.last_close.insert(k.clone(), (b.close_ms, b.close.0))
        {
            if previous_ms == b.open_ms && previous > D::ZERO {
                let returns = self.returns.entry(k.clone()).or_default();
                returns.insert(b.close_ms, b.close.0 / previous - D::ONE);
                while returns.len() > 60 {
                    returns.pop_first();
                }
            } else {
                self.returns.remove(&k);
            }
        }
        self.marks.insert(k.clone(), b.close.0);
        self.volume.insert(k, b.volume.0);
    }
    fn decision(&mut self, f: &Frame, meta: &crate::market::domain::MarketPair) {
        let k = key(&f.candle);
        if self.positions.iter().any(|p| p.key.0 == k.0)
            || self.pending.iter().any(|p| p.key.0 == k.0)
            || self.halted
        {
            return;
        }
        let ctx = Context {
            pair: meta.clone(),
            current: f.regime.clone(),
            previous: f.previous.clone(),
            higher: f.higher.clone(),
            price: f.candle.close.0,
            book: None,
            healthy: true,
            now: f.decision_ms,
        };
        let found = detectors::detect(&ctx).iter().any(|s| {
            s.category == self.strategy.detector
                && s.compatible
                && (s.direction == Direction::Bullish
                    || s.direction == Direction::Observational
                        && f.regime
                            .dimensions
                            .get("trend")
                            .is_some_and(|v| v.label.contains("bullish")))
        });
        if !found {
            return;
        }
        let at = f.decision_ms.saturating_add(self.cfg.execution.delay_ms);
        let limit = if self.cfg.execution.model == OrderModel::Limit {
            Some(f.candle.close.0 * (D::ONE - self.cfg.execution.limit_offset_bps / D::from(10000)))
        } else {
            None
        };
        let regime = f
            .regime
            .dimensions
            .get("trend")
            .map_or("unknown", |v| v.label.as_str())
            .to_string();
        self.pending.push(Pending {
            key: k.clone(),
            at,
            limit,
            bars: 0,
            regime,
        });
        self.order(f.decision_ms, &k, "buy", "submitted", D::ZERO, limit);
    }
    fn mark(&mut self, at: i64) {
        let eq = self.equity();
        self.peak = self.peak.max(eq);
        let dd = if self.peak > D::ZERO {
            (self.peak - eq) / self.peak
        } else {
            D::ZERO
        };
        if dd >= self.strategy.max_drawdown
            || eq <= self.cfg.capital * (D::ONE - self.strategy.max_loss)
        {
            self.halted = true;
            for p in &mut self.positions {
                p.exit_due = true;
            }
        }
        let invested = self
            .positions
            .iter()
            .map(|p| p.qty * self.marks.get(&p.key).copied().unwrap_or(p.reference))
            .sum();
        self.run.equity.push(Equity {
            at_ms: at,
            equity: eq,
            cash: self.cash,
            reserved: eq * self.strategy.reserve_fraction,
            invested,
            drawdown: dd,
        });
    }
}
pub fn simulate(
    series: &[Series],
    frames: &[Frame],
    cfg: &ExperimentConfig,
    strategy: &Strategy,
    start: i64,
    end: i64,
    stress: D,
) -> Run {
    let mut events: BTreeMap<i64, Vec<Event<'_>>> = BTreeMap::new();
    let mut meta = HashMap::new();
    let mut assets = HashMap::new();
    for s in series {
        assets.insert(s.pair.clone(), s.asset.clone());
        if let Some(m) = &s.metadata {
            meta.insert(s.pair.clone(), m.clone());
        }
        for b in &s.candles {
            if b.open_ms >= start && b.close_ms <= end {
                events.entry(b.open_ms).or_default().push(Event::Open(b));
                events.entry(b.close_ms).or_default().push(Event::Close(b));
            }
        }
    }
    // Reserve sufficient time to close all positions before a validation boundary.
    for f in frames {
        let horizon = f
            .candle
            .interval
            .ms()
            .saturating_mul(strategy.max_hold_bars as i64 + 4)
            .saturating_add(cfg.execution.delay_ms);
        if f.decision_ms >= start && f.decision_ms.saturating_add(horizon) < end {
            events
                .entry(f.decision_ms)
                .or_default()
                .push(Event::Decision(f));
        }
    }
    let mut sim = Sim {
        cfg,
        strategy,
        stress,
        cash: cfg.capital,
        peak: cfg.capital,
        halted: false,
        positions: vec![],
        pending: vec![],
        marks: HashMap::new(),
        volume: HashMap::new(),
        assets,
        last_exit: HashMap::new(),
        returns: HashMap::new(),
        last_close: HashMap::new(),
        correlation_checked: 0,
        correlation_unavailable: 0,
        run: Run::default(),
    };
    for (at, ev) in events {
        // Close before open; decisions follow opens at the same timestamp.
        for e in &ev {
            if let Event::Close(b) = e {
                sim.close_bar(b);
            }
        }
        for e in &ev {
            if let Event::Open(b) = e {
                sim.open(b);
            }
        }
        for e in &ev {
            if let Event::Decision(f) = e {
                if let Some(m) = meta.get(&f.candle.pair_id) {
                    sim.decision(f, m);
                }
            }
        }
        sim.mark(at);
    }
    if let Some(at) = sim.run.equity.last().map(|e| e.at_ms) {
        while !sim.positions.is_empty() {
            let p = &sim.positions[0];
            let ref_price = sim.marks.get(&p.key).copied().unwrap_or(p.reference);
            sim.close(0, at, ref_price, "end_of_window");
        }
        sim.mark(at);
    }
    sim.run.metrics = metrics::calculate(cfg.capital, &sim.run);
    sim.run.metrics["correlation_checked"] = serde_json::json!(sim.correlation_checked);
    sim.run.metrics["correlation_unavailable"] = serde_json::json!(sim.correlation_unavailable);
    sim.run
}
