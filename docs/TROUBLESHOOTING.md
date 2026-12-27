# Troubleshooting

Check provider status and recent quality events in Market Scanner. A disconnected provider may be blocked by network policy, rate limits or regional availability. Error codes are deliberately sanitized. Inspect `data/logs/core.log` for provider and failure codes.

An empty table can mean the configured symbols have not been observed, initial backfill is still running, or a provider is disabled. Check the configured symbol list and freshness. Solana pools are estimates and may have no source timestamp.

Stop ORBIT before setup or rebuilding the core. If a migration fails, preserve the database and inspect the error before restoring a backup. Do not edit an applied migration. Use a separate database path to diagnose a fresh installation.
