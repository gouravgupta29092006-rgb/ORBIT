use super::{domain::*, rules};
use std::collections::BTreeMap;

fn evidence(label: &str, checks: &[(&str, bool)]) -> Evidence {
    let supporting: Vec<String> = checks
        .iter()
        .filter(|(_, pass)| *pass)
        .map(|(s, _)| (*s).into())
        .collect();
    let score = if checks.is_empty() {
        0
    } else {
        (100 * supporting.len() / checks.len()) as u32
    };
    Evidence {
        label: label.into(),
        score,
        explanation: format!(
            "{} of {} evidence checks agree",
            supporting.len(),
            checks.len()
        ),
        supporting,
    }
}
pub fn classify(
    i: &Input,
    t: &Thresholds,
    ema_periods: &[usize; 4],
    adx_period: usize,
) -> BTreeMap<String, Evidence> {
    let mut out = BTreeMap::new();
    if i.quality != "valid" {
        out.insert("quality".into(), evidence(&i.quality, &[]));
        return out;
    }
    let f = &i.features;
    let emas: Option<Vec<_>> = ema_periods
        .iter()
        .map(|n| f.get(&format!("ema_{n}")).copied())
        .collect();
    if let (Some(emas), Some(adx), Some(macd)) =
        (emas, f.get(&format!("adx_{adx_period}")), f.get("macd"))
    {
        let label = rules::trend(i.close, &emas, *adx, *macd, t);
        let bull = label.contains("bullish");
        let bear = label.contains("bearish");
        let checks = [
            (
                "EMA ordering",
                if bear {
                    emas.windows(2).all(|w| w[0] < w[1])
                } else {
                    emas.windows(2).all(|w| w[0] > w[1])
                },
            ),
            (
                "Price relative to fast EMA",
                if bear {
                    i.close < emas[0]
                } else {
                    i.close > emas[0]
                },
            ),
            (
                "MACD direction",
                if bear {
                    *macd < 0.into()
                } else {
                    *macd > 0.into()
                },
            ),
            ("ADX trend threshold", *adx >= t.adx_trend),
            (
                "ROC direction",
                f.get("roc")
                    .is_some_and(|v| if bear { *v < 0.into() } else { *v > 0.into() }),
            ),
            (
                "Price relative to VWAP",
                f.get("vwap")
                    .is_some_and(|v| if bear { i.close < *v } else { i.close > *v }),
            ),
            (
                "RSI direction",
                f.get("rsi_14")
                    .is_some_and(|v| if bear { *v < 50.into() } else { *v > 50.into() }),
            ),
        ];
        let checks = if label == "sideways" {
            vec![
                ("ADX range threshold", *adx <= t.adx_range),
                (
                    "Mixed EMA ordering",
                    !emas.windows(2).all(|w| w[0] > w[1]) && !emas.windows(2).all(|w| w[0] < w[1]),
                ),
                (
                    "Price within Bollinger bands",
                    f.get("bb_lower")
                        .zip(f.get("bb_upper"))
                        .is_some_and(|(lo, hi)| i.close >= *lo && i.close <= *hi),
                ),
            ]
        } else {
            checks.to_vec()
        };
        let mut e = evidence(label, &checks);
        if !bull && !bear && label == "weak_emerging" {
            e.explanation = "Trend evidence does not meet directional thresholds".into();
        }
        out.insert("trend".into(), e);
        if label == "sideways"
            && f.get("zscore")
                .is_some_and(|z| z.abs() >= rust_decimal::Decimal::ONE)
            && f.get("rsi_14")
                .is_some_and(|r| *r < 30.into() || *r > 70.into())
        {
            out.insert(
                "range".into(),
                evidence(
                    "mean_reverting",
                    &[
                        ("Low ADX", true),
                        ("Extreme Z-score", true),
                        ("RSI extreme", true),
                    ],
                ),
            );
        } else if label == "sideways" {
            out.insert("range".into(), evidence("ranging", &[("Low ADX", true)]));
        } else {
            out.insert(
                "range".into(),
                evidence("not_ranging", &[("Directional ADX", *adx > t.adx_range)]),
            );
        }
    } else {
        out.insert("trend".into(), evidence("insufficient_data", &[]));
    }
    if let Some(v) = f.get("ewma_volatility") {
        let label = rules::volatility(*v, t);
        let atr = f
            .iter()
            .find(|(k, _)| k.starts_with("atr_"))
            .map(|(_, v)| *v);
        let atr_label = atr
            .and_then(|a| a.checked_div(i.close))
            .map(|v| rules::volatility(v, t));
        out.insert(
            "volatility".into(),
            evidence(
                label,
                &[
                    ("EWMA threshold match", true),
                    ("ATR percentage agreement", atr_label == Some(label)),
                ],
            ),
        );
    } else {
        out.insert("volatility".into(), evidence("insufficient_data", &[]));
    }
    let label = if f.contains_key("prev_donchian_upper") && f.contains_key("prev_donchian_lower") {
        rules::structure(i, t)
    } else {
        "insufficient_data"
    };
    let checks = [
        ("Prior channel crossed", label.contains("breakout")),
        (
            "Relative volume confirmation",
            label.starts_with("confirmed"),
        ),
        ("MACD sign change", label == "potential_reversal"),
    ];
    out.insert("structure".into(), evidence(label, &checks));
    out.insert(
        "liquidity".into(),
        evidence(
            rules::liquidity(i, t),
            &[
                ("Spread observed", i.spread_bps.is_some()),
                ("Depth observed", i.depth_quote.is_some()),
            ],
        ),
    );
    out.insert(
        "quality".into(),
        evidence("valid", &[("Completed validated features", true)]),
    );
    out
}
