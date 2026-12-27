CREATE TABLE market_providers (
    id TEXT PRIMARY KEY NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE TABLE market_assets (
    id TEXT PRIMARY KEY NOT NULL,
    symbol TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE INDEX market_assets_symbol ON market_assets(symbol);
CREATE TABLE market_pairs (
    id TEXT PRIMARY KEY NOT NULL,
    provider TEXT NOT NULL REFERENCES market_providers(id),
    symbol TEXT NOT NULL,
    base_id TEXT NOT NULL REFERENCES market_assets(id),
    quote_id TEXT NOT NULL REFERENCES market_assets(id),
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    UNIQUE(provider, symbol)
);
CREATE INDEX market_pairs_provider ON market_pairs(provider, symbol);
CREATE TABLE market_tickers (
    pair_id TEXT PRIMARY KEY NOT NULL REFERENCES market_pairs(id),
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE TABLE market_candles (
    pair_id TEXT NOT NULL REFERENCES market_pairs(id),
    interval TEXT NOT NULL,
    open_ms INTEGER NOT NULL,
    complete INTEGER NOT NULL CHECK(complete IN (0,1)),
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    PRIMARY KEY(pair_id, interval, open_ms)
);
CREATE INDEX market_candles_retention ON market_candles(open_ms);
CREATE TABLE market_trades (
    pair_id TEXT NOT NULL REFERENCES market_pairs(id),
    trade_id TEXT NOT NULL,
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    PRIMARY KEY(pair_id, trade_id)
);
CREATE INDEX market_trades_recent ON market_trades(pair_id, received_ms DESC);
CREATE INDEX market_trades_retention ON market_trades(received_ms);
CREATE TABLE market_orderbooks (
    pair_id TEXT PRIMARY KEY NOT NULL REFERENCES market_pairs(id),
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE TABLE dex_pools (
    pair_id TEXT PRIMARY KEY NOT NULL REFERENCES market_pairs(id),
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE TABLE provider_health (
    provider TEXT PRIMARY KEY NOT NULL REFERENCES market_providers(id),
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE TABLE data_quality_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL REFERENCES market_providers(id),
    received_ms INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE INDEX quality_recent ON data_quality_events(received_ms DESC);
CREATE TABLE market_sync_state (
    provider TEXT PRIMARY KEY NOT NULL REFERENCES market_providers(id),
    payload TEXT NOT NULL CHECK(json_valid(payload))
);
