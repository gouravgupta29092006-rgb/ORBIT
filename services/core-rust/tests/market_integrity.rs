use orbit_core::{
    market::{
        domain::*,
        providers::parse_instrument,
        repository::{self, Batch},
    },
    migrate,
};
use sqlx::sqlite::SqlitePoolOptions;

fn candle() -> MarketCandle {
    let now = now_ms();
    let open = now / 60_000 * 60_000 - 120_000;
    let price = "10".parse().unwrap();
    MarketCandle {
        pair_id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        interval: Interval::M1,
        open_ms: open,
        close_ms: open + 60_000,
        open: price,
        high: price,
        low: price,
        close: price,
        volume: price,
        quote_volume: None,
        trade_count: None,
        complete: true,
        source_ms: Some(now),
        received_ms: now,
        inserted_ms: now,
    }
}

#[test]
fn rejects_malformed_and_misaligned_candle_times() {
    let c = candle();
    assert!(c.validate().is_ok());
    let mut bad = c.clone();
    bad.open_ms += 1;
    bad.close_ms += 1;
    assert_eq!(bad.validate(), Err("invalid_candle_time"));
    for source in [
        None,
        Some(0),
        Some(-1),
        Some(c.open_ms - 1),
        Some(c.received_ms + MAX_CLOCK_SKEW_MS + 1),
        Some(c.received_ms - MAX_CLOCK_SKEW_MS - 1),
    ] {
        let mut bad = c.clone();
        bad.source_ms = source;
        assert!(bad.validate().is_err());
    }
    let mut bad = c.clone();
    bad.complete = false;
    assert!(bad.validate().is_err());
    let mut forming = c.clone();
    forming.source_ms = Some(forming.open_ms + 1);
    forming.complete = false;
    assert!(forming.validate().is_ok());
    forming.complete = true;
    assert!(forming.validate().is_err());
}

#[test]
fn validates_book_sides_order_attribution_and_trade_times() {
    let now = now_ms();
    let amount = |s: &str| s.parse::<Amount>().unwrap();
    let book = OrderBookSnapshot {
        pair_id: "binance:BTCUSDT".into(),
        provider: "binance".into(),
        source_ms: Some(now),
        received_ms: now,
        sequence: Some("1".into()),
        bids: vec![(amount("10"), amount("1")), (amount("9"), amount("0"))],
        asks: vec![(amount("11"), amount("1")), (amount("12"), amount("2"))],
    };
    assert!(book.validate());
    let mut bad = book.clone();
    bad.bids.clear();
    assert!(!bad.validate());
    let mut bad = book.clone();
    bad.asks.reverse();
    assert!(!bad.validate());
    let mut bad = book.clone();
    bad.bids[0].0 = amount("11");
    assert!(!bad.validate());
    let mut bad = book.clone();
    bad.asks[0].1 = amount("-1");
    assert!(!bad.validate());
    let mut bad = book.clone();
    bad.provider = "bybit".into();
    assert!(!bad.validate());
    let mut bad = book.clone();
    bad.source_ms = Some(now + MAX_CLOCK_SKEW_MS + 1);
    assert!(!bad.validate());
    let trade = MarketTrade {
        pair_id: book.pair_id,
        provider: book.provider,
        trade_id: "123".into(),
        price: amount("10"),
        quantity: amount("0"),
        source_ms: now,
        received_ms: now,
        side: None,
    };
    assert!(trade.validate());
    let mut bad = trade.clone();
    bad.trade_id = " ".into();
    assert!(!bad.validate());
    let mut bad = trade.clone();
    bad.source_ms = 0;
    assert!(!bad.validate());
    let mut bad = trade.clone();
    bad.pair_id = "bybit:BTCUSDT".into();
    assert!(!bad.validate());
    let mut bad = trade;
    bad.price = amount("0");
    assert!(!bad.validate());
}

