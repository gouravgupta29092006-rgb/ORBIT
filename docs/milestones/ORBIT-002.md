# ORBIT-002 verification

## Outcome

Implemented and ready for review. Public Binance Spot, Bybit Spot and Solana DEX Screener ingestion connected during the isolated live smoke test. No trading or quantitative functionality was added.

## Architecture and files

The Rust market module contains canonical models, spot and DEX adapters, independent workers, quality checks, a transactional repository and read-only Axum routes. Migration 0002 adds the market tables and indexes without changing migration 0001. React adds the Market Scanner and pair detail views. Provider fixtures and tests live under services/core-rust/tests and apps/web/tests. The optional live smoke runs under scripts/tests.

The market API exposes providers, provider health, assets, pairs, tickers, candles, trades, order books, pools and quality events. Asset and pair details are available by ID. See [API specification](../API_SPECIFICATION.md) and [database schema](../DATABASE_SCHEMA.md).

## Verification results

- `python scripts/orbit.py test` passed. Rust formatting and Clippy passed, with 10 Rust tests, 2 Python API tests, 4 lifecycle tests and 6 frontend tests passing. Python lint and formatting, TypeScript, ESLint and the Vite production build passed.
- `cargo build --locked --workspace` passed using the workspace-local GNU toolchain and MSYS2 linker.
- `python scripts/tests/smoke_windows.py` passed for failure cleanup, endpoints, proxy, CORS, authentication, SQLite and stop.
- `python -m scripts.tests.smoke_providers` passed with all three providers connected and live tickers persisted and returned by the API. The isolated run used one spot symbol, one interval and a temporary database.
- `cmd /c scripts/start.bat` and `cmd /c scripts/check.bat` passed after restoring the default services. Core, AI and web reported online.

The first live Binance attempt failed while reading the large instrument response. The response bound and timeout were adjusted, and the subsequent live smoke passed. Early test runs also exposed and corrected a Clippy module placement warning and a moved test response.

## Scope and limitations

- Spot discovery covers provider metadata. Repeated observations are limited to configured symbols. REST polling can miss trades and does not provide a sequenced order book.
- Solana discovery uses configured mints and DEX Screener estimates. No RPC verification, individual swaps, DEX candles or DEX order books are available.
- No WebSocket implementation exists. Source timestamps remain null when unavailable; receipt-based freshness cannot establish on-chain freshness.
- Automated component tests use mocked responses. HTTP proxy and live API checks passed. Graphical browser interaction was not tested.
- The local read-only market API is unauthenticated. CORS is restricted but does not authenticate local clients. Provider origins are configured by the local operator, require HTTPS except for loopback HTTP, and reject redirects and embedded credentials. No private exchange keys are used.
- The migration has no automatic down migration. Back up the database before upgrades and restore the backup with the core stopped if rollback is needed.

## Documentation

See [architecture](../MARKET_DATA_ARCHITECTURE.md), [providers](../MARKET_DATA_PROVIDERS.md), [ingestion](../MARKET_DATA_INGESTION.md), [schema](../MARKET_DATA_SCHEMA.md), [quality](../DATA_QUALITY.md), [configuration](../CONFIGURATION.md), [testing](../TESTING_STRATEGY.md) and [troubleshooting](../TROUBLESHOOTING.md).

## Next milestone

Review ORBIT-002 before approving ORBIT-003 quantitative features. No work on ORBIT-003 has started.
