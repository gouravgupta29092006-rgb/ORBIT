use orbit_core::regime::{classifier, domain::*, multitimeframe, rules, transitions::Tracker};
use rust_decimal::Decimal as D;
use std::collections::BTreeMap;

fn input() -> Input {
    let features: BTreeMap<_, _> = [
        ("ema_9", 110),
        ("ema_21", 105),
        ("ema_50", 100),
        ("ema_200", 95),
        ("adx_14", 30),
        ("macd", 2),
        ("rsi_14", 55),
        ("donchian_upper", 120),
        ("donchian_lower", 90),
        ("prev_donchian_upper", 115),
        ("prev_donchian_lower", 90),
        ("relative_volume", 1),
        ("zscore", 1),
        ("atr_14", 2),
        ("roc", 1),
        ("vwap", 110),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), D::from(v)))
    .collect();
    let mut i = Input {
        pair: "binance:BTCUSDT".into(),
        timeframe: "1h".into(),
        close_ms: 3_600_000,
        available_ms: 3_600_000,
        close: 120.into(),
        features,
        quality: "valid".into(),
        spread_bps: Some(5.into()),
        depth_quote: Some(20_000.into()),
    };
    i.features.insert("ewma_volatility".into(), D::new(2, 2));
    i
}
fn classify(i: &Input) -> BTreeMap<String, Evidence> {
    classifier::classify(i, &Thresholds::default(), &[9, 21, 50, 200], 14)
}
fn observation(i: &Input) -> Observation {
    Observation {
        pair: i.pair.clone(),
        timeframe: i.timeframe.clone(),
        close_ms: i.close_ms,
        available_ms: i.available_ms,
        definition_id: "test".into(),
        quality: i.quality.clone(),
        dimensions: classify(i),
        indicators: i.features.clone(),
        calculated_ms: i.close_ms,
    }
}
#[test]
fn directional_strength_and_ranges_are_independent() {
    let mut i = input();
    let d = classify(&i);
    assert_eq!(d["trend"].label, "strong_bullish");
    assert_eq!(d["volatility"].label, "high_volatility");
    assert_eq!(d["trend"].score, 100);
    i.features.insert("adx_14".into(), 22.into());
    assert_eq!(classify(&i)["trend"].label, "moderate_bullish");
    for (k, v) in [
        ("ema_9", 110),
        ("ema_21", 115),
        ("ema_50", 120),
        ("ema_200", 125),
        ("macd", -2),
    ] {
        i.features.insert(k.into(), v.into());
    }
    i.close = 100.into();
    i.features.insert("adx_14".into(), 30.into());
    assert_eq!(classify(&i)["trend"].label, "strong_bearish");
    i.features.insert("adx_14".into(), 16.into());
    i.features.insert("rsi_14".into(), 25.into());
    assert_eq!(classify(&i)["trend"].label, "sideways");
    assert_eq!(classify(&i)["range"].label, "mean_reverting");
    i.features.insert("adx_14".into(), 19.into());
    assert_eq!(classify(&i)["trend"].label, "weak_emerging");
    assert_eq!(
        serde_json::to_string(&classify(&i)).unwrap(),
        serde_json::to_string(&classify(&i)).unwrap()
    );
}
#[test]
fn volatility_boundaries_structure_and_liquidity() {
    let t = Thresholds::default();
    for (v, label) in [
        (D::new(5, 3), "low_volatility"),
        (D::new(1, 2), "normal_volatility"),
        (D::new(2, 2), "high_volatility"),
        (D::new(5, 2), "extreme_volatility"),
    ] {
        assert_eq!(rules::volatility(v, &t), label);
    }
    let mut i = input();
    assert_eq!(
        classify(&i)["structure"].label,
        "potential_bullish_breakout"
    );
    i.features.insert("relative_volume".into(), D::new(12, 1));
    assert_eq!(
        classify(&i)["structure"].label,
        "confirmed_bullish_breakout"
    );
    i.close = 80.into();
    assert_eq!(
        classify(&i)["structure"].label,
        "confirmed_bearish_breakout"
    );
    i.close = 100.into();
    i.features.insert("prev_macd".into(), (-1).into());
    assert_eq!(classify(&i)["structure"].label, "potential_reversal");
    i.depth_quote = Some(1.into());
    assert_eq!(classify(&i)["liquidity"].label, "low_liquidity");
    i.depth_quote = Some(20_000.into());
    i.spread_bps = Some(25.into());
    assert_eq!(classify(&i)["liquidity"].label, "abnormal_spread");
    i.spread_bps = None;
    assert_eq!(classify(&i)["liquidity"].label, "unknown_liquidity");
    i.quality = "unreliable".into();
    assert_eq!(classify(&i).len(), 1);
    i.quality = "valid".into();
    i.features.remove("ema_200");
    assert_eq!(classify(&i)["trend"].label, "insufficient_data");
}
#[test]
fn persistence_requires_consecutive_evidence_and_summary_excludes_stale() {
    let mut i = input();
    let mut tracker = Tracker::new();
    let mut first = observation(&i);
    tracker.apply(&mut first, 2);
    i.features.insert("ewma_volatility".into(), D::new(5, 2));
    i.close_ms += 3_600_000;
    let mut candidate = observation(&i);
    assert!(tracker.apply(&mut candidate, 2).is_empty());
    assert_eq!(candidate.dimensions["volatility"].label, "high_volatility");
    i.close_ms += 3_600_000;
    let mut confirmed = observation(&i);
    assert!(tracker
        .apply(&mut confirmed, 2)
        .iter()
        .any(|c| c.dimension == "volatility" && c.to == "extreme_volatility"));
    let mut short = confirmed.clone();
    short.timeframe = "1m".into();
    short.dimensions.get_mut("trend").unwrap().label = "strong_bearish".into();
    let s = multitimeframe::summarize(&[confirmed.clone(), short.clone()], i.close_ms);
    assert_eq!(s["trend_alignment"], "disagreement");
    short.close_ms -= 180_001;
    let s = multitimeframe::summarize(&[confirmed, short], i.close_ms);
    assert_eq!(s["trend_alignment"], "insufficient");
    assert_eq!(s["excluded_timeframes"][0], "1m");
}

