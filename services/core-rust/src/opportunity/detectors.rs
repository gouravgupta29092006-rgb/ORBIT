use super::domain::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal as D;
use std::collections::BTreeMap;

fn direction(label: &str) -> Option<Direction> {
    if label.contains("bullish") {
        Some(Direction::Bullish)
    } else if label.contains("bearish") {
        Some(Direction::Bearish)
    } else {
        None
    }
}
fn aligned(c: &Context, d: Direction) -> bool {
    let matching = c
        .higher
        .iter()
        .filter(|o| {
            o.quality == "valid"
                && o.dimensions.get("trend").and_then(|e| direction(&e.label)) == Some(d)
        })
        .count();
    matching > 0 && matching * 2 > c.higher.len()
}
fn signal(
    c: &Context,
    category: Category,
    d: Direction,
    stage: &str,
    checks: &[bool],
    compatible: bool,
) -> Signal {
    let agreement = if checks.is_empty() {
        0
    } else {
        (100 * checks.iter().filter(|v| **v).count() / checks.len()) as u32
    };
    let f = &c.current.indicators;
    let magnitude = match category {
        Category::Trend => f
            .iter()
            .find(|(k, _)| k.starts_with("adx_"))
            .and_then(|(_, v)| v.checked_div(40.into())),
        Category::Momentum => f.get("roc").and_then(|v| v.abs().checked_div(2.into())),
        Category::Breakout => {
            let boundary = if d == Direction::Bullish {
                f.get("prev_donchian_upper")
            } else {
                f.get("prev_donchian_lower")
            };
            let atr = f
                .iter()
                .find(|(k, _)| k.starts_with("atr_"))
                .map(|(_, v)| *v);
            boundary
                .zip(atr)
                .and_then(|(b, a)| (c.price - *b).abs().checked_div(a))
        }
        Category::MeanReversion => f.get("zscore").and_then(|v| v.abs().checked_div(3.into())),
        Category::Volatility => f
            .get("ewma_volatility")
            .zip(
                c.previous
                    .as_ref()
                    .and_then(|o| o.indicators.get("ewma_volatility")),
            )
            .and_then(|(v, p)| v.checked_div(*p))
            .map(|r| if r >= D::ONE { r - D::ONE } else { D::ONE - r }),
    };
    let strength = magnitude
        .unwrap_or_default()
        .clamp(D::ZERO, D::ONE)
        .checked_mul(100.into())
        .and_then(|v| v.to_u32())
        .unwrap_or(0);
    let evidence: BTreeMap<_, _> = c
        .current
        .indicators
        .iter()
        .filter(|(k, _)| {
            k.starts_with("ema_")
                || k.starts_with("adx_")
                || k.starts_with("atr_")
                || [
                    "rsi_14",
                    "macd",
                    "macd_histogram",
                    "roc",
                    "relative_volume",
                    "vwap",
                    "zscore",
                    "mad_zscore",
                    "bb_upper",
                    "bb_lower",
                    "bb_middle",
                    "donchian_upper",
                    "donchian_lower",
                    "prev_donchian_upper",
                    "prev_donchian_lower",
                    "ewma_volatility",
                ]
                .contains(&k.as_str())
        })
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    Signal {
        category,
        direction: d,
        stage: stage.into(),
        evidence,
        strength,
        agreement,
        compatible,
    }
}
pub fn detect(c: &Context) -> Vec<Signal> {
    if c.current.quality != "valid" || c.price <= D::ZERO {
        return vec![];
    }
    let f = &c.current.indicators;
    let get = |k: &str| f.get(k).copied();
    let prev = |k: &str| {
        c.previous
            .as_ref()
            .and_then(|o| o.indicators.get(k))
            .copied()
    };
    let label = |k: &str| c.current.dimensions.get(k).map_or("", |e| e.label.as_str());
    let mut out = Vec::new();
    let adx = f
        .iter()
        .find(|(k, _)| k.starts_with("adx_"))
        .map(|(_, v)| *v);
    let macd = get("macd");
    let rsi = get("rsi_14");
    let vwap = get("vwap");
    let roc = get("roc");
    let volume = get("relative_volume");
    let vol = get("ewma_volatility");
    if let Some(d) = direction(label("trend")) {
        let bull = d == Direction::Bullish;
        let mut emas: Vec<_> = f
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix("ema_")
                    .and_then(|p| p.parse::<usize>().ok())
                    .map(|p| (p, *v))
            })
            .collect();
        emas.sort_by_key(|(p, _)| *p);
        let ordered = emas.len() == 4
            && emas.windows(2).all(|w| {
                if bull {
                    w[0].1 > w[1].1
                } else {
                    w[0].1 < w[1].1
                }
            });
        let price_direction =
            emas.first()
                .is_some_and(|(_, v)| if bull { c.price > *v } else { c.price < *v });
        let checks = [
            ordered,
            price_direction,
            adx.is_some_and(|v| v >= 20.into()),
            macd.is_some_and(|v| if bull { v > D::ZERO } else { v < D::ZERO }),
            rsi.is_some_and(|v| if bull { v > 50.into() } else { v < 50.into() }),
            vwap.is_some_and(|v| if bull { c.price > v } else { c.price < v }),
        ];
        out.push(signal(
            c,
            Category::Trend,
            d,
            "continuation",
            &checks,
            ordered
                && price_direction
                && adx.is_some_and(|v| v >= 20.into())
                && macd.is_some_and(|v| if bull { v > D::ZERO } else { v < D::ZERO })
                && aligned(c, d),
        ));
    }
    if let Some(r) = roc.filter(|r| r.abs() >= D::new(5, 1)) {
        let d = if r > D::ZERO {
            Direction::Bullish
        } else {
            Direction::Bearish
        };
        let bull = d == Direction::Bullish;
        let sustained = prev("roc").is_some_and(|p| {
            if bull {
                p >= D::new(5, 1)
            } else {
                p <= -D::new(5, 1)
            }
        });
        let normal = vol.is_some_and(|v| v < D::new(5, 2));
        let checks = [
            sustained,
            volume.is_some_and(|v| v >= D::new(12, 1)),
            get("macd_histogram").is_some_and(|v| if bull { v > D::ZERO } else { v < D::ZERO }),
            rsi.is_some_and(|v| if bull { v > 50.into() } else { v < 50.into() }),
            vol.and_then(|v| r.abs().checked_div(v * D::from(100)))
                .is_some_and(|v| v >= D::ONE),
        ];
        out.push(signal(
            c,
            Category::Momentum,
            d,
            if sustained { "sustained" } else { "sudden" },
            &checks,
            sustained && normal && aligned(c, d),
        ));
    }
    let up = get("prev_donchian_upper").is_some_and(|v| c.price > v);
    let down = get("prev_donchian_lower").is_some_and(|v| c.price < v);
    let prev_structure = c
        .previous
        .as_ref()
        .and_then(|o| o.dimensions.get("structure"))
        .map_or("", |e| e.label.as_str());
    let failed = if prev_structure.contains("bullish_breakout") && !up {
        Some(Direction::Bullish)
    } else if prev_structure.contains("bearish_breakout") && !down {
        Some(Direction::Bearish)
    } else {
        None
    };
    if let Some(d) = failed {
        out.push(signal(
            c,
            Category::Breakout,
            d,
            "failed_breakout",
            &[false],
            false,
        ));
    } else if up || down {
        let d = if up {
            Direction::Bullish
        } else {
            Direction::Bearish
        };
        let confirmed = volume.is_some_and(|v| v >= D::new(12, 1));
        let band_expansion = get("bb_upper")
            .zip(get("bb_lower"))
            .zip(prev("bb_upper").zip(prev("bb_lower")))
            .is_some_and(|((u, l), (pu, pl))| u - l > pu - pl);
        let atr = f
            .iter()
            .find(|(k, _)| k.starts_with("atr_"))
            .map(|(_, v)| *v);
        let prev_atr = c.previous.as_ref().and_then(|o| {
            o.indicators
                .iter()
                .find(|(k, _)| k.starts_with("atr_"))
                .map(|(_, v)| *v)
        });
        let checks = [
            confirmed,
            band_expansion,
            atr.zip(prev_atr).is_some_and(|(a, b)| a > b),
            adx.zip(
                f.keys()
                    .find(|k| k.starts_with("adx_"))
                    .and_then(|k| prev(k)),
            )
            .is_some_and(|(a, b)| a > b),
        ];
        out.push(signal(
            c,
            Category::Breakout,
            d,
            if confirmed {
                "confirmed_breakout"
            } else {
                "potential_breakout"
            },
            &checks,
            confirmed,
        ));
    }
    let extreme = get("zscore").is_some_and(|v| v.abs() >= D::from(2));
    if extreme {
        let z = get("zscore").unwrap_or_default();
        let d = if z > D::ZERO {
            Direction::Bearish
        } else {
            Direction::Bullish
        };
        let band = get("bb_upper").zip(get("bb_lower")).is_some_and(|(u, l)| {
            if d == Direction::Bearish {
                c.price >= u
            } else {
                c.price <= l
            }
        });
        let checks = [
            band,
            get("mad_zscore").is_some_and(|v| v.abs() >= D::from(2)),
            rsi.is_some_and(|v| {
                if d == Direction::Bearish {
                    v >= 70.into()
                } else {
                    v <= 30.into()
                }
            }),
            vwap.is_some_and(|v| {
                if d == Direction::Bearish {
                    c.price > v
                } else {
                    c.price < v
                }
            }),
        ];
        let suitable = label("trend") == "sideways"
            && label("volatility") != "extreme_volatility"
            && adx.is_some_and(|v| v <= 18.into())
            && checks.iter().filter(|v| **v).count() >= 2;
        out.push(signal(
            c,
            Category::MeanReversion,
            d,
            "range_deviation",
            &checks,
            suitable,
        ));
    }
    if let Some((v, p)) = vol
        .zip(prev("ewma_volatility"))
        .filter(|(_, p)| *p > D::ZERO)
    {
        let ratio = v / p;
        if ratio >= D::new(15, 1) || ratio <= D::new(67, 2) {
            let suitable = label("volatility") != "extreme_volatility";
            out.push(signal(
                c,
                Category::Volatility,
                Direction::Observational,
                if ratio >= D::new(15, 1) {
                    "expansion"
                } else {
                    "contraction"
                },
                &[true, suitable],
                suitable,
            ));
        }
    }
    out
}
