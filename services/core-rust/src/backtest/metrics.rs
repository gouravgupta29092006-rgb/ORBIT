use super::domain::*;
use rust_decimal::{prelude::ToPrimitive, Decimal as D};
use serde_json::{json, Value};
pub fn calculate(initial: D, run: &Run) -> Value {
    let final_eq = run.equity.last().map_or(initial, |e| e.equity);
    let net = (final_eq - initial) / initial;
    let gross = run.trades.iter().map(|t| t.gross_pnl).sum::<D>() / initial;
    let wins: Vec<_> = run
        .trades
        .iter()
        .filter(|t| t.net_pnl > D::ZERO)
        .map(|t| t.net_pnl)
        .collect();
    let losses: Vec<_> = run
        .trades
        .iter()
        .filter(|t| t.net_pnl < D::ZERO)
        .map(|t| -t.net_pnl)
        .collect();
    let w = wins.iter().copied().sum::<D>();
    let l = losses.iter().copied().sum::<D>();
    let count = run.trades.len();
    let mut peak = D::ZERO;
    let mut peak_at = 0;
    let mut duration = 0;
    let mut dd = D::ZERO;
    for e in &run.equity {
        if e.equity >= peak {
            peak = e.equity;
            peak_at = e.at_ms;
        }
        dd = dd.max(e.drawdown);
        if e.drawdown > D::ZERO {
            duration = duration.max(e.at_ms - peak_at);
        }
    }
    let mut daily = std::collections::BTreeMap::new();
    for e in &run.equity {
        daily.insert(e.at_ms / 86_400_000, e.equity);
    }
    let mut prev = initial;
    let mut returns = Vec::new();
    for eq in daily.values() {
        if prev > D::ZERO {
            if let Some(r) = (*eq / prev - D::ONE).to_f64() {
                returns.push(r);
            }
        }
        prev = *eq;
    }
    // Only complete daily return intervals are used for annualized risk statistics.
    if !returns.is_empty() {
        returns.remove(0);
    }
    let n = returns.len();
    let mean = if n >= 2 {
        Some(returns.iter().sum::<f64>() / n as f64)
    } else {
        None
    };
    let sd = mean
        .map(|m| (returns.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt());
    let downside = if n >= 2 {
        Some((returns.iter().map(|r| r.min(0.0).powi(2)).sum::<f64>() / n as f64).sqrt())
    } else {
        None
    };
    let sharpe = mean
        .zip(sd)
        .and_then(|(m, s)| (s > 0.0).then_some(m / s * 365f64.sqrt()));
    let sortino = mean
        .zip(downside)
        .and_then(|(m, s)| (s > 0.0).then_some(m / s * 365f64.sqrt()));
    let span = run
        .equity
        .first()
        .zip(run.equity.last())
        .map_or(0, |(a, b)| b.at_ms - a.at_ms);
    let annual = if span >= 365 * 86_400_000i64 && final_eq > D::ZERO {
        (final_eq / initial)
            .to_f64()
            .map(|v| v.powf(365.0 * 86_400_000.0 / span as f64) - 1.0)
            .filter(|v| v.is_finite())
    } else {
        None
    };
    let mut sorted = returns.clone();
    sorted.sort_by(f64::total_cmp);
    let tail = if n >= 20 {
        Some(((n as f64 * 0.05).ceil() as usize).max(1))
    } else {
        None
    };
    let var = tail.map(|k| (-sorted[k - 1]).max(0.0));
    let cvar = tail.map(|k| (-sorted[..k].iter().sum::<f64>() / k as f64).max(0.0));
    json!({"initial_capital":initial,"final_equity":final_eq,"gross_return":gross,"net_return":net,
      "cumulative_return":net,"annualised_return":annual,"total_trades":count,"winning_trades":wins.len(),
      "losing_trades":losses.len(),"win_rate":if count>0{Some(D::from(wins.len() as u64)/D::from(count as u64))}else{None},
      "average_win":if !wins.is_empty(){Some(w/D::from(wins.len() as u64))}else{None},
      "average_loss":if !losses.is_empty(){Some(l/D::from(losses.len() as u64))}else{None},
      "profit_factor":if l>D::ZERO{Some(w/l)}else{None},"expectancy":if count>0{Some((w-l)/D::from(count as u64))}else{None},
      "average_holding_ms":if count>0{Some(run.trades.iter().map(|t|t.exit_ms-t.entry_ms).sum::<i64>() as f64/count as f64)}else{None},
      "fees":run.trades.iter().map(|t|t.fees).sum::<D>(),"execution_cost":run.trades.iter().map(|t|t.execution_cost).sum::<D>(),
      "max_drawdown":dd,"max_drawdown_duration_ms":duration,"daily_volatility":sd,
      "sharpe":sharpe,"sortino":sortino,"calmar":annual.zip(dd.to_f64()).and_then(|(a,d)|(d>0.0).then_some(a/d)),
      "daily_var_95":var,"daily_cvar_95":cvar,"daily_return_samples":n,
      "risk_method":"UTC daily equity returns, zero risk-free rate, 365 days; empirical 5% tail requires 20 samples"})
}
pub fn breakdown(run: &Run) -> Value {
    let mut groups = std::collections::BTreeMap::<String, (usize, D)>::new();
    for t in &run.trades {
        // UTC calendar month using civil date conversion.
        let days = t.exit_ms.div_euclid(86_400_000);
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = mp + if mp < 10 { 3 } else { -9 };
        let year = y + i64::from(month <= 2);
        for key in [
            format!("asset:{}", t.pair),
            format!("timeframe:{}", t.timeframe),
            format!("regime:{}", t.regime),
            format!("month:{year:04}-{month:02}"),
        ] {
            let e = groups.entry(key).or_insert((0, D::ZERO));
            e.0 += 1;
            e.1 += t.net_pnl;
        }
    }
    json!(groups
        .into_iter()
        .map(|(k, (n, p))| (k, json!({"trades":n,"net_pnl":p})))
        .collect::<std::collections::BTreeMap<_, _>>())
}
