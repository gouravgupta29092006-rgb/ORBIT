# Market data architecture

The Rust core owns market ingestion and storage. The React dashboard reads the local API. The Python service remains independent.

```mermaid
flowchart LR
  B[Binance Spot] --> S[Spot adapters]
  Y[Bybit Spot] --> S
  D[DEX Screener] --> X[Solana source adapter]
  S --> Q[Validation and quality]
  X --> Q
  Q --> R[Transactional repository]
  R --> DB[(SQLite)]
  DB --> API[Read-only Axum API]
  API --> UI[React dashboard]
```

Each enabled provider has one asynchronous worker with bounded request pacing, retries and independent failure state. Spot discovery stores instrument metadata. Live observations and backfill are restricted to configured symbols. Solana discovers pools for configured mints. No trading, indicators or AI decisions are involved.

Canonical types live in `market/domain.rs`. Decimal values are serialized as strings. Timestamps are UTC Unix milliseconds. Exchange assets are scoped to the exchange because ticker symbols do not establish cross-provider identity. Solana assets use mint addresses. Source timestamps remain nullable when unavailable.
