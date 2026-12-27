use orbit_core::{
    market::{domain::*, providers::parse_instrument, repository as market},
    migrate,
    opportunity::{detectors, domain::*, feasibility, lifecycle, repository, scanner, scoring},
    quant::{repository as quant, Parameters},
    regime::domain::{Evidence, Observation},
    router, AppState,
};
use rust_decimal::Decimal as D;

fn ev(label: &str) -> Evidence {
    Evidence {
        label: label.into(),
        score: 90,
        supporting: vec![],
        explanation: String::new(),
    }
}
fn obs(tf: &str, close: i64, _trend: &str) -> Observation {
    let indicators = [
        ("ema_9", 110),
        ("ema_21", 105),
        ("ema_50", 100),
        ("ema_200", 95),
        ("adx_14", 30),
        ("macd", 2),
        ("macd_histogram", 1),
        ("rsi_14", 60),
        ("vwap", 110),
        ("roc", 1),
        ("relative_volume", 2),
        ("atr_14", 2),
        ("bb_upper", 115),
        ("bb_lower", 90),
        ("prev_donchian_upper", 115),
        ("prev_donchian_lower", 90),
        ("zscore", 0),
        ("mad_zscore", 0),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), D::from(v)))
    .chain([("ewma_volatility".into(), D::new(1, 2))])
    .collect();
    Observation {
        pair: "binance:BTCUSDT".into(),
        timeframe: tf.into(),
        close_ms: close,
        available_ms: close,
        definition_id: "test".into(),
        quality: "valid".into(),
        dimensions: [
            ("trend", "strong_bullish"),
            ("volatility", "normal_volatility"),
            ("structure", "confirmed_bullish_breakout"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), ev(v)))
        .collect(),
        indicators,
        calculated_ms: close,
    }
}
fn pair() -> MarketPair {
    MarketPair {
        id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        symbol: "BTCUSDT".into(),
        base_id: "binance:BTC".into(),
        quote_id: "binance:USDT".into(),
        market_type: "spot".into(),
        status: "trading".into(),
        price_step: None,
        quantity_step: Some(Amount(D::new(1, 2))),
        min_quantity: Some(Amount(D::new(1, 2))),
        min_notional: Some(Amount(10.into())),
        updated_ms: 1,
    }
}
fn book(now: i64) -> OrderBookSnapshot {
    OrderBookSnapshot {
        pair_id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        source_ms: Some(now),
        received_ms: now,
        sequence: None,
        bids: vec![(Amount(99.into()), Amount(10.into()))],
        asks: vec![(Amount(101.into()), Amount(10.into()))],
    }
}
fn context() -> Context {
    let now = 1_800_000_000_000;
    Context {
        pair: pair(),
        current: obs("1m", now, "strong_bullish"),
        previous: Some(obs("1m", now - 60_000, "strong_bullish")),
        higher: vec![obs("5m", now - 60_000, "strong_bullish")],
        price: 120.into(),
        book: Some(book(now)),
        healthy: true,
        now,
    }
}
fn config() -> Config {
    Config {
        fee_bps_per_side: Some(10.into()),
        max_cost_bps: 1000.into(),
        min_score: 0,
        ..Config::default()
    }
}
#[test]
fn detectors_and_regime_compatibility() {
    let mut c = context();
    let signals = detectors::detect(&c);
    assert!(signals
        .iter()
        .any(|s| s.category == Category::Trend && s.compatible));
    assert!(signals
        .iter()
        .any(|s| s.category == Category::Momentum && s.stage == "sustained"));
    assert!(signals
        .iter()
        .any(|s| s.category == Category::Breakout && s.stage == "confirmed_breakout"));
    c.current
        .indicators
        .insert("relative_volume".into(), D::ONE);
    assert!(detectors::detect(&c)
        .iter()
        .any(|s| s.stage == "potential_breakout" && !s.compatible));
    c.price = 100.into();
    assert!(detectors::detect(&c)
        .iter()
        .any(|s| s.stage == "failed_breakout"));
    c.current.indicators.insert("zscore".into(), 3.into());
    c.current.indicators.insert("mad_zscore".into(), 3.into());
    c.current.indicators.insert("rsi_14".into(), 75.into());
    assert!(
        !detectors::detect(&c)
            .iter()
            .find(|s| s.category == Category::MeanReversion)
            .unwrap()
            .compatible
    );
    c.current.dimensions.get_mut("trend").unwrap().label = "sideways".into();
    c.current.indicators.insert("adx_14".into(), 16.into());
    assert!(
        detectors::detect(&c)
            .iter()
            .find(|s| s.category == Category::MeanReversion)
            .unwrap()
            .compatible
    );
    c.current
        .indicators
        .insert("ewma_volatility".into(), D::new(3, 2));
    assert!(detectors::detect(&c)
        .iter()
        .any(|s| s.category == Category::Volatility));
    c.current.quality = "unreliable".into();
    assert!(detectors::detect(&c).is_empty());
}
#[test]
fn feasibility_costs_minimums_and_staleness() {
    let mut c = context();
    c.price = 100.into();
    let cfg = config();
    let f = feasibility::evaluate(&c, &cfg);
    assert_eq!(f.spread_bps, Some(200.into()));
    assert_eq!(f.impact_bps, Some(200.into()));
    assert_eq!(f.slippage_bps, Some(D::ZERO));
    assert_eq!(f.round_trip_bps, Some(220.into()));
    assert!(feasibility::eligible(&f));
    c.pair.min_notional = Some(Amount(101.into()));
    assert!(!feasibility::eligible(&feasibility::evaluate(&c, &cfg)));
    c.pair = pair();
    c.now += 60_001;
    assert!(!feasibility::eligible(&feasibility::evaluate(&c, &cfg)));
    c = context();
    c.price = 100.into();
    c.pair.provider = "solana".into();
    assert!(!feasibility::eligible(&feasibility::evaluate(&c, &cfg)));
    c = context();
    c.price = 100.into();
    let f = feasibility::evaluate(&c, &Config::default());
    assert!(f.round_trip_bps.is_none() && f.reasons.contains(&"fees_unavailable".into()));
}
#[test]
fn depth_walk_and_scoring_are_deterministic() {
    let mut c = context();
    c.book.as_mut().unwrap().bids = vec![(Amount(119.into()), Amount(10.into()))];
    c.book.as_mut().unwrap().asks = vec![
        (Amount(121.into()), Amount(D::new(5, 1))),
        (Amount(123.into()), Amount(10.into())),
    ];
    let f = feasibility::evaluate(&c, &config());
    assert!(f.slippage_bps.unwrap() > D::ZERO);
    let s = detectors::detect(&c)
        .into_iter()
        .find(|s| s.category == Category::Trend)
        .unwrap();
    let a = scoring::score(&c, &s, &f, &config());
    let b = scoring::score(&c, &s, &f, &config());
    assert_eq!(a.preliminary, b.preliminary);
    assert!(
        a.preliminary <= 100
            && a.uncertainty
                .contains(&"outcome_calibration_unavailable".into())
    );
    assert!(lifecycle::qualify(&s, &f, &a, &config()).is_empty());
    c.book = None;
    let missing = feasibility::evaluate(&c, &config());
    assert!(!lifecycle::qualify(
        &s,
        &missing,
        &scoring::score(&c, &s, &missing, &config()),
        &config()
    )
    .is_empty());
}
#[test]
fn expected_value_requires_relevant_sample() {
    let mut e = OutcomeEstimate {
        wins: 60,
        losses: 40,
        average_win: 2.into(),
        average_loss: 1.into(),
        expected_cost: D::new(1, 1),
        relevant: true,
    };
    assert_eq!(expected_value(&e, 100), Some((D::new(8, 1), D::new(7, 1))));
    assert_eq!(expected_value(&e, 101), None);
    e.relevant = false;
    assert_eq!(expected_value(&e, 100), None);
}
#[test]
fn scoring_weights_and_bearish_signals() {
    let mut c = context();
    c.current.dimensions.get_mut("trend").unwrap().label = "strong_bearish".into();
    c.higher[0].dimensions.get_mut("trend").unwrap().label = "moderate_bearish".into();
    c.price = 80.into();
    for (k, v) in [
        ("ema_9", 90),
        ("ema_21", 95),
        ("ema_50", 100),
        ("ema_200", 105),
        ("macd", -2),
        ("rsi_14", 40),
        ("vwap", 90),
        ("roc", -1),
    ] {
        c.current.indicators.insert(k.into(), v.into());
    }
    c.previous
        .as_mut()
        .unwrap()
        .indicators
        .insert("roc".into(), (-1).into());
    let signal = detectors::detect(&c)
        .into_iter()
        .find(|s| s.category == Category::Trend)
        .unwrap();
    assert_eq!(signal.direction, Direction::Bearish);
    assert!(signal.compatible);
    let mut cfg = config();
    cfg.weights = [100, 0, 0, 0, 0, 0];
    let f = feasibility::evaluate(&c, &cfg);
    assert_eq!(scoring::score(&c, &signal, &f, &cfg).preliminary, 75);
    c.current.indicators.remove("ema_200");
    assert!(
        !detectors::detect(&c)
            .into_iter()
            .find(|s| s.category == Category::Trend)
            .unwrap()
            .compatible
    );
}

