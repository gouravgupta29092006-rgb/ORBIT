# Changelog

## Unreleased

- ORBIT-006 historical replay, configurable baseline simulations, portfolio accounting, validation and Strategy Lab dashboard.
- Add migration 0006 for immutable experiment snapshots and simulated results.

- ORBIT-005 deterministic opportunity discovery, preliminary ranking, execution feasibility, lifecycle history and dashboard.
- Add SQLite migration 0005 and read-only opportunity APIs.

- ORBIT-004 deterministic market regime classification, evidence scoring, persisted transitions, multi-timeframe summaries and dashboard.
- Add SQLite migration 0004 and read-only regime APIs.

- ORBIT-003 deterministic quantitative feature and indicator engine, queued feature persistence, read-only APIs and Quantitative Intelligence dashboard.
- Add SQLite migration 0003 for versioned feature values and rebuild tracking.

### Added

- Initial audit, architecture decisions, security guidance and milestone plan.
- ORBIT-001 Rust, Python and React foundation, SQLite migration, status APIs, Windows lifecycle scripts and quality checks.
- Windows lifecycle regression tests and opt-in local smoke audit.

### Fixed

- Guard setup while services run and preserve failed cleanup records.
- Validate process exit status and frontend responses, restrict Vite CORS and avoid logging request query strings.

## ORBIT-002

### Added

- Public Binance and Bybit spot ingestion and Solana pool estimates through a replaceable source.
- Canonical decimal-safe models, SQLite market migration, quality events, provider health and read-only APIs.
- Market Scanner, pair details and candle history.
- Recorded provider fixtures, isolated live smoke test and market persistence and worker tests.
- Market architecture, configuration, provider and ingestion documentation.

### Security and limitations

Provider requests use public endpoints without exchange credentials. Local APIs remain loopback-bound by default. Ingestion uses REST polling and does not reconstruct complete trade or order-book history. Solana observations are unverified estimates.

## ORBIT-002.1

### Fixed

- Follow Bybit spot instrument cursors without publishing failed refreshes.
- Validate candle times, books and trades, and protect newer observations and completed candles.
- Separate connectivity, ingestion, quality and freshness health signals.
- Clarify Solana estimate provenance and REST snapshot semantics.
