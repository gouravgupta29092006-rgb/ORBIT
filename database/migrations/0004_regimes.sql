CREATE TABLE regime_observations (
 pair_id TEXT NOT NULL REFERENCES market_pairs(id), interval TEXT NOT NULL,
 close_ms INTEGER NOT NULL, definition_id TEXT NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
 PRIMARY KEY(pair_id,interval,close_ms,definition_id)
);
CREATE INDEX regime_recent ON regime_observations(pair_id,interval,close_ms DESC);
CREATE TABLE regime_transitions (
 pair_id TEXT NOT NULL REFERENCES market_pairs(id), interval TEXT NOT NULL, close_ms INTEGER NOT NULL,
 definition_id TEXT NOT NULL, dimension TEXT NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
 PRIMARY KEY(pair_id,interval,close_ms,definition_id,dimension)
);
CREATE INDEX regime_transition_recent ON regime_transitions(pair_id,close_ms DESC);
CREATE TABLE regime_runs (
 pair_id TEXT NOT NULL REFERENCES market_pairs(id), interval TEXT NOT NULL,
 signature TEXT NOT NULL, error TEXT, updated_ms INTEGER NOT NULL,
 PRIMARY KEY(pair_id,interval)
);
