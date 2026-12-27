# ORBIT-002.1 Market Data Integrity Hardening

## Outcome

Implemented and verified on Windows. ORBIT-001 and ORBIT-002 remain operational. No ORBIT-003 or trading functionality was started.

## Defects and corrections

- Bybit spot discovery previously rejected a non-empty cursor. It now follows cursors, deduplicates symbols, detects repeated cursors and bounds pages and rows. A failed page does not publish a partial refresh.
- Candles previously lacked interval alignment and sufficient source-time checks. UTC boundaries, source and receipt times, completion and recent history are now validated. Binance captures server time before each interval request to avoid completing a candle across a request boundary.
- Connectivity and ingestion previously shared a single status. Health now exposes network, ingestion, quality and freshness independently. Existing status and stale fields remain available.
- Book sides, ordering, spread, trade identifiers, timestamps and provider attribution are validated. Invalid records are rejected and quality events are recorded.
- Completed candles are immutable. Conflicting completed values generate a quality event for investigation. Older ticker, candle and book observations cannot replace newer stored values.
- Solana API tickers and the UI explicitly label DEX Screener estimates as unverified. REST book responses identify themselves as snapshots.

## Files modified

- services/core-rust/src/market/api.rs
- services/core-rust/src/market/domain.rs
- services/core-rust/src/market/engine.rs
- services/core-rust/src/market/providers.rs
- services/core-rust/src/market/repository.rs
- services/core-rust/tests/market.rs
- services/core-rust/tests/market_integrity.rs (new)
- apps/web/src/MarketViews.tsx
- apps/web/tests/MarketViews.test.tsx
- docs/MARKET_DATA_PROVIDERS.md
- docs/MARKET_DATA_INGESTION.md
- docs/DATA_QUALITY.md
- docs/API_SPECIFICATION.md
- PROJECT_STATUS.md
- CHANGELOG.md
- ROADMAP.md
- docs/milestones/ORBIT-002.1.md (new)

## Database

No migration was added or changed. Existing JSON payload columns hold the additional health fields and quality events. Writes remain transactional. Completed candle corrections require investigation and an explicit manual repair outside normal ingestion.

## Verification

- python scripts/orbit.py test passed. Rust formatting and Clippy passed, with 16 Rust tests, 2 Python API tests, 4 lifecycle tests and 7 React tests passing. Python lint and formatting, TypeScript, ESLint and the production build passed.
- cargo build --locked --workspace passed with the workspace-local GNU toolchain and MSYS2 linker.
- cargo test --locked -p orbit-core --lib --test market_integrity --test market passed, with 11 tests.
- python scripts/tests/smoke_windows.py passed for failure cleanup, endpoints, proxy, CORS, authentication, SQLite and stop.
- python -m scripts.tests.smoke_providers passed against Binance, Bybit and Solana. All three reported reachable, success, valid and fresh in the isolated run.
- cmd /c scripts\start.bat and cmd /c scripts\check.bat passed when restoring the local services.

The targeted command was run during development before the final snapshot and Solana health refinements. The final build, full gates, Windows smoke and live provider smoke all passed after those refinements.

## Remaining limitations

- REST polling can miss trades and does not reconstruct a sequenced order book.
- The five-minute clock tolerance assumes reasonably synchronized system and provider clocks.
- Completed conflicts are retained for review; repeated upstream conflicts can produce repeated quality events.
- Solana liquidity and prices remain third-party estimates. No RPC verification or individual swaps are available.
- Network status reflects the latest HTTP connection attempt. A reachable server may still reject requests. Graphical browser interaction was not tested.

## Next action

Review ORBIT-002.1. ORBIT-003 requires explicit approval.
