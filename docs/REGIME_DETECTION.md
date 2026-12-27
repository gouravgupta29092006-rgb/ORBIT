# Market regime detection

The Rust core classifies completed ORBIT-003 features independently for each pair and each of 1m, 5m, 15m, 1h, 4h and 1d. Labels describe observations and do not authorize trades.

## Rules and evidence

- Trend uses ordered EMAs, price relative to the fast EMA, MACD direction and ADX. Default ADX thresholds are 18 for range and 20 and 25 for moderate and strong directional trends. Other cases are weak/emerging or sideways.
- Range uses low ADX, with RSI and Z-score extremes identifying descriptive mean-reverting conditions. Bollinger band containment contributes to range evidence.
- Volatility uses per-candle EWMA return volatility. Default boundaries are 0.005, 0.02 and 0.05. ATR divided by close provides an independent evidence check.
- Structure compares the completed close with the previous completed Donchian channel. Relative volume at or above 1.2 confirms a crossing. A MACD sign change without a channel crossing indicates a potential reversal.
- Liquidity uses a validated REST snapshot available by the candle close. Spread is measured in basis points and depth is the smaller of bid and ask quote totals. Default limits are 20 bps and 10,000 quote units. Missing snapshots produce unknown liquidity. Quote units are not converted to USD.
- Evidence scores are the percentage of explicitly listed checks that agree. Missing checks do not count as agreement. Scores describe evidence strength and are not calibrated probabilities. Trend evidence also considers ROC, VWAP and RSI.

Thresholds can be overridden with a partial JSON object in ORBIT_REGIME_THRESHOLDS. Decimal strings are accepted. The engine validates ordering and ranges on startup. The persistence setting defaults to two consecutive observations. During a pending change the previous label is held with zero evidence score until confirmation. Quality and liquidity update immediately.

## Timing and storage

Only completed candles and complete feature values available at calculation time are read. Prior channels and MACD require contiguous candles. A gap resets transition tracking. Quality events and snapshots are restricted to observations available by the relevant close. Current API responses also require fresh, successful provider ingestion. Stale observations are excluded from multi-timeframe summaries.

Migration 0004 adds regime observations, transitions and run state. Writes are transactional. Definition identifiers include both threshold and active quantitative definition identifiers. The worker checks groups every 20 seconds and replays the most recent 101 completed feature timestamps when inputs change. Historical observations before that window remain stored.

## Read-only API

- GET /api/v1/regimes
- GET /api/v1/regimes/{pair_id}
- GET /api/v1/regimes/{pair_id}/timeframes
- GET /api/v1/regimes/{pair_id}/transitions
- GET /api/v1/regimes/summary?pair=binance:BTCUSDT
- GET /api/v1/regimes/{pair_id}/summary
- GET /api/v1/regimes/health

Observation and transition queries accept timeframe, regime_type (dimension), start, end and limit. Times are Unix milliseconds and limits range from 1 to 500. The list also accepts pair. Summary accepts pair, timeframe, start, end and limit (1 to 6) on the summary route. Historical end filters exclude observations whose features were available later. The dashboard is at /regimes.

## Limitations

Only the latest REST book snapshot is stored, so historical liquidity is often unknown. No sequenced book or independently verified Solana liquidity is inferred. Provider health is provider-wide and can suppress otherwise valid pair classifications. Corrections older than the replay window are not automatically reflected in older regime records. The group scan is capped at 1,000 pair/timeframe groups. Thresholds are configurable descriptive defaults and have not been statistically calibrated.
