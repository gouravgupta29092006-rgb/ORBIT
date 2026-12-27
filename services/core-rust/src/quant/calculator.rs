use super::{indicators as ind, statistics as stats, Parameters, CONTEXT};
use crate::market::domain::MarketCandle;
use rust_decimal::Decimal as D;

#[derive(Clone, Debug)]
pub struct Feature {
    pub name: String,
    pub value: Option<D>,
    pub status: &'static str,
    pub open_ms: i64,
    pub close_ms: i64,
    pub input_start_ms: i64,
    pub input_count: usize,
    pub available_ms: i64,
}

// Inputs must be ordered and belong to one pair and interval. Gaps, invalid
// values and provisional candles break the series and reset all warm-up state.
pub fn calculate(candles: &[MarketCandle], p: &Parameters) -> Result<Vec<Feature>, String> {
    p.validate()?;
    if candles.windows(2).any(|w| {
        w[0].open_ms >= w[1].open_ms
            || w[0].pair_id != w[1].pair_id
            || w[0].interval != w[1].interval
    }) {
        return Err("unordered_or_mixed_candles".into());
    }
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..=candles.len() {
        let valid = i < candles.len() && valid_input(&candles[i]);
        let gap = i > start && i < candles.len() && candles[i].open_ms != candles[i - 1].close_ms;
        if !valid || gap {
            if i > start {
                segment(&candles[start..i], p, &mut out);
            }
            if !valid && i < candles.len() && candles[i].complete {
                let c = &candles[i];
                for name in feature_names(p) {
                    out.push(Feature {
                        name,
                        value: None,
                        status: "undefined",
                        open_ms: c.open_ms,
                        close_ms: c.close_ms,
                        input_start_ms: c.open_ms,
                        input_count: 0,
                        available_ms: c.received_ms,
                    });
                }
            }
            start = if valid { i } else { i + 1 };
        }
    }
    Ok(out)
}
fn feature_names(p: &Parameters) -> Vec<String> {
    let mut names: Vec<_> = p.ema.iter().map(|n| format!("ema_{n}")).collect();
    names.extend([
        format!("rsi_{}", p.rsi),
        format!("adx_{}", p.adx),
        format!("atr_{}", p.atr),
    ]);
    names.extend(
        [
            "macd",
            "macd_signal",
            "macd_histogram",
            "ewma_volatility",
            "roc",
            "relative_volume",
            "bb_upper",
            "bb_middle",
            "bb_lower",
            "donchian_upper",
            "donchian_middle",
            "donchian_lower",
            "vwap",
            "zscore",
            "mad_zscore",
            "rolling_mean",
            "rolling_stddev",
        ]
        .map(str::to_owned),
    );
    names
}
fn valid_input(c: &MarketCandle) -> bool {
    // Bound arithmetic to the supported decimal domain. Rejected inputs
    // cannot silently influence later recursive values.
    let min = D::new(1, 8);
    let max = D::from(100_000_000u64);
    c.complete
        && c.validate().is_ok()
        && [c.open.0, c.high.0, c.low.0, c.close.0]
            .iter()
            .all(|x| *x >= min && *x <= max)
        && c.volume.0 <= D::from(1_000_000_000_000u64)
}
fn segment(c: &[MarketCandle], p: &Parameters, out: &mut Vec<Feature>) {
    let close: Vec<D> = c.iter().map(|x| x.close.0).collect();
    let volumes: Vec<D> = c.iter().map(|x| x.volume.0).collect();
    let emas: Vec<_> = p.ema.iter().map(|n| ind::ema(&close, *n)).collect();
    let rsi = ind::rsi(&close, p.rsi);
    let adx = ind::adx(c, p.adx);
    let atr = ind::atr(c, p.atr);
    let (macd, signal, hist) = ind::macd(&close, p.macd_fast, p.macd_slow, p.macd_signal);
    let ewma = stats::ewma_volatility(&close, p.ewma);
    let mut available_ms = 0;
    for (i, candle) in c.iter().enumerate() {
        available_ms = available_ms.max(candle.received_ms);
        let count = i + 1;
        let first = i.saturating_sub(CONTEXT as usize);
        // Recursive indicators use a fixed trailing seed window. This makes
        // results independent of block boundaries and incremental scheduling.
        let trailing = if first > 0 {
            let prices = &close[first..=i];
            let bars = &c[first..=i];
            let last = prices.len() - 1;
            let emas: Vec<_> = p.ema.iter().map(|n| ind::ema(prices, *n)[last]).collect();
            let (line, signal, hist) = ind::macd(prices, p.macd_fast, p.macd_slow, p.macd_signal);
            Some((
                emas,
                ind::rsi(prices, p.rsi)[last],
                ind::adx(bars, p.adx)[last],
                ind::atr(bars, p.atr)[last],
                line[last],
                signal[last],
                hist[last],
                stats::ewma_volatility(prices, p.ewma)[last],
            ))
        } else {
            None
        };
        let available_ms = if first > 0 {
            c[first..=i]
                .iter()
                .map(|x| x.received_ms)
                .max()
                .unwrap_or(available_ms)
        } else {
            available_ms
        };
        let mut add = |name: String, value: Option<D>, minimum: usize| {
            out.push(Feature {
                name,
                value,
                status: if value.is_some() {
                    "complete"
                } else if count < minimum {
                    "insufficient"
                } else {
                    "undefined"
                },
                open_ms: candle.open_ms,
                close_ms: candle.close_ms,
                input_start_ms: c[first].open_ms,
                input_count: count - first,
                available_ms,
            });
        };
        for (index, (n, series)) in p.ema.iter().zip(&emas).enumerate() {
            add(
                format!("ema_{n}"),
                trailing.as_ref().map_or(series[i], |t| t.0[index]),
                *n,
            );
        }
        add(
            format!("rsi_{}", p.rsi),
            trailing.as_ref().map_or(rsi[i], |t| t.1),
            p.rsi + 1,
        );
        add(
            format!("adx_{}", p.adx),
            trailing.as_ref().map_or(adx[i], |t| t.2),
            p.adx * 2,
        );
        add(
            format!("atr_{}", p.atr),
            trailing.as_ref().map_or(atr[i], |t| t.3),
            p.atr,
        );
        add(
            "macd".into(),
            trailing.as_ref().map_or(macd[i], |t| t.4),
            p.macd_slow,
        );
        add(
            "macd_signal".into(),
            trailing.as_ref().map_or(signal[i], |t| t.5),
            p.macd_slow + p.macd_signal - 1,
        );
        add(
            "macd_histogram".into(),
            trailing.as_ref().map_or(hist[i], |t| t.6),
            p.macd_slow + p.macd_signal - 1,
        );
        add(
            "ewma_volatility".into(),
            trailing.as_ref().map_or(ewma[i], |t| t.7),
            p.ewma + 1,
        );
        let roc = if i >= p.roc {
            close[i]
                .checked_div(close[i - p.roc])
                .and_then(|x| x.checked_sub(D::ONE))
                .and_then(|x| x.checked_mul(D::from(100)))
        } else {
            None
        };
        add("roc".into(), roc, p.roc + 1);
        let rv = if i >= p.volume {
            stats::mean(&volumes[i - p.volume..i]).and_then(|m| volumes[i].checked_div(m))
        } else {
            None
        };
        add("relative_volume".into(), rv, p.volume + 1);
        let band = if count >= p.bands {
            ind::bands(&close[count - p.bands..count], p.band_deviations)
        } else {
            None
        };
        add("bb_upper".into(), band.map(|v| v.0), p.bands);
        add("bb_middle".into(), band.map(|v| v.1), p.bands);
        add("bb_lower".into(), band.map(|v| v.2), p.bands);
        let channel = if count >= p.donchian {
            ind::donchian(&c[count - p.donchian..count])
        } else {
            None
        };
        add("donchian_upper".into(), channel.map(|v| v.0), p.donchian);
        add("donchian_middle".into(), channel.map(|v| v.1), p.donchian);
        add("donchian_lower".into(), channel.map(|v| v.2), p.donchian);
        let vwap = if count >= p.vwap {
            ind::vwap(&c[count - p.vwap..count])
        } else {
            None
        };
        add("vwap".into(), vwap, p.vwap);
        let z = if count >= p.zscore {
            stats::zscore(&close[count - p.zscore..count])
        } else {
            None
        };
        add("zscore".into(), z, p.zscore);
        let mad = if count >= p.mad {
            stats::mad_zscore(&close[count - p.mad..count])
        } else {
            None
        };
        add("mad_zscore".into(), mad, p.mad);
        let mean = if count >= p.bands {
            stats::mean(&close[count - p.bands..count])
        } else {
            None
        };
        let sd = if count >= p.bands {
            stats::deviation(&close[count - p.bands..count])
        } else {
            None
        };
        add("rolling_mean".into(), mean, p.bands);
        add("rolling_stddev".into(), sd, p.bands);
    }
}
