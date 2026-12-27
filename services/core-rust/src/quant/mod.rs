pub mod api;
pub mod calculator;
pub mod indicators;
pub mod repository;
pub mod service;
pub mod statistics;

use serde::{Deserialize, Serialize};

pub const VERSION: &str = "2";
pub const BLOCK: i64 = 256;
pub const CONTEXT: i64 = 1000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    pub ema: [usize; 4],
    pub rsi: usize,
    pub adx: usize,
    pub atr: usize,
    pub macd_fast: usize,
    pub macd_slow: usize,
    pub macd_signal: usize,
    pub roc: usize,
    pub volume: usize,
    pub bands: usize,
    pub band_deviations: u32,
    pub donchian: usize,
    pub vwap: usize,
    pub zscore: usize,
    pub mad: usize,
    pub ewma: usize,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            ema: [9, 21, 50, 200],
            rsi: 14,
            adx: 14,
            atr: 14,
            macd_fast: 12,
            macd_slow: 26,
            macd_signal: 9,
            roc: 12,
            volume: 20,
            bands: 20,
            band_deviations: 2,
            donchian: 20,
            vwap: 20,
            zscore: 20,
            mad: 20,
            ewma: 20,
        }
    }
}
impl Parameters {
    pub fn validate(&self) -> Result<(), String> {
        let mut periods = self.ema.to_vec();
        periods.extend([
            self.rsi,
            self.adx,
            self.atr,
            self.macd_fast,
            self.macd_slow,
            self.macd_signal,
            self.roc,
            self.volume,
            self.bands,
            self.donchian,
            self.vwap,
            self.zscore,
            self.mad,
            self.ewma,
        ]);
        if periods.iter().any(|p| !(2..=200).contains(p))
            || self.ema.windows(2).any(|w| w[0] >= w[1])
            || self.macd_fast >= self.macd_slow
            || !(1..=5).contains(&self.band_deviations)
        {
            return Err("invalid quantitative parameters".into());
        }
        Ok(())
    }
    pub fn from_env() -> Result<Self, String> {
        let p: Self = match std::env::var("ORBIT_QUANT_PARAMETERS") {
            Ok(s) => serde_json::from_str(&s).map_err(|_| "invalid ORBIT_QUANT_PARAMETERS")?,
            Err(_) => Self::default(),
        };
        p.validate()?;
        Ok(p)
    }
}
