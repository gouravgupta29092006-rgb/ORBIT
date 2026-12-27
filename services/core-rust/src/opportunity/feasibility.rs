use super::domain::*;
use rust_decimal::Decimal as D;

fn walk(
    levels: &[(crate::market::domain::Amount, crate::market::domain::Amount)],
    quote: D,
) -> Option<D> {
    let mut remaining = quote;
    let mut base = D::ZERO;
    for (price, qty) in levels {
        if price.0 <= D::ZERO || qty.0 < D::ZERO {
            return None;
        }
        let capacity = price.0.checked_mul(qty.0)?;
        let take = remaining.min(capacity);
        base = base.checked_add(take.checked_div(price.0)?)?;
        remaining = remaining.checked_sub(take)?;
        if remaining <= D::ZERO {
            return quote.checked_div(base);
        }
    }
    None
}
pub fn evaluate(c: &Context, config: &Config) -> Feasibility {
    let mut f = Feasibility::default();
    if !c.healthy || c.current.quality != "valid" {
        f.reasons.push("unreliable_data".into());
    }
    if c.pair.market_type != "spot" || c.pair.provider == "solana" || c.pair.status != "trading" {
        f.reasons.push("unverified_or_unsupported_execution".into());
        return f;
    }
    let step = c
        .current
        .timeframe
        .parse::<crate::market::domain::Interval>()
        .map_or(0, |v| v.ms());
    let Some(b) = c.book.as_ref().filter(|b| {
        b.pair_id == c.pair.id
            && b.provider == c.pair.provider
            && b.validate()
            && b.received_ms <= c.now
            && c.now - b.received_ms <= 60_000
            && step > 0
            && c.current.close_ms <= c.now
            && c.now - c.current.close_ms <= 3 * step
    }) else {
        f.reasons.push("missing_or_stale_book_or_candle".into());
        return f;
    };
    let bid = b.bids[0].0 .0;
    let ask = b.asks[0].0 .0;
    f.book_received_ms = Some(b.received_ms);
    let Some(mid) = ask.checked_add(bid).and_then(|v| v.checked_div(2.into())) else {
        return f;
    };
    if c.price
        .checked_sub(mid)
        .and_then(|v| v.abs().checked_div(mid))
        .is_none_or(|v| v > rust_decimal::Decimal::new(2, 2))
    {
        f.reasons.push("reference_price_dislocated".into());
        return f;
    }
    let bps = |x: D| {
        x.checked_div(mid)
            .and_then(|v| v.checked_mul(10_000.into()))
    };
    f.spread_bps = bps(ask - bid);
    let buy = walk(&b.asks, config.probe_quote);
    let sell = walk(&b.bids, config.probe_quote);
    if let Some((buy, sell)) = buy.zip(sell) {
        f.depth_sufficient = true;
        f.slippage_bps = bps((buy - ask) + (bid - sell));
        f.impact_bps = bps(buy - sell);
    } else {
        f.reasons.push("insufficient_depth".into());
    }
    f.fee_bps = config
        .fee_bps_per_side
        .and_then(|v| v.checked_mul(2.into()));
    if f.fee_bps.is_none() {
        f.reasons.push("fees_unavailable".into());
    }
    if c.pair.min_quantity.is_none() || c.pair.min_notional.is_none() {
        f.reasons.push("minimum_order_metadata_unavailable".into());
    }
    let quantity = config
        .probe_quote
        .checked_div(ask)
        .and_then(|q| match c.pair.quantity_step {
            Some(step) if step.0 > rust_decimal::Decimal::ZERO => {
                q.checked_div(step.0).map(|n| n.floor() * step.0)
            }
            _ => Some(q),
        });
    if c.pair
        .min_quantity
        .is_some_and(|q| quantity.is_none_or(|v| v < q.0))
        || c.pair.min_notional.is_some_and(|q| {
            quantity
                .and_then(|v| v.checked_mul(ask))
                .is_none_or(|v| v < q.0)
        })
    {
        f.reasons.push("below_minimum_order".into());
    }
    f.round_trip_bps = f
        .impact_bps
        .zip(f.fee_bps)
        .and_then(|(i, fee)| i.checked_add(fee));
    let known = f.impact_bps.unwrap_or(D::ZERO) + f.fee_bps.unwrap_or(D::ZERO);
    if known > config.max_cost_bps {
        f.reasons.push("cost_limit_exceeded".into());
    }
    f
}
pub fn eligible(f: &Feasibility) -> bool {
    f.depth_sufficient
        && !f.reasons.iter().any(|r| {
            !["fees_unavailable", "minimum_order_metadata_unavailable"].contains(&r.as_str())
        })
}