#[tokio::test]
async fn scanner_persists_ranks_history_and_isolates_providers() {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use sqlx::sqlite::SqlitePoolOptions;
    use tower::ServiceExt;
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    market::register(&pool, "binance").await.unwrap();
    market::register(&pool, "bybit").await.unwrap();
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/binance-instruments.json")).unwrap();
    let (a, b, p) = parse_instrument("binance", &fixture["symbols"][0], now_ms()).unwrap();
    let pair_id = p.id.clone();
    market::persist(
        &pool,
        market::Batch {
            assets: vec![a, b],
            pairs: vec![p],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let bybit: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/bybit-instruments.json")).unwrap();
    let (a, b, p) = parse_instrument("bybit", &bybit["result"]["list"][0], now_ms()).unwrap();
    let other = p.id.clone();
    market::persist(
        &pool,
        market::Batch {
            assets: vec![a, b],
            pairs: vec![p],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    quant::initialize(&pool, &Parameters::default())
        .await
        .unwrap();
    let now = now_ms();
    let def = orbit_core::regime::repository::definition_id(&pool, &Default::default())
        .await
        .unwrap();
    for pair in [&pair_id, &other] {
        for tf in ["1m", "5m"] {
            let step: Interval = tf.parse().unwrap();
            let close = now / step.ms() * step.ms();
            let mut o = obs(tf, close, "strong_bullish");
            o.pair = pair.clone();
            o.definition_id = def.clone();
            sqlx::query("INSERT INTO market_candles VALUES(?,?,?,1,?,?)")
                .bind(pair)
                .bind(tf)
                .bind(close - step.ms())
                .bind(now)
                .bind(r#"{"close":"120"}"#)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO regime_observations VALUES(?,?,?,?,?)")
                .bind(pair)
                .bind(tf)
                .bind(close)
                .bind(&def)
                .bind(serde_json::to_string(&o).unwrap())
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    sqlx::query("DELETE FROM quant_dirty")
        .execute(&pool)
        .await
        .unwrap();
    let mut b = book(now);
    b.bids = vec![(Amount(119.into()), Amount(10.into()))];
    b.asks = vec![(Amount(121.into()), Amount(10.into()))];
    sqlx::query("INSERT INTO market_orderbooks VALUES(?,?,?)")
        .bind(&pair_id)
        .bind(now)
        .bind(serde_json::to_string(&b).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let health = serde_json::json!({"status":"connected","ingestion_status":"success","quality_status":"valid",
        "freshness_status":"fresh","last_observation_ms":now,"stale_after_ms":180000});
    sqlx::query("INSERT INTO provider_health VALUES('binance',?)")
        .bind(r#"{"status":"starting"}"#)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO provider_health VALUES('bybit',?)")
        .bind(r#"{"status":"offline"}"#)
        .execute(&pool)
        .await
        .unwrap();
    let cfg = config();
    scanner::scan(&pool, &cfg, now).await.unwrap();
    sqlx::query("UPDATE provider_health SET payload=? WHERE provider='binance'")
        .bind(health.to_string())
        .execute(&pool)
        .await
        .unwrap();
    scanner::scan(&pool, &cfg, now + 500).await.unwrap();
    let ranked: i64 =
        sqlx::query_scalar("SELECT count(*) FROM opportunities WHERE status='ranked'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(ranked > 0);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM opportunities")
        .fetch_one(&pool)
        .await
        .unwrap();
    let snaps: i64 = sqlx::query_scalar("SELECT count(*) FROM opportunity_snapshots")
        .fetch_one(&pool)
        .await
        .unwrap();
    scanner::scan(&pool, &cfg, now + 1000).await.unwrap();
    let count2: i64 = sqlx::query_scalar("SELECT count(*) FROM opportunities")
        .fetch_one(&pool)
        .await
        .unwrap();
    let snaps2: i64 = sqlx::query_scalar("SELECT count(*) FROM opportunity_snapshots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, count2);
    assert_eq!(snaps, snaps2);
    let id: String = sqlx::query_scalar(
        "SELECT id FROM opportunities WHERE status='ranked' ORDER BY rank LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let app = router(AppState {
        pool: pool.clone(),
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: axum::http::HeaderValue::from_static("http://127.0.0.1:5173"),
        api_token: None,
    });
    for path in [
        "/api/v1/opportunities",
        "/api/v1/opportunities/rankings",
        "/api/v1/opportunities/summary",
        "/api/v1/opportunities/scanner/health",
        &format!("/api/v1/opportunities/{id}"),
        &format!("/api/v1/opportunities/{id}/history"),
    ] {
        let r = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{path}");
        let _: serde_json::Value =
            serde_json::from_slice(&to_bytes(r.into_body(), 1_000_000).await.unwrap()).unwrap();
    }
    for path in [
        "/api/v1/opportunities?min_score=101",
        "/api/v1/opportunities?category=bad",
        "/api/v1/opportunities/rankings?limit=501",
        "/api/v1/opportunities?timeframe=bad",
    ] {
        let r = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    sqlx::query("UPDATE provider_health SET payload='{}' WHERE provider='binance'")
        .execute(&pool)
        .await
        .unwrap();
    repository::rank(&pool, now + 2000).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM opportunities WHERE status='ranked'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}
