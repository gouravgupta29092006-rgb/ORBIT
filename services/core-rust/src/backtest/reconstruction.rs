use super::domain::*;
use crate::{
    market::domain::Interval,
    quant,
    regime::{
        classifier,
        domain::{Input, Observation, Thresholds},
        transitions::Tracker,
    },
};
use std::collections::BTreeMap;
pub fn reconstruct(
    series: &[Series],
    config: &ExperimentConfig,
    params: &quant::Parameters,
    thresholds: &Thresholds,
) -> Result<Vec<Frame>, String> {
    let mut frames = Vec::new();
    for s in series {
        let mut bars = s.candles.clone();
        if config.allow_backfill_assumption {
            for b in &mut bars {
                let at = b
                    .close_ms
                    .saturating_add(config.execution.publication_lag_ms);
                if b.received_ms > at || b.source_ms.is_some_and(|s| s > at) {
                    b.received_ms = at;
                    b.source_ms = Some(at);
                }
            }
        }
        let features = quant::calculator::calculate(&bars, params)?;
        let mut by_close: BTreeMap<i64, Vec<quant::calculator::Feature>> = BTreeMap::new();
        for f in features {
            by_close.entry(f.close_ms).or_default().push(f);
        }
        let mut tracker = Tracker::new();
        let mut previous: Option<Observation> = None;
        let mut last_close = None;
        let mut prior_features: BTreeMap<String, rust_decimal::Decimal> = BTreeMap::new();
        let step: Interval = s.timeframe.parse()?;
        for bar in &bars {
            let decision = bar
                .close_ms
                .saturating_add(config.execution.publication_lag_ms);
            let Some(fs) = by_close.get(&bar.close_ms) else {
                continue;
            };
            if fs.iter().any(|f| f.available_ms > decision) {
                tracker = Tracker::new();
                previous = None;
                last_close = None;
                prior_features.clear();
                continue;
            }
            let mut values: BTreeMap<_, _> = fs
                .iter()
                .filter(|f| f.status == "complete")
                .filter_map(|f| f.value.map(|v| (f.name.clone(), v)))
                .collect();
            if let Some(v) = values.get(&format!("rsi_{}", params.rsi)).copied() {
                values.insert("rsi_14".into(), v);
            }
            if last_close == Some(bar.open_ms) {
                for key in ["donchian_upper", "donchian_lower", "macd"] {
                    if let Some(v) = prior_features.get(key) {
                        values.insert(format!("prev_{key}"), *v);
                    }
                }
            } else {
                tracker = Tracker::new();
                previous = None;
            }
            let valid = params
                .ema
                .iter()
                .all(|n| values.contains_key(&format!("ema_{n}")))
                && values.contains_key(&format!("adx_{}", params.adx))
                && values.contains_key("ewma_volatility")
                && values.contains_key("macd");
            let input = Input {
                pair: s.pair.clone(),
                timeframe: s.timeframe.clone(),
                close_ms: bar.close_ms,
                available_ms: decision,
                close: bar.close.0,
                features: values.clone(),
                quality: if valid { "valid" } else { "insufficient_data" }.into(),
                spread_bps: None,
                depth_quote: None,
            };
            let mut o = Observation {
                pair: s.pair.clone(),
                timeframe: s.timeframe.clone(),
                close_ms: bar.close_ms,
                available_ms: decision,
                definition_id: "historical-reconstruction-1".into(),
                quality: input.quality.clone(),
                dimensions: classifier::classify(&input, thresholds, &params.ema, params.adx),
                indicators: values.clone(),
                calculated_ms: decision,
            };
            if valid {
                tracker.apply(&mut o, thresholds.persistence);
            } else {
                tracker = Tracker::new();
            }
            if valid && bar.open_ms >= config.start_ms && bar.close_ms <= config.end_ms {
                frames.push(Frame {
                    candle: bar.clone(),
                    decision_ms: decision,
                    regime: o.clone(),
                    previous: previous.clone(),
                    higher: vec![],
                });
            }
            previous = Some(o);
            last_close = Some(bar.close_ms);
            prior_features = values;
        }
        if step.ms() <= 0 {
            return Err("invalid interval".into());
        }
    }
    // Higher-timeframe observations may only be attached after their decision time.
    let mut index: BTreeMap<(String, String), Vec<Observation>> = BTreeMap::new();
    for f in &frames {
        index
            .entry((f.candle.pair_id.clone(), f.candle.interval.name().into()))
            .or_default()
            .push(f.regime.clone());
    }
    for observations in index.values_mut() {
        observations.sort_by_key(|o| o.close_ms);
    }
    for f in &mut frames {
        let step = f.candle.interval.ms();
        for tf in Interval::ALL {
            if tf.ms() <= step {
                continue;
            }
            if let Some(observations) = index.get(&(f.candle.pair_id.clone(), tf.name().into())) {
                let end = observations.partition_point(|o| {
                    o.close_ms <= f.candle.close_ms && o.available_ms <= f.decision_ms
                });
                if let Some(o) = end.checked_sub(1).and_then(|i| observations.get(i)) {
                    if f.decision_ms - o.close_ms <= 3 * tf.ms() {
                        f.higher.push(o.clone());
                    }
                }
            }
        }
    }
    frames.sort_by(|a, b| {
        a.decision_ms
            .cmp(&b.decision_ms)
            .then_with(|| a.candle.pair_id.cmp(&b.candle.pair_id))
            .then_with(|| a.candle.interval.ms().cmp(&b.candle.interval.ms()))
    });
    Ok(frames)
}
