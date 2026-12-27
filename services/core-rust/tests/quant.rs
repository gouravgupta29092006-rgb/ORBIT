use orbit_core::{
    market::domain::*,
    quant::{calculator, indicators as ind, statistics as stats, Parameters},
};
use rust_decimal::Decimal as D;

fn d(n: i64) -> D {
    D::from(n)
}
fn near(actual: D, expected: D) {
    assert!(
        (actual - expected).abs() < D::new(1, 8),
        "{actual} != {expected}"
    );
}
fn candles(n: usize, interval: Interval) -> Vec<MarketCandle> {
    let now = now_ms();
    let step = interval.ms();
    let start = now / step * step - (n as i64 + 1) * step;
    (0..n)
        .map(|i| {
            let price = d(10 + i as i64);
            let open = start + i as i64 * step;
            MarketCandle {
                pair_id: "binance:BTCUSDT".into(),
                provider: "binance".into(),
                interval,
                open_ms: open,
                close_ms: open + step,
                open: Amount(price),
                high: Amount(price + d(1)),
                low: Amount(price - d(1)),
                close: Amount(price),
                volume: Amount(d(2)),
                quote_volume: None,
                trade_count: None,
                complete: true,
                source_ms: Some(now),
                received_ms: now,
                inserted_ms: now,
            }
        })
        .collect()
}

#[test]
fn trend_and_momentum_reference_values() {
    let close = [10, 11, 12, 13, 14, 15].map(d);
    let ema = ind::ema(&close, 3);
    assert_eq!(&ema[..3], &[None, None, Some(d(11))]);
    assert_eq!(ema[5], Some(d(14)));
    let rsi = ind::rsi(&close, 3);
    assert_eq!(rsi[2], None);
    assert_eq!(rsi[3], Some(d(100)));
    assert_eq!(ind::rsi(&[d(5); 5], 3)[3], Some(d(50)));
    assert_eq!(ind::rsi(&[d(5), d(4), d(3), d(2)], 3)[3], Some(D::ZERO));
    let mut extreme = vec![D::new(2, 8), D::new(1, 8)];
    extreme.extend((1..1000).map(D::from));
    assert!(ind::rsi(&extreme, 2)
        .last()
        .unwrap()
        .is_some_and(|v| v <= d(100)));
    let (line, signal, hist) = ind::macd(&close, 2, 3, 2);
    near(line[2].unwrap(), D::new(5, 1));
    assert!(signal[2].is_none());
    near(signal[3].unwrap(), D::new(5, 1));
    near(hist[3].unwrap(), D::ZERO);
    let c = candles(8, Interval::M1);
    assert_eq!(ind::atr(&c, 3)[2], Some(d(2)));
    assert!(ind::adx(&c, 3)[4].is_none());
    near(ind::adx(&c, 3)[5].unwrap(), d(100));
    assert_eq!(ind::adx(&candles(8, Interval::D1), 3)[5], Some(d(100)));
}

#[test]
fn rolling_and_statistical_reference_values() {
    let values = [d(1), d(2), d(3)];
    let (upper, mid, lower) = ind::bands(&values, 2).unwrap();
    assert_eq!(mid, d(2));
    // Population standard deviation is sqrt(2/3).
    near(upper, D::new(363299316, 8));
    near(lower, D::new(36700684, 8));
    near(stats::zscore(&values).unwrap(), D::new(122474487, 8));
    near(stats::mad_zscore(&values).unwrap(), D::new(67448975, 8));
    assert!(stats::zscore(&[d(2); 3]).is_none());
    assert!(stats::mad_zscore(&[d(2); 3]).is_none());
    let c = candles(3, Interval::M5);
    assert_eq!(ind::donchian(&c), Some((d(13), d(11), d(9))));
    assert_eq!(ind::vwap(&c), Some(d(11)));
    let mut zero = c.clone();
    for x in &mut zero {
        x.volume = Amount(D::ZERO);
    }
    assert!(ind::vwap(&zero).is_none());
    let vol = stats::ewma_volatility(&[d(100), d(110), d(121)], 2);
    assert!(vol[1].is_none());
    near(vol[2].unwrap(), D::new(1, 1));
}

#[test]
fn calculator_warmup_gaps_ordering_and_timeframes() {
    let p = Parameters::default();
    for interval in Interval::ALL {
        let c = candles(205, interval);
        let f = calculator::calculate(&c, &p).unwrap();
        let ema: Vec<_> = f.iter().filter(|f| f.name == "ema_200").collect();
        assert_eq!(ema[198].status, "insufficient");
        assert_eq!(ema[199].status, "complete");
        assert_eq!(ema[199].close_ms, c[199].close_ms);
        let roc = f
            .iter()
            .find(|f| f.name == "roc" && f.open_ms == c[12].open_ms)
            .unwrap();
        near(roc.value.unwrap(), d(120));
        let rv = f
            .iter()
            .find(|f| f.name == "relative_volume" && f.open_ms == c[20].open_ms)
            .unwrap();
        assert_eq!(rv.value, Some(D::ONE));
    }
    let mut c = candles(20, Interval::M1);
    c[9].complete = false;
    let f = calculator::calculate(&c, &p).unwrap();
    assert!(!f.iter().any(|f| f.open_ms == c[9].open_ms));
    assert_eq!(
        f.iter()
            .find(|f| f.name == "ema_9" && f.open_ms == c[10].open_ms)
            .unwrap()
            .status,
        "insufficient"
    );
    c.swap(0, 1);
    assert!(calculator::calculate(&c, &p).is_err());
    let mut invalid = candles(20, Interval::M1);
    invalid[10].close = Amount(D::ZERO);
    let f = calculator::calculate(&invalid, &p).unwrap();
    assert_eq!(
        f.iter()
            .find(|f| f.name == "ema_9" && f.open_ms == invalid[10].open_ms)
            .unwrap()
            .status,
        "undefined"
    );
    assert_eq!(
        f.iter()
            .find(|f| f.name == "ema_9" && f.open_ms == invalid[11].open_ms)
            .unwrap()
            .status,
        "insufficient"
    );
}

#[test]
fn trailing_seed_is_independent_of_incremental_window() {
    let p = Parameters::default();
    let mut c = candles(1010, Interval::M1);
    // A non-linear series makes seed differences observable.
    for (i, bar) in c.iter_mut().enumerate() {
        let shift = Amount(D::from((i % 7) as u64));
        bar.open.0 += shift.0;
        bar.high.0 += shift.0;
        bar.low.0 += shift.0;
        bar.close.0 += shift.0;
    }
    let full = calculator::calculate(&c, &p).unwrap();
    let window = calculator::calculate(&c[9..], &p).unwrap();
    let last = c.last().unwrap().open_ms;
    let a: Vec<_> = full.iter().filter(|f| f.open_ms == last).collect();
    let b: Vec<_> = window.iter().filter(|f| f.open_ms == last).collect();
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x.name, y.name);
        assert_eq!(x.value, y.value, "{}", x.name);
        assert_eq!(x.input_start_ms, y.input_start_ms);
        assert_eq!(x.input_count, y.input_count);
    }
}
