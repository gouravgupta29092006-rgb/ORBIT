# Canonical market schema

See `services/core-rust/src/market/domain.rs` for the serialized field definitions. Values representing prices, sizes, volumes and fractions are decimal strings. Times are integer UTC Unix milliseconds. Optional fields are null when unavailable.

Assets have stable provider-scoped IDs or Solana mint IDs, symbols, provenance and verification status. Pairs reference base and quote assets and carry provider symbols, status and available precision and minimum order information. Tickers carry price units, optional quote and volume fields, source and receipt times and an estimate flag.

Candles are keyed by pair, interval and open time. Trades are keyed by pair and provider trade ID. Books contain observed bid and ask levels and optional sequence identifiers. Pools carry protocol, mint references, estimated liquidity and volume and provenance. Health and quality records describe provider state and rejected observations.

Ticker API responses additionally include provider and base/quote symbols, stale status and freshness basis. DEX USD prices are estimates and are not converted to quote-asset prices.
