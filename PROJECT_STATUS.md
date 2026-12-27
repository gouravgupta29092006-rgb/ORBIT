# Project status

## Milestones

- ORBIT-001 local application foundation is verified.
- ORBIT-002 market data infrastructure and ORBIT-002.1 integrity hardening are implemented and awaiting review.
- ORBIT-003 quantitative features are implemented and awaiting review.
- ORBIT-004 market regime detection is implemented and awaiting review.
- ORBIT-005 opportunity discovery and ranking is implemented and awaiting review.

- ORBIT-006 historical simulation and validation is implemented and awaiting review.

## Current implementation

The Rust core collects public Binance and Bybit spot observations and unverified Solana pool estimates through a replaceable source. It normalises and persists data in SQLite and exposes read-only market APIs. React provides a market scanner, provider health and pair details. Python remains an independent local AI status service.

Windows scripts provide setup, start, stop, test and on-demand checks. Market ingestion uses REST polling. The Rust core also calculates and persists quantitative features from completed candles. Historical strategy simulation is available in Strategy Lab and Backtesting. Live trading, wallet connections and real execution remain disabled.

## Verification

The ORBIT-002.1 quality gates passed with 16 Rust, 2 Python API, 4 lifecycle and 7 React tests. Windows lifecycle smoke and isolated live Binance, Bybit and Solana ingestion passed. See [ORBIT-002.1](docs/milestones/ORBIT-002.1.md) for results and limitations.

ORBIT-003 passed 21 Rust, 2 Python API, 4 lifecycle and 9 React tests, the production build and Windows smoke. A live persisted EMA was retrieved. See [ORBIT-003](docs/milestones/ORBIT-003.md).

ORBIT-004 passed 25 Rust, 2 Python API, 4 lifecycle and 10 React tests, lint and production build. Windows startup and local health checks passed. A live Bybit BTCUSDT 1h regime and multi-timeframe summary were retrieved. See [ORBIT-004](docs/milestones/ORBIT-004.md).

ORBIT-005 passed 31 Rust, 2 Python API, 4 lifecycle and 12 React tests, lint and production build. Windows smoke passed. See [ORBIT-005](docs/milestones/ORBIT-005.md).

ORBIT-006 passed 42 Rust, 2 Python API, 4 lifecycle and 13 React tests, formatting, Clippy, Ruff, TypeScript, ESLint, production build and Windows smoke checks, and adds isolated, reproducible historical experiments and validation. See [ORBIT-006](docs/milestones/ORBIT-006.md) for verification and limitations.

## Environment and limitations

Verification used the workspace-local GNU Rust toolchain and MSYS2 linker. REST polling can miss trades and does not reconstruct sequenced books. Solana estimates have no independent RPC verification. Public market endpoints are unauthenticated on loopback. Graphical browser interaction was not tested.

The default services were restored and passed the on-demand local check. Services are not continuously supervised.

## Next action

Review implemented milestones. Do not begin ORBIT-007 without explicit approval.
