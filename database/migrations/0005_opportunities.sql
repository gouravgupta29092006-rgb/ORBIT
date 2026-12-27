CREATE TABLE opportunity_configs (id TEXT PRIMARY KEY, payload TEXT NOT NULL CHECK(json_valid(payload)));
CREATE TABLE opportunities (
 id TEXT PRIMARY KEY, asset TEXT NOT NULL, exposure TEXT NOT NULL, pair_id TEXT NOT NULL REFERENCES market_pairs(id),
 provider TEXT NOT NULL, category TEXT NOT NULL, direction TEXT NOT NULL, timeframe TEXT NOT NULL,
 status TEXT NOT NULL, score INTEGER NOT NULL CHECK(score BETWEEN 0 AND 100),
 discovered_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL, rank INTEGER,
 payload TEXT NOT NULL CHECK(json_valid(payload)), fingerprint TEXT NOT NULL
);
CREATE INDEX opportunity_rank ON opportunities(status,score DESC,id);
CREATE INDEX opportunity_pair ON opportunities(pair_id,timeframe,category,direction,status);
CREATE UNIQUE INDEX opportunity_active_key ON opportunities(pair_id,timeframe,category,direction)
 WHERE status IN ('qualifying','ranked');
CREATE INDEX opportunity_filter ON opportunities(provider,category,updated_ms DESC);
CREATE TABLE opportunity_events (
 sequence INTEGER PRIMARY KEY AUTOINCREMENT, opportunity_id TEXT NOT NULL REFERENCES opportunities(id),
 at_ms INTEGER NOT NULL, from_status TEXT, to_status TEXT NOT NULL, reason TEXT NOT NULL
);
CREATE INDEX opportunity_event_history ON opportunity_events(opportunity_id,sequence);
CREATE TABLE opportunity_snapshots (
 sequence INTEGER PRIMARY KEY AUTOINCREMENT, opportunity_id TEXT NOT NULL REFERENCES opportunities(id),
 at_ms INTEGER NOT NULL, score INTEGER NOT NULL, rank INTEGER, payload TEXT NOT NULL CHECK(json_valid(payload))
);
CREATE INDEX opportunity_snapshot_history ON opportunity_snapshots(opportunity_id,sequence);
CREATE TABLE opportunity_scanner (
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), payload TEXT NOT NULL CHECK(json_valid(payload))
);
