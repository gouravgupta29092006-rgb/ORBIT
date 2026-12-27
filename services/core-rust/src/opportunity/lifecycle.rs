use super::domain::*;
pub fn initial(
    mut o: Opportunity,
    qualifies: bool,
) -> (Opportunity, Vec<(Option<String>, String, String)>) {
    let events = vec![
        (None, "discovered".into(), "signal_detected".into()),
        (
            Some("discovered".into()),
            "evaluating".into(),
            "evaluation_started".into(),
        ),
        (
            Some("evaluating".into()),
            if qualifies { "qualifying" } else { "rejected" }.into(),
            if qualifies {
                "eligible_for_ranking"
            } else {
                "eligibility_failed"
            }
            .into(),
        ),
    ];
    o.status = if qualifies { "qualifying" } else { "rejected" }.into();
    (o, events)
}
pub fn terminal(status: &str) -> bool {
    matches!(
        status,
        "rejected" | "expired" | "invalidated" | "superseded"
    )
}
pub fn qualify(s: &Signal, f: &Feasibility, score: &Score, c: &Config) -> Vec<String> {
    let mut reasons = Vec::new();
    if !s.compatible {
        reasons.push(format!("incompatible_{}", s.stage));
    }
    if !super::feasibility::eligible(f) {
        reasons.extend(f.reasons.iter().cloned());
    }
    if score.preliminary < c.min_score {
        reasons.push("below_minimum_score".into());
    }
    reasons
}
