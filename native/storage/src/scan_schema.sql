CREATE TABLE IF NOT EXISTS scan_plans(id TEXT PRIMARY KEY, version INTEGER, payload TEXT, updated REAL);
CREATE TABLE IF NOT EXISTS scan_jobs(id TEXT PRIMARY KEY, payload TEXT, updated REAL);
CREATE TABLE IF NOT EXISTS scan_monitors(id TEXT PRIMARY KEY, payload TEXT, updated REAL);
CREATE TABLE IF NOT EXISTS scan_deleted_monitors(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS scan_events(cursor INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT UNIQUE, monitor_id TEXT, symbol TEXT, payload TEXT);
CREATE TABLE IF NOT EXISTS scan_run_signals(event_id TEXT PRIMARY KEY, job_id TEXT NOT NULL, reason TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS scan_signals_job ON scan_run_signals(job_id);
CREATE TABLE IF NOT EXISTS scan_checkpoints(monitor_id TEXT, symbol TEXT, period TEXT, payload TEXT, PRIMARY KEY(monitor_id,symbol,period));
CREATE TABLE IF NOT EXISTS scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0);
