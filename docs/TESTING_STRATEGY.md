# Testing strategy

Run `scripts/test.bat` on Windows for Rust formatting, Clippy and tests, Python lint and tests, frontend type checking, lint, component tests and build.

Rust tests use recorded public provider fixtures under `services/core-rust/tests/fixtures`. They exercise normalization, decimal and timestamp handling, candle validation, SQLite constraints, duplicate suppression and API query validation. Frontend tests use mocked API responses. Ordinary tests do not require external services.

With setup complete, `python scripts/tests/smoke_windows.py` checks the isolated Windows lifecycle on the default ports. Stop ORBIT first. The optional `python -m scripts.tests.smoke_providers` starts an isolated core on port 18080 and calls public providers using a temporary database. It fails if any provider cannot deliver fresh data.
