# Data quality

Invalid prices, negative quantities, inconsistent OHLC values, misaligned UTC candle boundaries and invalid source timestamps are rejected. Candle snapshot times must be within five minutes of local receipt. The newest candle must be current or within one interval of the current interval. Older historical candles remain valid when returned in a fresh snapshot.

Books require non-empty, strictly ordered bid and ask sides with an uncrossed spread. Trades require valid identifiers, prices, quantities, timestamps and provider attribution. REST books are snapshots, with no guarantee of a continuous sequence. Duplicate candles and gaps within a fetched batch are recorded.

## Provider health

The existing status remains connected, partial, degraded, starting, disabled or stale. Additional fields separate the following signals.

- network_status reports reachable, unreachable or unknown from the latest HTTP connection attempt. An HTTP error still demonstrates reachability.
- ingestion_status reports success, partial, failed, starting or disabled.
- quality_status reports valid, degraded or unknown. Operational failures alone leave quality unknown.
- freshness_status reports fresh, stale or unknown using the oldest accepted observation in the last successful write cycle. The API recalculates freshness on read. The stale flag describes freshness independently of connectivity.

A full connected status requires a complete cycle without recorded quality issues and fresh observations. Source times are used where available, otherwise receipt times. Receipt-based Solana freshness does not establish on-chain freshness.

Third-party Solana observations remain unverified. Missing intervals across separate historical batches are not comprehensively reconciled.
