# Security architecture

## Threat model

Assume untrusted browser requests, external market data, model output and local configuration. A malicious local process or compromised account may access localhost, so loopback binding alone is insufficient authentication.

## Current controls

The core rejects non-loopback binds and validates the allowed origin. Both services restrict CORS to the configured local origin. The core config endpoint requires a bearer token of at least 32 bytes and denies access when none is configured. Other status endpoints are public on loopback. The optional model provider only accepts a loopback HTTP origin and uses a bounded timeout. Vite disables cross-origin access. Script-launched AI access logs are disabled and core request spans omit query strings. CORS does not prevent access by local processes.

## Planned controls

Bind to loopback by default, allow only configured origins, validate inputs and use local authentication appropriate to the deployment. Never log secrets or include them in prompts. Use Windows-protected credential storage when account connections are introduced. Keep credentials outside ordinary SQLite tables and Git.

The Rust core is the authority for limits and execution. AI cannot enable live trading, change limits, sign transactions or withdraw funds. Never store wallet seed phrases or primary private keys. Future CEX access begins read-only, with withdrawals disabled. Separate live activation, idempotency, reconciliation, emergency stop and audit events are required before live integration.

## Incident response

Stop execution if available, revoke affected credentials at the provider, preserve redacted audit records and reconcile external balances before resuming. Credential storage, execution safeguards and reconciliation remain planned. Foundation controls were exercised by the API tests and local startup checks.
