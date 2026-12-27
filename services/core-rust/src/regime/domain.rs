use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Thresholds {
    pub adx_strong: Decimal,
    pub adx_trend: Decimal,
    pub adx_range: Decimal,
    pub vol_low: Decimal,
    pub vol_high: Decimal,
    pub vol_extreme: Decimal,
    pub spread_bps: Decimal,
    pub depth_quote: Decimal,
    pub relative_volume: Decimal,
    pub persistence: usize,
}
impl Default for Thresholds {
    fn default() -> Self {
        Self {
            adx_strong: 25.into(),
            adx_trend: 20.into(),
            adx_range: 18.into(),
            vol_low: Decimal::new(5, 3),
            vol_high: Decimal::new(2, 2),
            vol_extreme: Decimal::new(5, 2),
            spread_bps: 20.into(),
            depth_quote: 10000.into(),
            relative_volume: Decimal::new(12, 1),
            persistence: 2,
        }
    }
}
impl Thresholds {
    pub fn load() -> Result<Self, String> {
        let t: Self = match std::env::var("ORBIT_REGIME_THRESHOLDS") {
            Ok(s) => serde_json::from_str(&s).map_err(|_| "invalid regime thresholds")?,
            Err(_) => Self::default(),
        };
        if t.adx_range <= Decimal::ZERO
            || t.adx_range >= t.adx_trend
            || t.adx_trend >= t.adx_strong
            || t.adx_strong > 100.into()
            || t.vol_low <= Decimal::ZERO
            || t.vol_low >= t.vol_high
            || t.vol_high >= t.vol_extreme
            || t.vol_extreme > Decimal::ONE
            || t.spread_bps <= Decimal::ZERO
            || t.depth_quote <= Decimal::ZERO
            || t.relative_volume <= Decimal::ZERO
            || !(1..=10).contains(&t.persistence)
        {
            return Err("invalid regime thresholds".into());
        }
        Ok(t)
    }
    pub fn id(&self) -> String {
        let s = serde_json::to_string(self).expect("threshold serialization");
        let h = s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        format!("r1-{h:016x}")
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Input {
    pub pair: String,
    pub timeframe: String,
    pub close_ms: i64,
    pub available_ms: i64,
    pub close: Decimal,
    pub features: std::collections::BTreeMap<String, Decimal>,
    pub quality: String,
    pub spread_bps: Option<Decimal>,
    pub depth_quote: Option<Decimal>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evidence {
    pub label: String,
    pub score: u32,
    pub supporting: Vec<String>,
    pub explanation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observation {
    pub pair: String,
    pub timeframe: String,
    pub close_ms: i64,
    pub available_ms: i64,
    pub definition_id: String,
    pub quality: String,
    pub dimensions: std::collections::BTreeMap<String, Evidence>,
    pub indicators: std::collections::BTreeMap<String, Decimal>,
    pub calculated_ms: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transition {
    pub pair: String,
    pub timeframe: String,
    pub close_ms: i64,
    pub dimension: String,
    pub from: String,
    pub to: String,
    pub definition_id: String,
}
