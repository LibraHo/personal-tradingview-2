CREATE TABLE IF NOT EXISTS review_rules(
    id TEXT PRIMARY KEY, market TEXT NOT NULL, title TEXT NOT NULL,
    active INTEGER NOT NULL, revision INTEGER NOT NULL, created REAL NOT NULL);
CREATE INDEX IF NOT EXISTS review_rules_market ON review_rules(market, created);
CREATE TABLE IF NOT EXISTS review_days(
    market TEXT NOT NULL, day TEXT NOT NULL, value TEXT NOT NULL,
    PRIMARY KEY(market, day));
CREATE TABLE IF NOT EXISTS review_weeks(
    market TEXT NOT NULL, week TEXT NOT NULL, value TEXT NOT NULL,
    PRIMARY KEY(market, week));
CREATE TABLE IF NOT EXISTS review_ledger_refs(
    market TEXT NOT NULL, journal_kind TEXT NOT NULL, day TEXT NOT NULL,
    kind TEXT NOT NULL, record_id TEXT NOT NULL,
    PRIMARY KEY(market,journal_kind,day,kind,record_id));
CREATE INDEX IF NOT EXISTS review_ledger_target ON review_ledger_refs(market,kind,record_id);
