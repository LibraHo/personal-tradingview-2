CREATE TABLE IF NOT EXISTS ledger_plans(
        market TEXT NOT NULL,id TEXT NOT NULL,symbol TEXT NOT NULL,revision INTEGER NOT NULL,
        effective TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(market,id,revision));
CREATE INDEX IF NOT EXISTS ledger_plan_symbol ON ledger_plans(market,symbol,id,revision);
CREATE TABLE IF NOT EXISTS ledger_fills(
        id TEXT PRIMARY KEY,market TEXT NOT NULL,account TEXT NOT NULL,symbol TEXT NOT NULL,
        code TEXT NOT NULL,at TEXT NOT NULL,broker_id TEXT,value TEXT NOT NULL,alias_of TEXT,
        UNIQUE(market,account,broker_id));
CREATE INDEX IF NOT EXISTS ledger_fill_symbol ON ledger_fills(market,symbol,at);
CREATE INDEX IF NOT EXISTS ledger_fill_time ON ledger_fills(market,at DESC,id) WHERE alias_of IS NULL;
CREATE INDEX IF NOT EXISTS ledger_fill_match ON ledger_fills(market,account,code,at);
CREATE INDEX IF NOT EXISTS ledger_fill_alias ON ledger_fills(market,alias_of) WHERE alias_of IS NOT NULL;
CREATE TABLE IF NOT EXISTS ledger_requests(
        market TEXT NOT NULL,kind TEXT NOT NULL,request_id TEXT NOT NULL,fingerprint TEXT NOT NULL,
        record_id TEXT NOT NULL,PRIMARY KEY(market,kind,request_id));
CREATE TABLE IF NOT EXISTS ledger_cancelled(
        account TEXT NOT NULL,broker_id TEXT NOT NULL,PRIMARY KEY(account,broker_id));
CREATE TABLE IF NOT EXISTS ledger_accounts(
        market TEXT NOT NULL,account TEXT NOT NULL,as_of TEXT NOT NULL,complete INTEGER NOT NULL,
        source TEXT NOT NULL,PRIMARY KEY(market,account));
CREATE TABLE IF NOT EXISTS ledger_positions(
        market TEXT NOT NULL,account TEXT NOT NULL,code TEXT NOT NULL,symbol TEXT NOT NULL,
        as_of TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(market,account,code));
CREATE TABLE IF NOT EXISTS ledger_snapshot_receipts(
        market TEXT NOT NULL, account TEXT NOT NULL, fingerprint TEXT NOT NULL,
        result TEXT NOT NULL, PRIMARY KEY(market,account,fingerprint));
CREATE TABLE IF NOT EXISTS ledger_plan_daily(
        market TEXT NOT NULL,id TEXT NOT NULL,day TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(market,id,day));
CREATE TABLE IF NOT EXISTS ledger_plan_daily_status(
        market TEXT NOT NULL,id TEXT NOT NULL,expected_day TEXT,checked_at TEXT NOT NULL,error TEXT,PRIMARY KEY(market,id));
CREATE TABLE IF NOT EXISTS ledger_plan_bars(
        market TEXT NOT NULL,id TEXT NOT NULL,end INTEGER NOT NULL,day TEXT NOT NULL,
        retry_at INTEGER NOT NULL,value TEXT NOT NULL,PRIMARY KEY(market,id,end));
CREATE TABLE IF NOT EXISTS plan_fill_settings(
        id INTEGER PRIMARY KEY CHECK(id=1),provider TEXT NOT NULL,url TEXT NOT NULL,token TEXT NOT NULL,agent TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS plan_fill_runs(
        id TEXT PRIMARY KEY,market TEXT NOT NULL,symbol TEXT NOT NULL,provider TEXT NOT NULL,
        started TEXT NOT NULL,finished TEXT,status TEXT NOT NULL,error TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS plan_fill_runs_symbol ON plan_fill_runs(market,symbol,started DESC);
CREATE INDEX IF NOT EXISTS ledger_position_symbol ON ledger_positions(market,symbol,account,code);
