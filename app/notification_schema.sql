CREATE TABLE IF NOT EXISTS monitor_push_routes(
    monitor_id TEXT PRIMARY KEY, bindings TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS notification_channels(
    id TEXT PRIMARY KEY, payload TEXT NOT NULL, secret TEXT NOT NULL,
    cursor INTEGER NOT NULL, last_attempt REAL NOT NULL DEFAULT 0,
    budget_day TEXT NOT NULL DEFAULT '', budget_used INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS notification_outbox(
    id TEXT PRIMARY KEY, channel_id TEXT NOT NULL, event_id TEXT NOT NULL,
    message TEXT NOT NULL, status TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt REAL NOT NULL DEFAULT 0, created REAL NOT NULL, updated REAL NOT NULL,
    error TEXT NOT NULL DEFAULT '', UNIQUE(channel_id,event_id));
CREATE INDEX IF NOT EXISTS notification_by_event ON notification_outbox(event_id);
CREATE INDEX IF NOT EXISTS notification_due ON notification_outbox(status,next_attempt);
CREATE INDEX IF NOT EXISTS notification_history ON notification_outbox(created DESC);
