# ORBIT-004

Implemented deterministic regime classification in the Rust core, with independent trend, range, volatility, structure, liquidity and quality dimensions. Added evidence scoring, persistence-based transitions, multi-timeframe summaries, SQLite migration 0004, read-only APIs and the /regimes dashboard.

The engine uses completed ORBIT-003 features. Current results are suppressed when provider health or freshness is insufficient. See [market regime detection](../REGIME_DETECTION.md) for rules, configuration and limitations.

## Verification

- scripts/test.bat passed Rust formatting, Clippy and 25 Rust tests, Ruff, 2 Python API tests, 4 lifecycle tests, TypeScript, ESLint, 10 React tests and the production build.
- The first gate run failed Clippy's new_without_default check for Tracker. The implementation was corrected and the final gate run passed.
- The workspace-local GNU Rust toolchain ran cargo build --locked --workspace successfully.
- scripts/start.bat and scripts/check.bat reported core, AI and web online.
- A local Bybit BTCUSDT 1h request returned a valid strong bullish classification. The summary returned trend disagreement and volatility disagreement, with a stale timeframe excluded.
- A Binance request during startup returned unreliable quality and no trend, as intended.

## Limitations

Historical liquidity depends on the latest stored REST snapshot. Replay covers the most recent 101 feature timestamps, so older corrections do not automatically rebuild older classifications. Provider health is shared across pairs. The local graphical browser was not exercised.

Review ORBIT-004 before approving any subsequent milestone.
