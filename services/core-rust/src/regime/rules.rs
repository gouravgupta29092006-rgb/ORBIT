use super::domain::{Input, Thresholds};
use rust_decimal::Decimal as D;

pub fn liquidity(i: &Input, t: &Thresholds) -> &'static str {
    if i.depth_quote.is_some_and(|x| x < t.depth_quote) {
        "low_liquidity"
    } else if i.spread_bps.is_some_and(|x| x > t.spread_bps) {
        "abnormal_spread"
    } else if i.spread_bps.is_none() || i.depth_quote.is_none() {
        "unknown_liquidity"
    } else {
        "adequate_liquidity"
    }
}
pub fn volatility(v: D, t: &Thresholds) -> &'static str {
    if v >= t.vol_extreme {
        "extreme_volatility"
    } else if v >= t.vol_high {
        "high_volatility"
    } else if v <= t.vol_low {
        "low_volatility"
    } else {
        "normal_volatility"
    }
}
pub fn trend(close: D, ema: &[D], adx: D, macd: D, t: &Thresholds) -> &'static str {
    let bull = ema.windows(2).all(|w| w[0] > w[1]) && close > ema[0] && macd > D::ZERO;
    let bear = ema.windows(2).all(|w| w[0] < w[1]) && close < ema[0] && macd < D::ZERO;
    if bull && adx >= t.adx_strong {
        "strong_bullish"
    } else if bear && adx >= t.adx_strong {
        "strong_bearish"
    } else if bull && adx >= t.adx_trend {
        "moderate_bullish"
    } else if bear && adx >= t.adx_trend {
        "moderate_bearish"
    } else if adx <= t.adx_range {
        "sideways"
    } else {
        "weak_emerging"
    }
}
pub fn structure(i: &Input, t: &Thresholds) -> &'static str {
    let f = &i.features;
    let get = |k: &str| f.get(k).copied();
    let up = get("prev_donchian_upper").is_some_and(|x| i.close > x);
    let down = get("prev_donchian_lower").is_some_and(|x| i.close < x);
    let volume = get("relative_volume").is_some_and(|v| v >= t.relative_volume);
    if up && volume {
        "confirmed_bullish_breakout"
    } else if down && volume {
        "confirmed_bearish_breakout"
    } else if up {
        "potential_bullish_breakout"
    } else if down {
        "potential_bearish_breakout"
    } else if get("prev_macd")
        .zip(get("macd"))
        .is_some_and(|(a, b)| (a > D::ZERO && b < D::ZERO) || (a < D::ZERO && b > D::ZERO))
    {
        "potential_reversal"
    } else {
        "no_structure_signal"
    }
}
