use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use orbit_core::{
    market::{domain::*, providers::parse_instrument, repository as market},
    migrate,
    quant::{calculator, repository as quant, Parameters},
    router, AppState,
};
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use tower::ServiceExt;

fn candle(open: i64, now: i64, price: i64) -> MarketCandle {
    let p = Amount(rust_decimal::Decimal::from(price));
    MarketCandle {
        pair_id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        interval: Interval::M1,
        open_ms: open,
        close_ms: open + 60_000,
        open: p,
        high: p,
        low: p,
        close: p,
        volume: p,
        quote_volume: None,
        trade_count: None,
        complete: true,
        source_ms: Some(now),
        received_ms: now,
        inserted_ms: now,
    }
}
async fn insert(pool: &SqlitePool, c: &MarketCandle) {
    sqlx::query("INSERT INTO market_candles(pair_id,interval,open_ms,complete,received_ms,payload) VALUES(?,?,?,1,?,?)")
        .bind(&c.pair_id).bind(c.interval.name()).bind(c.open_ms).bind(c.received_ms)
        .bind(serde_json::to_string(c).unwrap()).execute(pool).await.unwrap();
}
async fn drain(pool: &SqlitePool, id: &str, p: &Parameters) {
    for _ in 0..50 {
        let Some(job) = quant::next_job(pool).await.unwrap() else {
            return;
        };
        let (input, future) = quant::inputs(pool, &job).await.unwrap();
        let result = calculator::calculate(&input, p).unwrap();
        quant::commit(pool, &job, id, &result, future)
            .await
            .unwrap();
    }
    panic!("queue did not drain");
}

#[tokio::test]
async fn late_candles_invalidate_and_recalculate_features_and_api() {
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
    let p = Parameters::default();
    let now = now_ms();
    let start = now / 60_000 * 60_000 - 41 * 60_000;
    let data: Vec<_> = (0..40)
        .map(|i| candle(start + i * 60_000, now, 10 + i))
        .collect();
    for (i, c) in data.iter().enumerate() {
        if i != 25 {
            insert(&pool, c).await;
        }
    }
    // Seed the queue when upgrading a database that already contains candles.
    let id = quant::initialize(&pool, &p).await.unwrap();
    drain(&pool, &id, &p).await;
    let before = quant::features(
        &pool,
        &quant::FeatureQuery {
            pair: Some("binance:BTCUSDT"),
            interval: Some("1m"),
            name: Some("ema_9"),
            start: Some(data[30].close_ms),
            end: Some(data[30].close_ms),
            as_of: None,
            limit: 10,
            indicators: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(before[0]["status"], "insufficient");
    insert(&pool, &data[25]).await;
    let hidden = quant::features(
        &pool,
        &quant::FeatureQuery {
            pair: Some("binance:BTCUSDT"),
            interval: Some("1m"),
            name: Some("ema_9"),
            start: Some(data[30].close_ms),
            end: Some(data[30].close_ms),
            as_of: None,
            limit: 10,
            indicators: false,
        },
    )
    .await
    .unwrap();
    assert!(hidden.is_empty());
    drain(&pool, &id, &p).await;
    let after = quant::features(
        &pool,
        &quant::FeatureQuery {
            pair: Some("binance:BTCUSDT"),
            interval: Some("1m"),
            name: Some("ema_9"),
            start: Some(data[30].close_ms),
            end: Some(data[30].close_ms),
            as_of: None,
            limit: 10,
            indicators: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(after[0]["status"], "complete");
    let reference = calculator::calculate(&data, &p).unwrap();
    let expected = reference
        .iter()
        .find(|f| f.name == "ema_9" && f.open_ms == data[30].open_ms)
        .unwrap();
    assert_eq!(after[0]["value"], expected.value.unwrap().to_string());
    let historical = quant::features(
        &pool,
        &quant::FeatureQuery {
            pair: Some("binance:BTCUSDT"),
            interval: Some("1m"),
            name: Some("ema_9"),
            start: None,
            end: None,
            as_of: Some(data[30].close_ms),
            limit: 10,
            indicators: false,
        },
    )
    .await
    .unwrap();
    assert!(
        historical.is_empty(),
        "backfilled data was not available at historical close"
    );
    let app = router(AppState {
        pool,
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: "http://127.0.0.1:5173".parse().unwrap(),
        api_token: None,
    });
    for (path, status) in [
        (
            "/api/v1/quant/features/binance:BTCUSDT?timeframe=1m&name=ema_9&limit=2",
            StatusCode::OK,
        ),
        (
            "/api/v1/quant/indicators?limit=501",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/v1/quant/features?timeframe=2m",
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/v1/quant/features?start=20&end=10",
            StatusCode::BAD_REQUEST,
        ),
        ("/api/v1/quant/health", StatusCode::OK),
        ("/api/v1/quant/timeframes", StatusCode::OK),
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{path}");
        if path.contains("features/binance") {
            let body = to_bytes(response.into_body(), 100_000).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["data"].as_array().unwrap().len(), 2);
            assert_eq!(value["data"][0]["candle_status"], "completed");
        }
    }
}
