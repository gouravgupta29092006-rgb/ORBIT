# Database schema

The core opens the configured SQLite file and applies SQLx migrations at startup. Migration files live in database/migrations and are embedded in the core binary. Rebuild after changing migrations.

## application_metadata

| Field | Type | Constraints |
| --- | --- | --- |
| key | TEXT | Primary key, not null |
| value | TEXT | Not null |

Migration 0001 inserts `schema_stage=foundation`. SQLx maintains its own migration history table and checks migration checksums. The foundation has no financial ledger, account or credential tables. Future ledger migrations must preserve transaction integrity and use decimal-safe representation.

## Market data migration

Migration 0002 adds providers, assets, pairs, tickers, candles, trades, order books, DEX pools, provider health, quality events and sync state. Keys and foreign keys preserve pair relationships. Candles are unique by pair, interval and open time. Trades are unique by pair and trade ID. Canonical records are stored as validated JSON alongside relational query keys.

Candle history uses the composite primary key. Retention deletes old candles, trades and quality events during ingestion. Latest tickers, books and pools are retained until replaced. SQLx applies migrations transactionally. There is no automatic down migration. Stop the core and restore a verified pre-migration backup if rollback is required.

## Research migrations

Migration 0003 adds quantitative feature storage, 0004 adds regime observations and transitions, 0005 adds opportunity records and lifecycle history, and 0006 adds strategy snapshots, experiments and simulated result items. These tables contain research records. They do not hold wallet credentials or a live trading ledger.
