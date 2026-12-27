# Opportunity discovery and ranking

ORBIT-005 scans existing completed regime observations and quantitative features. It produces research candidates only. Scores do not authorize trades. No orders, allocations, wallets or backtests are implemented.

## Detection and ranking

Trend continuation checks ordered EMAs, price, ADX, MACD, RSI, VWAP and higher-timeframe agreement. Momentum requires sustained ROC, compatible higher timeframes and non-extreme volatility. Breakouts compare completed closes against prior Donchian boundaries, with relative volume distinguishing confirmation. A return inside the prior channel marks a failed breakout. Mean reversion requires a Z-score extreme, supporting evidence and a ranging regime. Volatility expansion and contraction are observational candidates. Extreme volatility prevents qualification.

Scores combine normalized signal magnitude, indicator agreement, higher-timeframe alignment, compatibility, feasibility and risk. Default weights are 25, 15, 15, 20, 15 and 10 percent respectively. Correlated EMA and MACD checks contribute to a single agreement bucket. The risk bucket combines the regime volatility label with an ATR/price downside proxy. These values are preliminary evidence scores, not return or profit probabilities.

Expected value remains unavailable without a relevant, sufficiently large validated outcome dataset. The standalone expected-value interface calculates gross and net values from win/loss counts, average outcomes and costs. No historical outcome calibration is currently connected.

## Feasibility and provenance

A hypothetical quote notional probes REST book depth on both sides. Spread, depth-walk slippage and impact are reported in basis points. Configured fees are applied per side. Missing fees or minimum-order metadata are flagged and reduce the feasibility score. Missing, stale or dislocated books, unsupported markets, known minimum-order failures and excessive known costs reject candidates. No capital allocation is increased. Network costs are unavailable. Solana observations remain unverified and are never treated as executable liquidity.

## Configuration and operation

Set ORBIT_OPPORTUNITY_CONFIG to a partial JSON object. Supported fields are providers, assets, pairs, batch_size, max_active, interval_seconds, probe_quote, fee_bps_per_side, max_cost_bps, min_score and weights. Decimal strings are accepted. For example, {"pairs":["bybit:BTCUSDT"],"fee_bps_per_side":"10"} restricts scanning and supplies an explicitly configured fee assumption. Defaults leave fees unknown. Probe notional is in the pair's quote currency.

The scanner advances a persistent cursor through markets with current-definition regime data. Markets lacking features are counted separately. Processing is sequential and bounded by batch_size. Provider health failures do not stop other providers. A change in scoring configuration invalidates active candidates. Rejected candidates can reopen when evidence improves. Active candidates are invalidated on lost evidence, unhealthy data or a 2% adverse move from discovery price. New opposite-direction signals supersede older candidates. Duplicate exchange symbols are grouped by base symbol, category, direction and timeframe; Solana addresses remain separate.

## APIs and storage

Read-only endpoints are /api/v1/opportunities, /rankings, /summary, /scanner/health, /{id} and /{id}/history under the opportunities prefix. List filters include asset, pair, provider, category, direction, timeframe, status, min_score, start, end, limit and offset. History returns lifecycle events and ranking snapshots. Migration 0005 adds opportunities, evidence snapshots, events, scanner state and scoring configurations. The dashboard is at /opportunities.

Limitations include REST snapshot estimates, no calibrated outcomes, no network-cost feed, incomplete market coverage and symbol-based CEX exposure grouping. A healthy provider does not establish token safety. The default scanner can rank candidates with unknown fees or minimum metadata only with explicit uncertainty flags.
