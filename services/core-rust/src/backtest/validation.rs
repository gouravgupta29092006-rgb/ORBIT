use super::{domain::*, engine, metrics};
use rust_decimal::Decimal as D;
use serde_json::{json, Value};
fn decimal(v: &Value, key: &str) -> Option<D> {
    v.get(key)
        .and_then(|x| {
            x.as_str()
                .map(str::to_owned)
                .or_else(|| x.as_f64().map(|n| n.to_string()))
        })
        .and_then(|s| s.parse().ok())
}
pub fn evaluate(
    series: &[Series],
    frames: &[Frame],
    cfg: &ExperimentConfig,
    strategy: &Strategy,
) -> ResultSet {
    let coverage: Vec<_> = series.iter().map(|s| s.coverage.clone()).collect();
    let mut reasons = vec![
        "fixed_universe_survivorship_bias_possible".into(),
        "ohlcv_execution_is_approximate".into(),
    ];
    let insufficient = coverage.iter().any(|c| {
        let usable = frames
            .iter()
            .filter(|f| f.candle.pair_id == c.pair && f.candle.interval.name() == c.timeframe)
            .count() as u64;
        c.expected == 0
            || c.warmup < 200
            || c.invalid > 0
            || c.duplicates > 0
            || D::from(c.present) / D::from(c.expected.max(1)) < cfg.criteria.min_coverage
            || D::from(usable) / D::from(c.expected.max(1)) < cfg.criteria.min_coverage
    });
    let assumed = coverage.iter().any(|c| c.assumed);
    if assumed {
        reasons.push("historical_publication_times_assumed".into());
    }
    if coverage.iter().any(|c| c.missing > 0) {
        reasons.push("missing_candles".into());
    }
    if insufficient {
        reasons.push("insufficient_historical_coverage_or_warmup".into());
        return ResultSet {
            status: "incomplete_data".into(),
            statistical_validation_passed: false,
            reasons,
            coverage,
            run: Run::default(),
            windows: vec![],
            stress: Value::Null,
            sensitivity: Value::Null,
            breakdown: Value::Null,
        };
    }
    let start = cfg.start_ms;
    let end = cfg.end_ms;
    let span = end - start;
    let max_step = cfg
        .timeframes
        .iter()
        .filter_map(|v| v.parse::<crate::market::domain::Interval>().ok())
        .map(|v| v.ms())
        .max()
        .unwrap_or(0);
    let embargo = max_step.saturating_mul(cfg.embargo_bars as i64);
    let run = engine::simulate(series, frames, cfg, strategy, start, end, D::ONE);
    let mut windows = Vec::new();
    let a = start + span * 60 / 100;
    let b = start + span * 80 / 100;
    for (kind, lo, hi) in [
        ("training", start, a),
        ("validation", a.saturating_add(embargo), b),
        ("out_of_sample", b.saturating_add(embargo), end),
    ] {
        if hi <= lo {
            continue;
        }
        let r = engine::simulate(series, frames, cfg, strategy, lo, hi, D::ONE);
        windows.push(Window {
            kind: kind.into(),
            start_ms: lo,
            end_ms: hi,
            metrics: r.metrics,
        });
    }
    let mut positives = 0;
    for i in 0..cfg.walk_windows {
        let lo = start + span / 2 + (span - span / 2) * i as i64 / cfg.walk_windows as i64;
        let hi = start + span / 2 + (span - span / 2) * (i + 1) as i64 / cfg.walk_windows as i64;
        let train_end = lo.saturating_sub(embargo);
        if train_end > start {
            let train = engine::simulate(series, frames, cfg, strategy, start, train_end, D::ONE);
            windows.push(Window {
                kind: format!("walk_{i}_training"),
                start_ms: start,
                end_ms: train_end,
                metrics: train.metrics,
            });
        }
        if hi <= lo {
            continue;
        }
        let test = engine::simulate(series, frames, cfg, strategy, lo, hi, D::ONE);
        if decimal(&test.metrics, "net_return").is_some_and(|v| v > D::ZERO) {
            positives += 1;
        }
        windows.push(Window {
            kind: format!("walk_{i}_test"),
            start_ms: lo,
            end_ms: hi,
            metrics: test.metrics,
        });
    }
    let test_start = b.saturating_add(embargo);
    let stress_run = if test_start < end {
        Some(engine::simulate(series, frames, cfg, strategy, test_start, end, 2.into()).metrics)
    } else {
        None
    };
    let mut sensitivity = Vec::new();
    for factor in [D::new(8, 1), D::new(12, 1)] {
        let mut variant = strategy.clone();
        variant.stop_fraction *= factor;
        if test_start < end {
            let r = engine::simulate(series, frames, cfg, &variant, test_start, end, D::ONE);
            sensitivity.push(json!({"stop_fraction":variant.stop_fraction,"metrics":r.metrics}));
        }
    }
    let oos = windows.iter().find(|w| w.kind == "out_of_sample");
    let train = windows.iter().find(|w| w.kind == "training");
    let sample = oos
        .and_then(|w| w.metrics["total_trades"].as_u64())
        .unwrap_or(0);
    let net = oos.and_then(|w| decimal(&w.metrics, "net_return"));
    let dd = oos.and_then(|w| decimal(&w.metrics, "max_drawdown"));
    let stressed = stress_run.as_ref().and_then(|v| decimal(v, "net_return"));
    let degradation =
        net.zip(stressed)
            .and_then(|(n, s)| if n > D::ZERO { Some((n - s) / n) } else { None });
    let risk_defined =
        oos.is_some_and(|w| !w.metrics["sharpe"].is_null() && !w.metrics["sortino"].is_null());
    let train_net = train.and_then(|w| decimal(&w.metrics, "net_return"));
    if sample < cfg.criteria.min_trades as u64 {
        reasons.push("insufficient_out_of_sample_trades".into());
    }
    if !net.is_some_and(|v| v > cfg.criteria.min_net_return) {
        reasons.push("out_of_sample_net_return_below_threshold".into());
    }
    if !dd.is_some_and(|v| v <= cfg.criteria.max_drawdown) {
        reasons.push("drawdown_limit_failed".into());
    }
    if !risk_defined {
        reasons.push("risk_adjusted_metrics_unavailable".into());
    }
    if positives < cfg.criteria.min_positive_windows {
        reasons.push("unstable_walk_forward_windows".into());
    }
    if !degradation.is_some_and(|v| v <= cfg.criteria.max_stress_degradation) {
        reasons.push("cost_stress_failed_or_unavailable".into());
    }
    if train_net
        .zip(net)
        .is_some_and(|(t, n)| t > D::ZERO && n <= D::ZERO)
    {
        reasons.push("training_test_divergence".into());
    }
    let statistical_validation_passed = sample >= cfg.criteria.min_trades as u64
        && net.is_some_and(|v| v > cfg.criteria.min_net_return)
        && dd.is_some_and(|v| v <= cfg.criteria.max_drawdown)
        && risk_defined
        && positives >= cfg.criteria.min_positive_windows
        && degradation.is_some_and(|v| v <= cfg.criteria.max_stress_degradation)
        && !train_net
            .zip(net)
            .is_some_and(|(t, n)| t > D::ZERO && n <= D::ZERO);
    reasons.push("historical_execution_evidence_unavailable".into());
    let status = if sample < cfg.criteria.min_trades as u64 {
        "insufficient_sample"
    } else if assumed || coverage.iter().any(|c| c.missing > 0) {
        "requires_further_testing"
    } else if !statistical_validation_passed {
        "unstable"
    } else {
        "requires_further_testing"
    };
    let breakdown = metrics::breakdown(&run);
    ResultSet {
        status: status.into(),
        statistical_validation_passed,
        reasons,
        coverage,
        run,
        windows,
        stress: json!({"multiplier":2,"metrics":stress_run,
        "relative_net_degradation":degradation,"positive_walk_windows":positives}),
        sensitivity: json!(sensitivity),
        breakdown,
    }
}
