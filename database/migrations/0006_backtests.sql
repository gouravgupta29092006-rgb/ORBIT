CREATE TABLE backtest_strategies (id TEXT PRIMARY KEY, payload TEXT NOT NULL CHECK(json_valid(payload)));
CREATE TABLE backtest_experiments (
 id TEXT PRIMARY KEY, status TEXT NOT NULL, created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL,
 snapshot TEXT NOT NULL CHECK(json_valid(snapshot)), summary TEXT NOT NULL CHECK(json_valid(summary))
);
CREATE INDEX backtest_recent ON backtest_experiments(created_ms DESC,id);
CREATE TABLE backtest_items (
 experiment_id TEXT NOT NULL REFERENCES backtest_experiments(id), kind TEXT NOT NULL, sequence INTEGER NOT NULL,
 payload TEXT NOT NULL CHECK(json_valid(payload)), PRIMARY KEY(experiment_id,kind,sequence)
);
