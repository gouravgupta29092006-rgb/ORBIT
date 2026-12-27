use axum::{
    body::{to_bytes, Body},
    http::{HeaderValue, Request, StatusCode},
};
use orbit_core::{
    backtest::{data, domain::*, engine, metrics, reconstruction, repository, validation},
    market::domain::{Amount, Interval, MarketCandle, MarketPair},
    migrate,
    quant::Parameters,
    regime::domain::{Observation, Thresholds},
    router, AppState,
};
use rust_decimal::Decimal as D;
use serde_json::{json, Value};
use sqlx::sqlite::SqlitePoolOptions;
use std::collections::BTreeMap;
use tower::ServiceExt;

const T: i64 = 1_700_000_040_000;
const STEP: i64 = 60_000;
fn config() -> ExperimentConfig {
    serde_json::from_value(json!({"strategy":"breakout","pairs":["binance:BTCUSDT"],
      "timeframes":["1m"],"start_ms":T,"end_ms":T+40*STEP,"capital":"1000",
      "execution":{"fee_bps":"10","spread_bps":"0","slippage_bps":"0","impact_bps":"0",
        "delay_ms":0,"publication_lag_ms":1000},"criteria":{},"allow_backfill_assumption":false,
      "embargo_bars":1,"walk_windows":3}))
    .unwrap()
}
fn bar(t: i64) -> MarketCandle {
    let a = |v: i64| Amount(v.into());
    MarketCandle {
        pair_id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        interval: Interval::M1,
        open_ms: t,
        close_ms: t + STEP,
        open: a(100),
        high: a(105),
        low: a(97),
        close: a(100),
        volume: a(100),
        quote_volume: None,
        trade_count: None,
        complete: true,
        source_ms: Some(t + STEP + 1000),
        received_ms: t + STEP + 1000,
        inserted_ms: t + STEP + 1000,
    }
}
fn meta() -> MarketPair {
    MarketPair {
        id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        symbol: "BTCUSDT".into(),
        base_id: "binance:BTC".into(),
        quote_id: "binance:USDT".into(),
        market_type: "spot".into(),
        status: "trading".into(),
        price_step: None,
        quantity_step: None,
        min_quantity: None,
        min_notional: None,
        updated_ms: T,
    }
}
fn series() -> Series {
    let c = config();
    let mut s = data::assess(
        "binance:BTCUSDT",
        Interval::M1,
        &c,
        (0..40).map(|i| bar(T + i * STEP)).collect(),
    );
    s.metadata = Some(meta());
    s.asset = "BTC".into();
    s
}
fn frame() -> Frame {
    let b = bar(T);
    let indicators = [
        ("prev_donchian_upper", 99),
        ("relative_volume", 2),
        ("atr_14", 2),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), D::from(v)))
    .collect();
    let o = Observation {
        pair: b.pair_id.clone(),
        timeframe: "1m".into(),
        close_ms: b.close_ms,
        available_ms: b.close_ms + 1000,
        definition_id: "test".into(),
        quality: "valid".into(),
        dimensions: BTreeMap::new(),
        indicators,
        calculated_ms: b.close_ms + 1000,
    };
    Frame {
        decision_ms: b.close_ms + 1000,
        candle: b,
        regime: o,
        previous: None,
        higher: vec![],
    }
}
#[test]
fn coverage_rejects_duplicates_invalid_incomplete_and_late() {
    let c = config();
    let mut incomplete = bar(T + STEP);
    incomplete.complete = false;
    let mut invalid = bar(T + 2 * STEP);
    invalid.open_ms += 1;
    let mut late = bar(T + 3 * STEP);
    late.received_ms += 5000;
    let raw = vec![bar(T), bar(T), incomplete, invalid, late];
    let s = data::assess("binance:BTCUSDT", Interval::M1, &c, raw.clone());
    assert_eq!(
        (
            s.coverage.present,
            s.coverage.duplicates,
            s.coverage.incomplete,
            s.coverage.invalid,
            s.coverage.late
        ),
        (1, 1, 1, 1, 1)
    );
    let mut assumed = c;
    assumed.allow_backfill_assumption = true;
    let s = data::assess("binance:BTCUSDT", Interval::M1, &assumed, raw);
    assert!(s.coverage.assumed);
    assert_eq!(s.coverage.present, 2);
}
#[test]
fn market_replay_stops_first_and_accounts_for_fees() {
    let c = config();
    let strategy = c.validate(c.end_ms + 1).unwrap();
    let run = engine::simulate(&[series()], &[frame()], &c, &strategy, T, c.end_ms, D::ONE);
    assert_eq!(run.trades.len(), 1);
    let t = &run.trades[0];
    assert_eq!(t.reason, "stop");
    assert!(t.entry_ms > frame().decision_ms);
    assert_eq!(t.quantity, D::ONE);
    assert_eq!(t.gross_pnl, D::from(-2));
    assert_eq!(t.fees, D::new(198, 3));
    assert_eq!(t.net_pnl, D::new(-2198, 3));
    assert_eq!(run.equity.last().unwrap().equity, D::new(997802, 3));
}
#[test]
fn limit_and_capital_constraints_are_observable() {
    let mut c = config();
    c.execution.model = OrderModel::Limit;
    let mut strategy = c.validate(c.end_ms + 1).unwrap();
    let run = engine::simulate(&[series()], &[frame()], &c, &strategy, T, c.end_ms, D::ONE);
    assert_eq!(run.trades.len(), 1);
    assert!(run.trades[0].entry <= D::new(9995, 2));
    strategy.reserve_fraction = D::new(99, 2);
    let run = engine::simulate(&[series()], &[frame()], &c, &strategy, T, c.end_ms, D::ONE);
    assert!(run.trades.is_empty());
    assert!(run
        .orders
        .iter()
        .any(|o| o.status == "rejected_constraints"));
}
#[test]
fn correlation_requires_aligned_variable_history() {
    let a: BTreeMap<_, _> = (0..30).map(|i| (i, D::from(i))).collect();
    let b: BTreeMap<_, _> = (0..30).map(|i| (i, D::from(i * 2))).collect();
    let flat: BTreeMap<_, _> = (0..30).map(|i| (i, D::ONE)).collect();
    assert!((engine::correlation(&a, &b).unwrap() - D::ONE).abs() < D::new(1, 8));
    assert!(engine::correlation(&a, &flat).is_none());
    assert!(engine::correlation(&a, &BTreeMap::new()).is_none());
}
#[test]
fn reconstruction_is_prefix_causal_and_excludes_provisional_data() {
    let mut c = config();
    c.start_ms = T + 250 * STEP;
    c.end_ms = T + 260 * STEP;
    let bars: Vec<_> = (0..260)
        .map(|i| {
            let mut b = bar(T + i * STEP);
            let p = Amount(D::from(100) + D::from(i % 13) / D::from(10));
            b.open = p;
            b.close = p;
            b.high = Amount(p.0 + D::ONE);
            b.low = Amount(p.0 - D::ONE);
            b
        })
        .collect();
    let mut s = data::assess("binance:BTCUSDT", Interval::M1, &c, bars);
    let p = Parameters::default();
    let th = Thresholds::default();
    let original = reconstruction::reconstruct(&[s.clone()], &c, &p, &th).unwrap();
    assert!(!original.is_empty());
    let last = s.candles.last_mut().unwrap();
    last.close = Amount(D::from(104));
    last.high = Amount(D::from(106));
    let changed = reconstruction::reconstruct(&[s.clone()], &c, &p, &th).unwrap();
    assert_eq!(original[0].regime.indicators, changed[0].regime.indicators);
    assert_eq!(
        original[0].regime.dimensions["trend"].label,
        changed[0].regime.dimensions["trend"].label
    );
    assert!(changed
        .iter()
        .all(|f| f.decision_ms >= f.candle.received_ms));
    s.candles.last_mut().unwrap().complete = false;
    let frames = reconstruction::reconstruct(&[s], &c, &p, &th).unwrap();
    assert!(frames.len() < changed.len());
}
#[test]
fn validation_rejects_missing_history_and_metrics_handle_undefined() {
    let c = config();
    let strategy = c.validate(c.end_ms + 1).unwrap();
    let r = validation::evaluate(&[series()], &[frame()], &c, &strategy);
    assert_eq!(r.status, "incomplete_data");
    let m = metrics::calculate(D::from(1000), &Run::default());
    assert!(m["sharpe"].is_null());
    assert!(m["profit_factor"].is_null());
}
#[tokio::test]
async fn api_and_snapshot_persistence() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    let c = config();
    let strategy = c.validate(c.end_ms + 1).unwrap();
    let s = vec![series()];
    let p = Parameters::default();
    let th = Thresholds::default();
    let (id, new) = repository::create(&pool, &c, &strategy, &s, &p, &th)
        .await
        .unwrap();
    assert!(new);
    let (again, new) = repository::create(&pool, &c, &strategy, &s, &p, &th)
        .await
        .unwrap();
    assert_eq!(id, again);
    assert!(!new);
    let result = validation::evaluate(&s, &[frame()], &c, &strategy);
    repository::save(&pool, &id, result).await.unwrap();
    let app = router(AppState {
        pool,
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: HeaderValue::from_static("http://127.0.0.1:5173"),
        api_token: Some("test-token".into()),
    });
    for path in [
        "/api/v1/backtests",
        "/api/v1/backtests/strategies",
        "/api/v1/backtests/health",
        &format!("/api/v1/backtests/{id}"),
        &format!("/api/v1/backtests/{id}/trades"),
        &format!("/api/v1/backtests/{id}/equity?limit=5&stride=2"),
        &format!("/api/v1/backtests/{id}/metrics"),
        &format!("/api/v1/backtests/{id}/validation"),
    ] {
        let r = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{path}");
    }
    let body = serde_json::to_string(&c).unwrap();
    for (token, status) in [
        ("", StatusCode::UNAUTHORIZED),
        ("Bearer test-token", StatusCode::OK),
    ] {
        let r = app
            .clone()
            .oneshot(
                Request::post("/api/v1/backtests")
                    .header("content-type", "application/json")
                    .header("authorization", token)
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), status);
        if status == StatusCode::OK {
            let v: Value =
                serde_json::from_slice(&to_bytes(r.into_body(), 4096).await.unwrap()).unwrap();
            assert!(v["id"].is_string());
        }
    }
    let r = app
        .oneshot(
            Request::get(format!("/api/v1/backtests/{id}/equity?stride=0"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn concurrent_positions_partial_fills_and_stress() {
    let mut c = config();
    c.execution.volume_fraction = D::new(5, 3);
    let strategy = c.validate(c.end_ms + 1).unwrap();
    let a = series();
    let mut b = a.clone();
    b.pair = "bybit:ETHUSDT".into();
    b.asset = "ETH".into();
    let mut m = meta();
    m.id = b.pair.clone();
    m.provider = "bybit".into();
    m.base_id = "bybit:ETH".into();
    b.metadata = Some(m);
    for candle in &mut b.candles {
        candle.pair_id = b.pair.clone();
        candle.provider = "bybit".into();
    }
    let f = frame();
    let mut g = f.clone();
    g.candle = b.candles[0].clone();
    g.regime.pair = b.pair.clone();
    let run = engine::simulate(
        &[a.clone(), b.clone()],
        &[f.clone(), g],
        &c,
        &strategy,
        T,
        c.end_ms,
        D::ONE,
    );
    assert_eq!(run.trades.len(), 2);
    assert!(run
        .orders
        .iter()
        .any(|o| o.status == "partial_fill_remainder_cancelled"));
    assert!(run.trades.iter().all(|t| t.quantity == D::new(5, 1)));
    let normal = engine::simulate(
        std::slice::from_ref(&a),
        std::slice::from_ref(&f),
        &c,
        &strategy,
        T,
        c.end_ms,
        D::ONE,
    );
    let stress = engine::simulate(&[a], &[f], &c, &strategy, T, c.end_ms, 2.into());
    assert!(stress.trades[0].net_pnl < normal.trades[0].net_pnl);
}

#[test]
fn chronological_windows_are_purged_and_assumptions_limit_validation() {
    let mut c = config();
    let strategy = c.validate(c.end_ms + 1).unwrap();
    let mut s = series();
    s.coverage.warmup = 250;
    s.coverage.assumed = true;
    let frames: Vec<_> = (0..40)
        .map(|i| {
            let mut f = frame();
            f.candle = bar(T + i * STEP);
            f.decision_ms = f.candle.close_ms + 1000;
            f.regime.close_ms = f.candle.close_ms;
            f.regime.available_ms = f.decision_ms;
            f
        })
        .collect();
    c.allow_backfill_assumption = true;
    let r = validation::evaluate(&[s], &frames, &c, &strategy);
    let train = r.windows.iter().find(|w| w.kind == "training").unwrap();
    let validation = r.windows.iter().find(|w| w.kind == "validation").unwrap();
    let oos = r
        .windows
        .iter()
        .find(|w| w.kind == "out_of_sample")
        .unwrap();
    assert!(train.end_ms < validation.start_ms && validation.end_ms < oos.start_ms);
    assert_eq!(
        r.windows
            .iter()
            .filter(|w| w.kind.ends_with("_test"))
            .count(),
        3
    );
    assert_eq!(
        r.windows
            .iter()
            .filter(|w| w.kind.ends_with("_training"))
            .count(),
        3
    );
    assert_ne!(r.status, "out_of_sample_validated");
    assert_eq!(r.sensitivity.as_array().unwrap().len(), 2);
}

#[test]
fn metrics_use_net_trade_results_and_equity_drawdown() {
    let c = config();
    let s = c.validate(c.end_ms + 1).unwrap();
    let run = engine::simulate(&[series()], &[frame()], &c, &s, T, c.end_ms, D::ONE);
    let m = metrics::calculate(D::from(1000), &run);
    let dec = |key: &str| m[key].as_str().unwrap().parse::<D>().unwrap();
    assert_eq!(dec("net_return"), D::new(-2198, 6));
    assert_eq!(dec("expectancy"), D::new(-2198, 3));
    assert!(dec("max_drawdown") > D::ZERO);
    assert!(m["sharpe"].is_null());
}

#[test]
fn daily_risk_statistics_match_known_returns() {
    let day = 86_400_000;
    let equity = [1000, 1100, 990, 1089]
        .into_iter()
        .enumerate()
        .map(|(i, v)| Equity {
            at_ms: T + i as i64 * day,
            equity: D::from(v),
            cash: D::from(v),
            reserved: D::ZERO,
            invested: D::ZERO,
            drawdown: if i == 2 { D::new(1, 1) } else { D::ZERO },
        })
        .collect();
    let run = Run {
        equity,
        ..Default::default()
    };
    let m = metrics::calculate(D::from(1000), &run);
    let sharpe = (0.1f64 / 3.0) / (0.013333333333333334f64).sqrt() * 365f64.sqrt();
    let sortino = (0.1f64 / 3.0) / (0.01f64 / 3.0).sqrt() * 365f64.sqrt();
    assert!((m["sharpe"].as_f64().unwrap() - sharpe).abs() < 1e-9);
    assert!((m["sortino"].as_f64().unwrap() - sortino).abs() < 1e-9);
    assert!(m["daily_var_95"].is_null());
}
