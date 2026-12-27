use super::domain::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Tracker {
    stable: BTreeMap<String, (String, String, usize)>,
}
impl Tracker {
    pub fn new() -> Self {
        Self {
            stable: BTreeMap::new(),
        }
    }
    pub fn apply(&mut self, o: &mut Observation, persistence: usize) -> Vec<Transition> {
        let mut changes = Vec::new();
        for (dimension, e) in &mut o.dimensions {
            if dimension == "quality" || dimension == "liquidity" {
                continue;
            }
            let state =
                self.stable
                    .entry(dimension.clone())
                    .or_insert((e.label.clone(), String::new(), 0));
            if e.label == "insufficient_data" {
                state.1.clear();
                state.2 = 0;
                continue;
            }
            if e.label == state.0 {
                state.1.clear();
                state.2 = 0;
                continue;
            }
            if e.label == state.1 {
                state.2 += 1;
            } else {
                state.1 = e.label.clone();
                state.2 = 1;
            }
            if state.2 >= persistence {
                changes.push(Transition {
                    pair: o.pair.clone(),
                    timeframe: o.timeframe.clone(),
                    close_ms: o.close_ms,
                    dimension: dimension.clone(),
                    from: state.0.clone(),
                    to: e.label.clone(),
                    definition_id: o.definition_id.clone(),
                });
                state.0 = e.label.clone();
                state.1.clear();
                state.2 = 0;
            } else {
                e.explanation = format!(
                    "Holding previous label while candidate {} awaits persistence; {}",
                    e.label, e.explanation
                );
                e.label = state.0.clone();
                e.score = 0;
                e.supporting.clear();
            }
        }
        changes
    }
}
