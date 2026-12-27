# System architecture

The Rust core owns public market ingestion, normalization, SQLite persistence and read-only market APIs. The React web app calls the core and Python status service through the Vite proxy. Python remains independent of market ingestion.

```mermaid
flowchart LR
  UI[React web] --> Proxy[Vite proxy]
  Proxy --> Core[Rust core]
  Proxy --> AI[Python AI service]
  Core --> DB[(SQLite)]
  Core --> Providers[Public market providers]
  AI --> Model[Optional local model]
```

The core is intended to own future deterministic risk and execution decisions. Those capabilities remain unimplemented. See [market architecture](MARKET_DATA_ARCHITECTURE.md) for the ingestion flow.

SQLite uses versioned migrations at startup. The config endpoint requires a bearer token. Status and market data endpoints are public on loopback. Extend authentication and authorization before exposing sensitive operations.

Later wallet integration will require separate authorization. Live integration remains gated until ORBIT-012 and separate activation.
