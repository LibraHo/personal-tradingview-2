CREATE TABLE IF NOT EXISTS bars(scope TEXT NOT NULL, symbol TEXT, period TEXT, mode TEXT, time INTEGER,
  open REAL, high REAL, low REAL, close REAL, volume REAL, turnover REAL, extra_fields TEXT, origin TEXT,
  PRIMARY KEY(scope,symbol,period,mode,time));
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cache_sync(scope TEXT NOT NULL,symbol TEXT, period TEXT, mode TEXT,
  requested_days INTEGER, last_success REAL, PRIMARY KEY(scope,symbol,period,mode));
CREATE TABLE IF NOT EXISTS history_windows(scope TEXT NOT NULL,symbol TEXT, period TEXT, mode TEXT,
  start INTEGER, end INTEGER, checked REAL, PRIMARY KEY(scope,symbol,period,mode,start,end));
CREATE TABLE IF NOT EXISTS symbol_names(symbol TEXT PRIMARY KEY, name TEXT, updated REAL);
CREATE TABLE IF NOT EXISTS symbol_kinds(symbol TEXT PRIMARY KEY, kind TEXT NOT NULL);
