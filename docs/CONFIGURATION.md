# Configuration

Set environment variables in the shell before starting ORBIT. The example file is documentation and is not loaded automatically. No exchange credentials are used.

| Variable | Default | Meaning |
| --- | --- | --- |
| ORBIT_MARKET_PROVIDERS | binance,bybit,solana | Enabled providers, comma separated. Empty disables all. |
| ORBIT_MARKET_SYMBOLS | BTCUSDT,ETHUSDT | Up to ten uppercase spot symbols per exchange |
| ORBIT_MARKET_INTERVALS | 1m,5m,15m,1h,4h,1d | Candle intervals |
| ORBIT_MARKET_POLL_SECONDS | 60 | Poll delay, 30 to 3600 seconds |
| ORBIT_MARKET_BACKFILL | 500 | Initial candles per pair and interval, 2 to 5000 |
| ORBIT_MARKET_RETENTION_DAYS | 90 | Candle, trade and quality retention, 1 to 3650 days |
| ORBIT_BINANCE_URL | https://data-api.binance.vision | Public Binance origin |
| ORBIT_BYBIT_URL | https://api.bybit.com | Public Bybit origin |
| ORBIT_DEX_SOURCE | dexscreener | Supported Solana source |
| ORBIT_DEX_URL | https://api.dexscreener.com | DEX source origin |
| ORBIT_SOLANA_TOKENS | Wrapped SOL mint | Up to ten Solana mint addresses |

Provider origins require HTTPS, except loopback HTTP for local testing. Redirects and embedded credentials are rejected. The existing core bind, database path, web origin and local API token settings remain documented in the README.

Candle retention also preserves at least 1,002 intervals per timeframe. Quantitative parameters can be configured with ORBIT_QUANT_PARAMETERS. See [quantitative features](QUANT_FEATURES.md).
