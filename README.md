# ORBIT

**Local-first quantitative cryptocurrency research**

ORBIT is a development platform for collecting market observations, reconstructing quantitative features, classifying market regimes and investigating potential opportunities. It includes historical simulation for strategy research. The platform runs locally and does not execute live trades.

## Status

ORBIT-001 through ORBIT-006 are implemented and awaiting review, including the ORBIT-002.1 integrity work. See [project status](PROJECT_STATUS.md) and the [roadmap](ROADMAP.md) for boundaries and planned work.

Opportunity scores are preliminary. Expected value requires validated outcome data. Solana observations are third-party estimates with unverified execution evidence. Historical simulations cannot guarantee future profitability.

## Architecture

```mermaid
flowchart LR
    Sources[Public market providers] --> Core[Rust / Axum core]
    Core <--> DB[(SQLite)]
    Core --> Features[Features, regimes and opportunities]
    Features --> Simulation[Historical simulation]
    Simulation --> DB
    Web[React / TypeScript] --> Core
    Web --> AI[Python / FastAPI]
    AI -. optional .-> Model[Local model]
```

| Component | Responsibility |
| --- | --- |
| Rust, Axum, Tokio, rust_decimal | Ingestion, deterministic calculations, simulation and APIs |
| Python, FastAPI | Local AI service and optional model status |
| React, TypeScript, Vite | Research dashboards and experiment interface |
| SQLite, SQLx | Versioned migrations and local persistence |

## Capabilities

- **Market data** — Binance Spot and Bybit Spot public observations, plus Solana DEX Screener pool estimates. Provider health, data quality and provenance are visible.
- **Quantitative features** — EMA, RSI, MACD, ADX, ATR, Bollinger Bands, Donchian Channels, VWAP, ROC, relative volume, rolling and robust Z-scores, and EWMA volatility across six timeframes.
- **Regimes** — Deterministic evidence, persistence and multi-timeframe classification.
- **Opportunities** — Trend, momentum, breakout, mean-reversion and volatility candidates with preliminary ranking, feasibility and lifecycle history.
- **Backtesting** — Configurable historical simulations, cost assumptions, portfolio constraints, chronological validation and persisted results. OHLCV execution is approximate and cannot establish historical executable depth.

## Project layout

```text
apps/web/                 React application and component tests
services/core-rust/       Rust core and deterministic tests
services/ai-python/       FastAPI service and tests
database/migrations/      Versioned SQLite migrations
scripts/                  Windows lifecycle commands and smoke tests
docs/                     Architecture, APIs, security and milestones
.github/                  CI and contribution templates
```

## Windows setup

Requirements are Git, stable Rust with rustfmt and Clippy, Visual Studio C++ Build Tools and Windows SDK for the MSVC target, Python 3.11+, and Node.js 22.13+ or 24 LTS with npm. A configured GNU Rust toolchain and MinGW linker also work. No paid API, model download or exchange credentials are required.

From the repository root in PowerShell

```powershell
.\scripts\setup.bat
.\scripts\start.bat
.\scripts\check.bat
```

Open [the local dashboard](http://127.0.0.1:5173). The core listens on port 8080 and the AI service on 8000. Stop services before rebuilding.

```powershell
.\scripts\test.bat
.\scripts\stop.bat
```

Setup installs locked dependencies and builds the core. Startup checks service health. Logs and local databases live under the ignored `data/` directory.

## Configuration

See [configuration](docs/CONFIGURATION.md) and [the safe environment example](.env.example). Set environment variables in the shell before startup. The scripts do not automatically load .env files.

| Variable | Purpose |
| --- | --- |
| `ORBIT_CORE_BIND` | Loopback core address, default `127.0.0.1:8080` |
| `ORBIT_DB_PATH` | Local SQLite path |
| `ORBIT_WEB_ORIGIN` | Allowed loopback browser origin |
| `ORBIT_API_TOKEN` | Optional bearer token, at least 32 bytes, required for simulation creation and protected configuration |
| `ORBIT_OLLAMA_URL` | Optional loopback model service URL |

Keep tokens in the local process environment. Enter the simulation token in Strategy Lab when required. Never add exchange credentials or wallet keys.

## API and database

The core exposes health, market, quant, regime, opportunity and backtest endpoints under `/api/v1`. Read-only research endpoints and simulation creation are described in the [API specification](docs/API_SPECIFICATION.md) and [ORBIT-006](docs/milestones/ORBIT-006.md). The Python service exposes local health and model status.

SQLx applies numbered migrations from [database/migrations](database/migrations) on startup. See [database schema](docs/DATABASE_SCHEMA.md).

## Testing

```powershell
.\scripts\test.bat
```

This runs Rust formatting, Clippy and tests, Python lint and tests, lifecycle tests, and frontend type checking, lint, tests and build. With services stopped and default ports free, run `python scripts/tests/smoke_windows.py` for isolated Windows integration checks.

## Screenshots

No screenshots are included yet. To contribute one, capture the running dashboard with public or synthetic data, remove sensitive information, and add the image under `docs/images/` with a descriptive caption.

## Security and limitations

Services bind to loopback by default. CORS restricts browser origins and does not replace authentication. Public research APIs are intended for a trusted local environment. Do not expose the services to the internet. Market data is polled through REST, and Solana pool estimates lack independent verification. Backtests can be incomplete due to missing point-in-time history and cannot prove execution quality.

See [security policy](SECURITY.md) and [security architecture](docs/SECURITY_ARCHITECTURE.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), [changelog](CHANGELOG.md) and [roadmap](ROADMAP.md). No live trading, wallet connections or autonomous execution are implemented.

## Disclaimer

ORBIT is research software. It does not provide financial advice or authorize trading. Use independent judgment and verify data and assumptions.