#[tokio::test]
async fn persisted_regimes_are_idempotent_and_validated() {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use orbit_core::{
        market::{domain::now_ms, providers::parse_instrument, repository as market},
        migrate,
        quant::{repository as quant, Parameters},
        regime::repository,
        router, AppState,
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
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/binance-instruments.json")).unwrap();
    let (a, b, pair) = parse_instrument("binance", &fixture["symbols"][0], now_ms()).unwrap();
    market::persist(
        &pool,
        market::Batch {
            assets: vec![a, b],
            pairs: vec![pair],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let id = quant::initialize(&pool, &Parameters::default())
        .await
        .unwrap();
    let end = now_ms() / 60_000 * 60_000;
    let pair = "binance:BTCUSDT";
    for n in 0..4 {
        let close = end - (3 - n) * 60_000;
        sqlx::query("INSERT INTO market_candles VALUES(?,?,?,1,?,?)")
            .bind(pair)
            .bind("1m")
            .bind(close - 60_000)
            .bind(close)
            .bind(r#"{"close":"120"}"#)
            .execute(&pool)
            .await
            .unwrap();
        for (name, value) in [
            ("ema_9", "110"),
            ("ema_21", "105"),
            ("ema_50", "100"),
            ("ema_200", "95"),
            ("adx_14", "30"),
            ("macd", "2"),
            ("ewma_volatility", if n == 0 { "0.02" } else { "0.05" }),
            ("donchian_upper", "125"),
            ("donchian_lower", "90"),
            ("relative_volume", "1.3"),
        ] {
            sqlx::query("INSERT INTO quant_features VALUES(?,?,?,?,?,?,?,?,?,'complete',?,?)")
                .bind(pair)
                .bind("1m")
                .bind(&id)
                .bind(name)
                .bind(close - 60_000)
                .bind(close)
                .bind(close - 60_000)
                .bind(1_i64)
                .bind(close)
                .bind(value)
                .bind(close)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    sqlx::query("DELETE FROM quant_dirty")
        .execute(&pool)
        .await
        .unwrap();
    let t = Thresholds::default();
    repository::rebuild(&pool, pair, "1m", &t).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM regime_observations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 4);
    let transitions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM regime_transitions WHERE dimension='volatility'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(transitions, 1);
    repository::rebuild(&pool, pair, "1m", &t).await.unwrap();
    let count2: i64 = sqlx::query_scalar("SELECT count(*) FROM regime_observations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, count2);
    sqlx::query("INSERT INTO provider_health VALUES('binance',?)")
        .bind(r#"{"status":"connected","quality_status":"valid"}"#)
        .execute(&pool)
        .await
        .unwrap();
    let app = router(AppState {
        pool: pool.clone(),
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: axum::http::HeaderValue::from_static("http://127.0.0.1:5173"),
        api_token: None,
    });
    for path in [
        "/api/v1/regimes",
        "/api/v1/regimes/binance:BTCUSDT?timeframe=1m&limit=1",
        "/api/v1/regimes/binance:BTCUSDT/timeframes",
        "/api/v1/regimes/binance:BTCUSDT/transitions",
        "/api/v1/regimes/summary?pair=binance:BTCUSDT",
        "/api/v1/regimes/health",
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let _: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1_000_000).await.unwrap())
                .unwrap();
    }
    for path in [
        "/api/v1/regimes?timeframe=bad",
        "/api/v1/regimes?limit=501",
        "/api/v1/regimes?start=3&end=2",
        "/api/v1/regimes?regime_type=bad",
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    sqlx::query("UPDATE provider_health SET payload=? WHERE provider='binance'")
        .bind(r#"{"status":"connected","quality_status":"invalid"}"#)
        .execute(&pool)
        .await
        .unwrap();
    let response = app
        .oneshot(
            Request::get("/api/v1/regimes/binance:BTCUSDT?limit=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1_000_000).await.unwrap()).unwrap();
    assert_eq!(data["data"][0]["quality"], "unreliable");
    assert!(data["data"][0]["dimensions"].get("trend").is_none());
}
