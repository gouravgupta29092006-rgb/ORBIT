CREATE TABLE quant_definitions (
    id TEXT PRIMARY KEY NOT NULL,
    version TEXT NOT NULL,
    parameters TEXT NOT NULL CHECK(json_valid(parameters))
);
CREATE TABLE quant_active (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    definition_id TEXT NOT NULL REFERENCES quant_definitions(id),
    last_run_ms INTEGER,
    last_error TEXT,
    processed_blocks INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE quant_features (
    pair_id TEXT NOT NULL REFERENCES market_pairs(id),
    interval TEXT NOT NULL,
    definition_id TEXT NOT NULL REFERENCES quant_definitions(id),
    name TEXT NOT NULL,
    open_ms INTEGER NOT NULL,
    close_ms INTEGER NOT NULL,
    input_start_ms INTEGER NOT NULL,
    input_count INTEGER NOT NULL,
    available_ms INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('complete','insufficient','undefined')),
    value TEXT,
    calculated_ms INTEGER NOT NULL,
    PRIMARY KEY(pair_id, interval, definition_id, name, open_ms)
);
CREATE INDEX quant_features_time ON quant_features(pair_id, interval, definition_id, open_ms DESC);
CREATE INDEX quant_features_source ON quant_features(pair_id, interval, open_ms);
CREATE INDEX quant_features_recent ON quant_features(definition_id, close_ms DESC);
CREATE TRIGGER quant_candle_delete AFTER DELETE ON market_candles
BEGIN
    DELETE FROM quant_features WHERE pair_id=OLD.pair_id AND interval=OLD.interval AND open_ms=OLD.open_ms;
END;
CREATE TABLE quant_dirty (
    pair_id TEXT NOT NULL REFERENCES market_pairs(id),
    interval TEXT NOT NULL,
    block_start INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    propagate INTEGER NOT NULL DEFAULT 1,
    retry_after_ms INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(pair_id, interval, block_start)
);

CREATE TRIGGER quant_candle_insert AFTER INSERT ON market_candles WHEN NEW.complete = 1
BEGIN
    INSERT INTO quant_dirty(pair_id, interval, block_start)
    VALUES(NEW.pair_id, NEW.interval, (NEW.open_ms / (256 * CASE NEW.interval
        WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000
        WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END))
        * (256 * CASE NEW.interval WHEN '1m' THEN 60000 WHEN '5m' THEN 300000
        WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END))
    ON CONFLICT(pair_id, interval, block_start) DO UPDATE SET revision = revision + 1, propagate = 1, retry_after_ms=0, failures=0;
END;
CREATE TRIGGER quant_candle_close AFTER UPDATE OF complete ON market_candles
WHEN OLD.complete = 0 AND NEW.complete = 1
BEGIN
    INSERT INTO quant_dirty(pair_id, interval, block_start)
    VALUES(NEW.pair_id, NEW.interval, (NEW.open_ms / (256 * CASE NEW.interval
        WHEN '1m' THEN 60000 WHEN '5m' THEN 300000 WHEN '15m' THEN 900000
        WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END))
        * (256 * CASE NEW.interval WHEN '1m' THEN 60000 WHEN '5m' THEN 300000
        WHEN '15m' THEN 900000 WHEN '1h' THEN 3600000 WHEN '4h' THEN 14400000 WHEN '1d' THEN 86400000 END))
    ON CONFLICT(pair_id, interval, block_start) DO UPDATE SET revision = revision + 1, propagate = 1, retry_after_ms=0, failures=0;
END;
