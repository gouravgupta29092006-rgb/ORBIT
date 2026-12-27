# ORBIT-006

Historical strategy research is implemented in the Rust core and exposed in Strategy Lab and Backtesting. No live orders, wallets or exchange credentials are used.

## Implementation

- Load bounded Binance and Bybit spot candle series from SQLite, assess coverage and reconstruct quantitative features and regimes chronologically using the existing engines and opportunity detectors.
- Test versioned trend, momentum, breakout, mean-reversion and volatility baselines. Configuration changes create distinct immutable snapshots.
- Simulate market and limit orders, delay, spread, fees, slippage, impact, volume caps, stops, take profits, trailing exits and holding limits. Track decimal cash, positions, exposure, reserve and loss limits.
- Calculate return, trade and risk metrics, regime/asset/timeframe/month breakdowns, chronological splits, expanding walk-forward windows, embargoes, stop sensitivity and cost stress.
- Persist snapshots and results transactionally in migration 0006. Interrupted jobs are marked failed on restart. Identical snapshots reuse an experiment ID.
- The API is under `/api/v1/backtests`. POST requires the existing `ORBIT_API_TOKEN` (at least 32 bytes) configured when starting the core. Enter it in the simulation form. The browser keeps it only for submission. Read endpoints expose results on loopback.

## Data and execution limitations

The local database contained BTCUSDT and ETHUSDT for both providers, with about 500 complete 1h, 4h and 1d candles per pair and shorter intraday histories. Most historical candles were received more than five seconds after close. Strict runs exclude late observations. The optional backfill assumption models publication at the configured lag and prevents validated status.

The fixed universe may have survivorship bias. Current metadata does not establish historical listing membership. Solana is excluded because verified historical swap and liquidity evidence is unavailable. OHLCV cannot establish queue position, spread, intrabar ordering or historical executable depth. Stops take precedence when both stop and target are touched, and limit touches are evaluated at bar close. Costs and minimums are user assumptions. Correlation limits use up to 60 aligned closed-bar returns and require at least 20 observations; unavailable correlations are counted and do not enforce a correlation limit.

Statistical criteria can pass without verified execution evidence. The overall result still requires further testing. Undefined metrics remain unavailable. Historical results do not establish future profitability.

## Verification

- `cmd /c scripts\\test.bat` passed 42 Rust, 2 Python API, 4 lifecycle and 13 React tests, formatting, Clippy, Ruff, TypeScript, ESLint and the production build.
- `cargo build --locked --workspace` passed using the workspace GNU toolchain.
- `services/ai-python/.venv/Scripts/python.exe scripts/tests/smoke_windows.py` passed startup failure cleanup, endpoints, proxy, CORS, authentication, SQLite and stop checks.
- An isolated core using a temporary database copy completed a 48-hour Bybit BTCUSDT breakout simulation with assumed publication times, 48/48 candles, one trade and nine validation windows. Its status was `insufficient_sample`.

Review this milestone before approving ORBIT-007.
