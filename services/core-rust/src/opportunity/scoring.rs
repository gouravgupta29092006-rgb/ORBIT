use super::{domain::*, feasibility};
use rust_decimal::{prelude::ToPrimitive, Decimal};

pub fn score(c: &Context, s: &Signal, f: &Feasibility, config: &Config) -> Score {
    let mut uncertainty = Vec::new();
    // Magnitude and agreement are separate buckets. Agreement counts detector checks once.
    let agreement = s.agreement.min(100);
    let alignment = if s.direction == Direction::Observational || c.higher.is_empty() {
        0
    } else {
        (100 * c
            .higher
            .iter()
            .filter(|o| {
                o.quality == "valid"
                    && o.dimensions
                        .get("trend")
                        .is_some_and(|e| e.label.contains(s.direction.name()))
            })
            .count()
            / c.higher.len()) as u32
    };
    let compatibility = if s.compatible { 100 } else { 0 };
    let liquidity = if feasibility::eligible(f) {
        if f.round_trip_bps.is_some() && f.reasons.is_empty() {
            100
        } else {
            50
        }
    } else {
        0
    };
    let regime_risk = match c
        .current
        .dimensions
        .get("volatility")
        .map(|v| v.label.as_str())
    {
        Some("low_volatility") => 80,
        Some("normal_volatility") => 100,
        Some("high_volatility") => 40,
        _ => 0,
    };
    let atr_fraction = c
        .current
        .indicators
        .iter()
        .find(|(k, _)| k.starts_with("atr_"))
        .and_then(|(_, v)| v.checked_div(c.price));
    let downside_score = atr_fraction
        .and_then(|v| v.checked_div(Decimal::new(5, 2)))
        .map(|v| (Decimal::ONE - v.clamp(Decimal::ZERO, Decimal::ONE)) * Decimal::from(100))
        .and_then(|v| v.to_u32())
        .unwrap_or(0);
    let risk = (regime_risk + downside_score) / 2;
    let components: std::collections::BTreeMap<_, _> = [
        ("signal", s.strength),
        ("agreement", agreement),
        ("alignment", alignment),
        ("compatibility", compatibility),
        ("feasibility", liquidity),
        ("risk", risk),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let values = [
        s.strength,
        agreement,
        alignment,
        compatibility,
        liquidity,
        risk,
    ];
    let preliminary = values
        .iter()
        .zip(config.weights)
        .map(|(v, w)| v * w)
        .sum::<u32>()
        / 100;
    uncertainty.extend(
        f.reasons
            .iter()
            .filter(|r| r.contains("unavailable"))
            .cloned(),
    );
    if alignment == 0 {
        uncertainty.push("higher_timeframe_alignment_missing".into());
    }
    uncertainty.push("outcome_calibration_unavailable".into());
    Score {
        preliminary,
        evidence_strength: s.agreement,
        components,
        uncertainty,
    }
}
pub fn rank(rows: &mut [Opportunity]) {
    rows.sort_by(|a, b| {
        b.score
            .preliminary
            .cmp(&a.score.preliminary)
            .then_with(|| a.id.cmp(&b.id))
    });
}
