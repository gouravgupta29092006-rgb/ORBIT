use super::statistics::{deviation, mean};
use crate::market::domain::MarketCandle;
use rust_decimal::Decimal as D;

pub type Series = Vec<Option<D>>;
pub type MacdSeries = (Series, Series, Series);
// SMA seed, followed by exponential smoothing. Missing values reset the seed.
pub fn smooth(values: &[Option<D>], period: usize, alpha: D) -> Vec<Option<D>> {
    let mut out = Vec::with_capacity(values.len());
    let mut seed = Vec::new();
    let mut previous: Option<D> = None;
    for value in values {
        let next = match (*value, previous) {
            (Some(v), Some(p)) => v
                .checked_sub(p)
                .and_then(|d| d.checked_mul(alpha))
                .and_then(|d| p.checked_add(d)),
            (Some(v), None) => {
                seed.push(v);
                if seed.len() == period {
                    let m = mean(&seed);
                    seed.clear();
                    m
                } else {
                    None
                }
            }
            (None, _) => {
                seed.clear();
                None
            }
        };
        if next.is_none() && previous.is_some() {
            seed.clear();
        }
        previous = next;
        out.push(next);
    }
    out
}
pub fn ema(values: &[D], period: usize) -> Vec<Option<D>> {
    smooth(
        &values.iter().copied().map(Some).collect::<Vec<_>>(),
        period,
        D::from(2) / D::from((period + 1) as u64),
    )
}
pub fn rsi(close: &[D], period: usize) -> Vec<Option<D>> {
    let mut gains = vec![None; close.len()];
    let mut losses = gains.clone();
    for i in 1..close.len() {
        let d = close[i] - close[i - 1];
        gains[i] = Some(d.max(D::ZERO));
        losses[i] = Some((-d).max(D::ZERO));
    }
    let alpha = D::ONE / D::from(period as u64);
    smooth(&gains, period, alpha)
        .into_iter()
        .zip(smooth(&losses, period, alpha))
        .map(|(g, l)| match (g, l) {
            (Some(g), Some(l)) if g == D::ZERO && l == D::ZERO => Some(D::from(50)),
            (Some(_), Some(l)) if l == D::ZERO => Some(D::from(100)),
            // Algebraically equivalent to the RSI ratio, without dividing by
            // a potentially tiny smoothed loss.
            (Some(g), Some(l)) => Some(D::from(100) * g / (g + l)),
            _ => None,
        })
        .collect()
}
pub fn macd(close: &[D], fast: usize, slow: usize, signal: usize) -> MacdSeries {
    let line: Vec<_> = ema(close, fast)
        .into_iter()
        .zip(ema(close, slow))
        .map(|(a, b)| a.zip(b).map(|(a, b)| a - b))
        .collect();
    let sig = smooth(&line, signal, D::from(2) / D::from((signal + 1) as u64));
    let hist = line
        .iter()
        .zip(&sig)
        .map(|(a, b)| a.zip(*b).map(|(a, b)| a - b))
        .collect();
    (line, sig, hist)
}
fn true_ranges(c: &[MarketCandle]) -> Vec<D> {
    c.iter()
        .enumerate()
        .map(|(i, x)| {
            let range = x.high.0 - x.low.0;
            if i == 0 {
                range
            } else {
                range
                    .max((x.high.0 - c[i - 1].close.0).abs())
                    .max((x.low.0 - c[i - 1].close.0).abs())
            }
        })
        .collect()
}
pub fn atr(c: &[MarketCandle], period: usize) -> Vec<Option<D>> {
    smooth(
        &true_ranges(c).into_iter().map(Some).collect::<Vec<_>>(),
        period,
        D::ONE / D::from(period as u64),
    )
}
pub fn adx(c: &[MarketCandle], period: usize) -> Vec<Option<D>> {
    let tr = true_ranges(c);
    let mut ranges = vec![None; c.len()];
    let mut plus = ranges.clone();
    let mut minus = ranges.clone();
    for i in 1..c.len() {
        let up = c[i].high.0 - c[i - 1].high.0;
        let down = c[i - 1].low.0 - c[i].low.0;
        ranges[i] = Some(tr[i]);
        plus[i] = Some(if up > down && up > D::ZERO {
            up
        } else {
            D::ZERO
        });
        minus[i] = Some(if down > up && down > D::ZERO {
            down
        } else {
            D::ZERO
        });
    }
    let alpha = D::ONE / D::from(period as u64);
    let dx: Vec<_> = smooth(&ranges, period, alpha)
        .into_iter()
        .zip(smooth(&plus, period, alpha))
        .zip(smooth(&minus, period, alpha))
        .map(|((tr, p), m)| match (tr, p, m) {
            (Some(tr), Some(p), Some(m)) if tr > D::ZERO && p + m > D::ZERO => {
                Some(D::from(100) * (p - m).abs() / (p + m))
            }
            (Some(_), Some(_), Some(_)) => Some(D::ZERO),
            _ => None,
        })
        .collect();
    smooth(&dx, period, alpha)
}
pub fn bands(values: &[D], deviations: u32) -> Option<(D, D, D)> {
    let m = mean(values)?;
    let width = deviation(values)?.checked_mul(D::from(deviations))?;
    Some((m.checked_add(width)?, m, m.checked_sub(width)?))
}
pub fn donchian(c: &[MarketCandle]) -> Option<(D, D, D)> {
    let high = c.iter().map(|x| x.high.0).max()?;
    let low = c.iter().map(|x| x.low.0).min()?;
    Some((high, (high + low) / D::from(2), low))
}
// Rolling typical-price VWAP using base volume.
pub fn vwap(c: &[MarketCandle]) -> Option<D> {
    let mut pv = D::ZERO;
    let mut volume = D::ZERO;
    for x in c {
        let typical = (x.high.0 + x.low.0 + x.close.0) / D::from(3);
        pv = pv.checked_add(typical.checked_mul(x.volume.0)?)?;
        volume = volume.checked_add(x.volume.0)?;
    }
    pv.checked_div(volume)
}
