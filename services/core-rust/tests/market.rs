use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use orbit_core::{
    market::{
        domain::*,
        providers::{parse_candle, parse_dex, parse_instrument},
        repository::{self, Batch},
    },
    migrate, router, AppState,
};
use serde_json::Value;
use sqlx::sqlite::SqlitePoolOptions;
use tower::ServiceExt;

fn fixture(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn recorded_instruments_and_candles() {
    let binance = fixture(include_str!("fixtures/binance-instruments.json"));
    let bybit = fixture(include_str!("fixtures/bybit-instruments.json"));
    let (_, _, b) = parse_instrument("binance", &binance["symbols"][0], 1_798_098_311_000).unwrap();
    let (_, _, y) =
        parse_instrument("bybit", &bybit["result"]["list"][0], 1_798_098_311_000).unwrap();
    assert_eq!(b.id, "binance:BTCUSDT");
    assert_eq!(y.status, "trading");
    assert!(b.price_step.unwrap().positive());
    let rows = fixture(include_str!("fixtures/binance-candles.json"));
    let c = parse_candle(
        "binance",
        &b.id,
        Interval::M1,
        &rows[0],
        1_798_098_311_000,
        1_798_098_311_000,
    )
    .unwrap();
    assert!(c.complete);
    let bybit_rows = fixture(include_str!("fixtures/bybit-candles.json"));
    let c = parse_candle(
        "bybit",
        &y.id,
        Interval::M1,
        &bybit_rows["result"]["list"][0],
        bybit_rows["time"].as_i64().unwrap(),
        1_798_098_311_000,
    )
    .unwrap();
    assert!(!c.complete);
    let mut invalid = c.clone();
    invalid.high = "1".parse().unwrap();
    assert!(invalid.validate().is_err());
    assert!("0.00000000000000000000000000001".parse::<Amount>().is_err());
}

#[test]
fn recorded_dex_is_unverified_and_has_no_source_timestamp() {
    let rows = fixture(include_str!("fixtures/solana-pools.json"));
    let b = parse_dex(&rows[0], 1_798_098_311_000).unwrap();
    assert_eq!(b.pairs[0].market_type, "dex");
    assert_eq!(b.assets[0].verification, "unverified");
    assert!(b.pools[0].source_ms.is_none());
    assert!(b.tickers[0].estimated);
}

#[tokio::test]
async fn persistence_duplicates_and_api_queries() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    repository::register(&pool, "binance").await.unwrap();
    let raw = fixture(include_str!("fixtures/binance-instruments.json"));
    let (a, b, p) = parse_instrument("binance", &raw["symbols"][0], 1_798_098_311_000).unwrap();
    let rows = fixture(include_str!("fixtures/binance-candles.json"));
    let c = parse_candle(
        "binance",
        &p.id,
        Interval::M1,
        &rows[0],
        1_798_098_311_000,
        1_798_098_311_000,
    )
    .unwrap();
    let mut invalid = c.clone();
    invalid.low = "0".parse().unwrap();
    repository::persist(
        &pool,
        Batch {
            assets: vec![a, b],
            pairs: vec![p],
            candles: vec![c.clone(), c, invalid],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM market_candles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let quality: i64 = sqlx::query_scalar("SELECT count(*) FROM data_quality_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(quality, 1);
    let fk = sqlx::query(
        "INSERT INTO market_tickers(pair_id,received_ms,payload) VALUES('missing',1,'{}')",
    )
    .execute(&pool)
    .await;
    assert!(fk.is_err());
    let app = router(AppState {
        pool,
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: "http://127.0.0.1:5173".parse().unwrap(),
        api_token: None,
    });
    for (path, status) in [
        ("/api/v1/markets/pairs?limit=1", StatusCode::OK),
        ("/api/v1/markets/assets?limit=1&offset=1", StatusCode::OK),
        (
            "/api/v1/markets/candles?pair=binance:BTCUSDT&interval=1m",
            StatusCode::OK,
        ),
        (
            "/api/v1/markets/candles?interval=1m",
            StatusCode::BAD_REQUEST,
        ),
        ("/api/v1/markets/pairs?limit=201", StatusCode::BAD_REQUEST),
        ("/api/v1/markets/pairs?offset=-1", StatusCode::BAD_REQUEST),
        ("/api/v1/markets/pairs?unknown=1", StatusCode::BAD_REQUEST),
        ("/api/v1/markets/pairs/binance:BTCUSDT", StatusCode::OK),
        ("/api/v1/markets/data-quality", StatusCode::OK),
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{path}");
        if path.contains("candles?pair") || path.contains("assets?limit=1") {
            let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["data"].as_array().unwrap().len(), 1);
            if path.contains("assets?limit=1") {
                assert!(body["next_offset"].is_null());
            }
        }
    }
}

#[tokio::test]
async fn indexed_candle_history_on_representative_data() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    repository::register(&pool, "binance").await.unwrap();
    let raw = fixture(include_str!("fixtures/binance-instruments.json"));
    let (a, b, p) = parse_instrument("binance", &raw["symbols"][0], now_ms()).unwrap();
    let pair_id = p.id.clone();
    repository::persist(
        &pool,
        Batch {
            assets: vec![a, b],
            pairs: vec![p],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000) INSERT INTO market_candles(pair_id,interval,open_ms,complete,received_ms,payload) SELECT ?,'1m',i*60000,1,1,json_object('open_ms',i*60000) FROM n")
        .bind(&pair_id).execute(&pool).await.unwrap();
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as("EXPLAIN QUERY PLAN SELECT payload FROM market_candles WHERE pair_id=? AND interval=? ORDER BY open_ms DESC LIMIT 51")
        .bind(&pair_id).bind("1m").fetch_all(&pool).await.unwrap();
    assert!(plan.iter().any(|row| row.3.contains("INDEX")));
    let start = std::time::Instant::now();
    let rows = repository::list(
        &pool,
        "candles",
        &repository::Query {
            limit: 50,
            offset: 50,
            provider: None,
            pair: Some(pair_id),
            interval: Some("1m".into()),
            search: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 51);
    assert!(rows[0]["open_ms"].as_i64().unwrap() > rows[1]["open_ms"].as_i64().unwrap());
    eprintln!("5000-row candle page retrieved in {:?}", start.elapsed());
}

#[tokio::test]
async fn failed_provider_is_isolated_and_worker_stops() {
    use orbit_core::market::engine::{start, MarketConfig};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().fallback(|| async { StatusCode::BAD_REQUEST }),
        )
        .await
        .unwrap();
    });
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let cfg = MarketConfig {
        providers: ["binance".to_owned()].into_iter().collect(),
        poll_seconds: 30,
        backfill: 2,
        retention_days: 90,
        symbols: vec!["BTCUSDT".into()],
        tokens: vec![],
        intervals: vec![Interval::M1],
        binance: endpoint.clone(),
        bybit: endpoint.clone(),
        dex: endpoint,
    };
    let workers = start(pool.clone(), cfg, shutdown).await.unwrap();
    let health = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let raw: String =
                sqlx::query_scalar("SELECT payload FROM provider_health WHERE provider='binance'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            let h: Value = serde_json::from_str(&raw).unwrap();
            if h["status"] == "degraded" {
                break h;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(health["consecutive_failures"], 1);
    assert_eq!(health["network_status"], "reachable");
    assert_eq!(health["ingestion_status"], "failed");
    assert_eq!(health["quality_status"], "unknown");
    assert_eq!(health["freshness_status"], "unknown");
    let disabled: String =
        sqlx::query_scalar("SELECT payload FROM provider_health WHERE provider='bybit'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&disabled).unwrap()["status"],
        "disabled"
    );
    stop.send(true).unwrap();
    for worker in workers {
        tokio::time::timeout(std::time::Duration::from_secs(2), worker)
            .await
            .unwrap()
            .unwrap();
    }
    server.abort();
}
