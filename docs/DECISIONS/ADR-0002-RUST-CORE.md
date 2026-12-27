# ADR-0002 Rust core

Status: Accepted

Use Rust, Axum, Tokio, Serde, SQLx and tracing for the core. Keep financial calculations and risk authority deterministic and use decimal-safe types. This centralizes authoritative decisions and supports explicit error handling.
