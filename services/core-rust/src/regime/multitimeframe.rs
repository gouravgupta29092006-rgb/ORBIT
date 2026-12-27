use super::domain::Observation;
use serde_json::{json, Value};
pub fn summarize(rows: &[Observation], at: i64) -> Value {
    let mut usable = Vec::new();
    let mut excluded = Vec::new();
    for o in rows {
        let step = match o.timeframe.as_str() {
            "1m" => 60000,
            "5m" => 300000,
            "15m" => 900000,
            "1h" => 3600000,
            "4h" => 14400000,
            "1d" => 86400000,
            _ => 0,
        };
        if step == 0
            || o.close_ms > at
            || at - o.close_ms > 3 * step
            || o.quality != "valid"
            || o.available_ms > at
        {
            excluded.push(o.timeframe.clone());
        } else {
            usable.push(o);
        }
    }
    let direction = |o: &Observation| {
        o.dimensions
            .get("trend")
            .map(|e| {
                if e.label.contains("bullish") {
                    "bullish"
                } else if e.label.contains("bearish") {
                    "bearish"
                } else {
                    "neutral"
                }
            })
            .unwrap_or("unknown")
    };
    let directions: Vec<_> = usable.iter().map(|o| direction(o)).collect();
    let vols: Vec<_> = usable
        .iter()
        .filter_map(|o| o.dimensions.get("volatility").map(|e| e.label.as_str()))
        .collect();
    let disagree = |v: &[&str]| v.windows(2).any(|w| w[0] != w[1]);
    let short: Vec<_> = usable
        .iter()
        .filter(|o| matches!(o.timeframe.as_str(), "1m" | "5m" | "15m"))
        .map(|o| json!({"timeframe":o.timeframe,"trend":direction(o)}))
        .collect();
    let long: Vec<_> = usable
        .iter()
        .filter(|o| matches!(o.timeframe.as_str(), "1h" | "4h" | "1d"))
        .map(|o| json!({"timeframe":o.timeframe,"trend":direction(o)}))
        .collect();
    json!({"trend_alignment":if directions.len()<2 {"insufficient"} else if disagree(&directions) {"disagreement"} else {"aligned"},
      "volatility_disagreement":if vols.len()<2 {None} else {Some(disagree(&vols))},
      "short_term":short,"long_term":long,"excluded_timeframes":excluded})
}
