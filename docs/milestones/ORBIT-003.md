# ORBIT-003

Implemented the deterministic Rust quantitative engine, SQLite feature storage and work queue, read-only APIs and the Quantitative Intelligence view at /quant.

Verification passed with 21 Rust tests, 2 Python API tests, 4 lifecycle tests and 9 React tests. Rust formatting, Clippy, TypeScript, ESLint, the production build and the Windows lifecycle smoke passed. The upgraded local services started successfully and a persisted live EMA was retrieved through the API.

See [quantitative features](../QUANT_FEATURES.md) for formulas, warm-up, provenance and limitations. Features use completed candles only. Finite trailing history and decimal precision can differ from charting tools using other seeds or smoothing conventions. No strategy or execution functionality was added.

Review ORBIT-003 before approving ORBIT-004.