#[tokio::test]
async fn completed_candles_are_immutable_and_late_updates_do_not_regress() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    repository::register(&pool, "binance").await.unwrap();
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/binance-instruments.json")).unwrap();
    let (a, b, p) = parse_instrument("binance", &fixture["symbols"][0], now_ms()).unwrap();
    let c = candle();
    repository::persist(
        &pool,
        Batch {
            assets: vec![a, b],
            pairs: vec![p],
            candles: vec![c.clone(), c.clone()],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let mut correction = c.clone();
    correction.volume = "20".parse().unwrap();
    correction.received_ms += 10;
    let events = repository::persist(
        &pool,
        Batch {
            candles: vec![correction],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    assert_eq!(events, 1);
    let raw: String = sqlx::query_scalar("SELECT payload FROM market_candles")
        .fetch_one(&pool)
        .await
        .unwrap();
    let stored: MarketCandle = serde_json::from_str(&raw).unwrap();
    assert!(stored.same_values(&c));
    let code: String =
        sqlx::query_scalar("SELECT json_extract(payload,'$.code') FROM data_quality_events")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(code, "completed_candle_conflict");
    let mut forming = c.clone();
    forming.open_ms += 120_000;
    forming.close_ms += 120_000;
    forming.source_ms = Some(forming.open_ms + 20);
    forming.received_ms = forming.open_ms + 20;
    forming.complete = false;
    repository::persist(
        &pool,
        Batch {
            candles: vec![forming.clone()],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let mut late = forming.clone();
    late.source_ms = Some(late.open_ms + 10);
    late.received_ms += 10;
    late.volume = "99".parse().unwrap();
    repository::persist(
        &pool,
        Batch {
            candles: vec![late],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let raw: String = sqlx::query_scalar("SELECT payload FROM market_candles WHERE open_ms=?")
        .bind(forming.open_ms)
        .fetch_one(&pool)
        .await
        .unwrap();
    let stored: MarketCandle = serde_json::from_str(&raw).unwrap();
    assert!(stored.same_values(&forming));
    let mut closed = forming.clone();
    closed.source_ms = Some(closed.close_ms);
    closed.received_ms = closed.close_ms;
    closed.complete = true;
    repository::persist(
        &pool,
        Batch {
            candles: vec![closed],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let complete: i64 = sqlx::query_scalar("SELECT complete FROM market_candles WHERE open_ms=?")
        .bind(forming.open_ms)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(complete, 1);
}

#[tokio::test]
async fn older_tickers_and_book_sequences_cannot_replace_newer_snapshots() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    repository::register(&pool, "binance").await.unwrap();
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/binance-instruments.json")).unwrap();
    let (a, b, p) = parse_instrument("binance", &fixture["symbols"][0], now_ms()).unwrap();
    let now = now_ms();
    let price: Amount = "10".parse().unwrap();
    let ticker = MarketTicker {
        pair_id: p.id.clone(),
        last: price,
        price_unit: "quote".into(),
        bid: None,
        ask: None,
        bid_quantity: None,
        ask_quantity: None,
        volume_24h: None,
        volume_unit: None,
        change_24h_fraction: None,
        high_24h: None,
        low_24h: None,
        price_usd: None,
        source_ms: Some(now),
        received_ms: now,
        inserted_ms: now,
        estimated: false,
    };
    let book = OrderBookSnapshot {
        pair_id: p.id.clone(),
        provider: "binance".into(),
        source_ms: None,
        received_ms: now,
        sequence: Some("100".into()),
        bids: vec![(price, price)],
        asks: vec![("11".parse().unwrap(), price)],
    };
    repository::persist(
        &pool,
        Batch {
            assets: vec![a, b],
            pairs: vec![p],
            tickers: vec![ticker.clone()],
            books: vec![book.clone()],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let mut old = ticker;
    old.source_ms = Some(now - 1);
    old.received_ms += 1;
    old.last = "9".parse().unwrap();
    let mut old_book = book;
    old_book.sequence = Some("99".into());
    old_book.received_ms += 1;
    repository::persist(
        &pool,
        Batch {
            tickers: vec![old],
            books: vec![old_book],
            ..Default::default()
        },
        90,
    )
    .await
    .unwrap();
    let last: String =
        sqlx::query_scalar("SELECT json_extract(payload,'$.last') FROM market_tickers")
            .fetch_one(&pool)
            .await
            .unwrap();
    let sequence: String =
        sqlx::query_scalar("SELECT json_extract(payload,'$.sequence') FROM market_orderbooks")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(last, "10");
    assert_eq!(sequence, "100");
}
