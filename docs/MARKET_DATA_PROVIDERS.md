# Market data providers

## Binance Spot

The adapter uses public exchange information, server time, 24-hour ticker, klines, depth and recent trades endpoints. Default host is the public market-data host. Only configured spot symbols receive repeated observations. Binance trading status and spot permission determine whether a pair is polled.

Reference [Binance Spot REST documentation](https://github.com/binance/binance-spot-api-docs/blob/master/rest-api.md). Request weights and limits can change. Requests are paced and HTTP 429/418 responses respect the returned retry delay within the configured worker bounds.

## Bybit Spot

Requests explicitly use category spot. Instrument discovery follows nextPageCursor until it is empty, deduplicates symbols and rejects repeated cursors or failed pages before publishing metadata. Discovery is bounded to 1,000 pages and 100,000 rows. Klines are returned newest first, and their source response time determines completion. Order books are REST snapshots.

References [instruments](https://bybit-exchange.github.io/docs/v5/market/instrument), [klines](https://bybit-exchange.github.io/docs/v5/market/kline), [tickers](https://bybit-exchange.github.io/docs/v5/market/tickers), [order books](https://bybit-exchange.github.io/docs/v5/market/orderbook), [trades](https://bybit-exchange.github.io/docs/v5/market/recent-trade), [limits](https://bybit-exchange.github.io/docs/v5/rate-limit).

## Solana

The replaceable `DexSource` interface currently uses [DEX Screener](https://docs.dexscreener.com/api/reference) token-pair discovery. Its documented token-pair limit is 300 requests per minute. The adapter queries configured mints and caps each response at 100 pools. Price, volume and liquidity are third-party estimates. The endpoint does not provide observation timestamps, verified mint decimals, individual swaps or security guarantees. Pool creation time is not used as an observation timestamp.

No RPC or paid credential is required. [Solana RPC](https://solana.com/developers/docs/rpc/http) can supply account and token information in a future adapter. No RPC verification is implemented here. DEX candles, order books and trades are unavailable.

All providers use REST polling. WebSocket streaming is not implemented. Network availability and jurisdictional restrictions may affect access.
