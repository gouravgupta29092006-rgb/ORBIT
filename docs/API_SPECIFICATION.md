# API specification

All endpoints are local HTTP GET requests returning JSON unless noted. The default core address is http://127.0.0.1:8080 and AI address is http://127.0.0.1:8000. No request bodies are accepted or required.

| Service and path | Response |
| --- | --- |
| Core /api/v1/health | `{"status":"ok","service":"core"}`; 503 with status `degraded` if the database is unavailable |
| Core /api/v1/system/status | `{"mode":"paper","live_trading":"disabled","execution":"unavailable","version":"0.1.0"}` |
| Core /api/v1/system/config | `{"bind":"127.0.0.1:8080","allowed_origin":"http://127.0.0.1:5173","mode":"paper"}` |
| Core /api/v1/agents/status | Array of objects with string fields `role` and `status`; roles are currently `not_implemented` |
| AI /health | `{"status":"ok","service":"ai"}` |
| AI /api/v1/ai/status | `{"orchestration":"not_implemented","authority":"advisory"}` |
| AI /api/v1/ai/model/status | Object with `provider`, nullable `model` and `status` of `unconfigured`, `available` or `unavailable` |

The config endpoint requires `Authorization: Bearer <token>` matching ORBIT_API_TOKEN. It returns 401 with an empty body when authentication is absent or invalid. Other listed endpoints are public on loopback and contain no credentials. Unknown paths return 404. Model availability checks the configured Ollama model against the local tags endpoint with a two-second timeout.

The web development server proxies /api/v1/ai to the AI service and other /api/v1 requests to the core. The services cannot execute trades.

## Market data

All paths below use the core prefix /api/v1/markets. Responses are read-only. Prices and quantities are decimal strings, timestamps are UTC Unix milliseconds and missing values are null.

| Path | Content |
| --- | --- |
| /providers | Registered provider IDs |
| /providers/health | Provider state, capabilities, last success, errors and freshness |
| /assets and /assets/{asset_id} | Asset list and detail |
| /pairs and /pairs/{pair_id} | Pair list and detail |
| /tickers | Latest ticker observations, with freshness basis |
| /candles | Candle history, newest first |
| /trades | Recent observed trades |
| /orderbooks | Latest book snapshot |
| /pools | Solana pool estimates |
| /data-quality | Recent quality events |

Lists return data, limit, offset and next_offset. Defaults are limit 50 and offset 0, with maximums of 200 and 100000 respectively. Details return data. Assets, pairs and tickers accept search. Pairs and tickers accept provider. Tickers, candles, trades and orderbooks accept pair. Pair is required for candles, trades and orderbooks. Candles also require interval, one of 1m, 5m, 15m, 1h, 4h or 1d.

Invalid queries return 400 with an error.code of invalid_query. Missing details return 404. Database failures return 500 with database_error. For example, request /api/v1/markets/candles?pair=binance:BTCUSDT&interval=1m.

## Integrity and provenance fields

Provider health adds network_status, ingestion_status, quality_status, freshness_status and last_observation_ms. The existing status and stale fields remain available. See [data quality](DATA_QUALITY.md) for semantics.

Order-book responses include snapshot_type set to rest_snapshot. Solana ticker responses include provenance dexscreener_estimate and verification unverified. Solana pools retain their unverified metadata status and third-party provenance. These fields do not establish RPC verification or individual swaps.

## Quantitative features

Read-only /api/v1/quant endpoints and query parameters are documented in [quantitative features](QUANT_FEATURES.md).

## Historical backtests

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/api/v1/backtests` | List experiments with bounded pagination |
| POST | `/api/v1/backtests` | Create a simulation using a bearer token |
| GET | `/api/v1/backtests/strategies` | List versioned baseline definitions |
| GET | `/api/v1/backtests/health` | Simulation service status |
| GET | `/api/v1/backtests/{id}` | Experiment configuration and summary |
| GET | `/api/v1/backtests/{id}/trades` | Simulated trades |
| GET | `/api/v1/backtests/{id}/orders` | Simulated order events |
| GET | `/api/v1/backtests/{id}/equity` | Equity observations, with optional stride |
| GET | `/api/v1/backtests/{id}/metrics` | Performance metrics |
| GET | `/api/v1/backtests/{id}/validation` | Chronological validation windows |

List endpoints accept bounded `limit` and `offset` parameters. Equity also accepts `stride` from 1 to 500. Simulation creation requires `Authorization: Bearer <token>` and never submits real orders. See [ORBIT-006](milestones/ORBIT-006.md) for assumptions and limitations.
