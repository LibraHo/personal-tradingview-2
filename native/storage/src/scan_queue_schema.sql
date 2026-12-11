CREATE TABLE IF NOT EXISTS scan_job_history(id TEXT PRIMARY KEY, created REAL, queued REAL, status TEXT, market TEXT, plan_id TEXT, payload TEXT);
CREATE TABLE IF NOT EXISTS scan_job_pending_results(job_id TEXT, position INTEGER, payload TEXT NOT NULL,
    PRIMARY KEY(job_id,position));
CREATE INDEX IF NOT EXISTS scan_job_history_created ON scan_job_history(created DESC,id DESC);
CREATE INDEX IF NOT EXISTS scan_job_history_monitor ON scan_job_history(json_extract(payload,'$.monitor_id'),created DESC,id DESC);
CREATE INDEX IF NOT EXISTS scan_job_history_queue ON scan_job_history(status,queued,id);
CREATE INDEX IF NOT EXISTS scan_monitor_active_jobs ON scan_job_history(json_extract(payload,'$.monitor_id'),created DESC,id DESC)
    WHERE status IN ('queued','running','pausing','paused','cancelling');
CREATE INDEX IF NOT EXISTS scan_monitor_past_jobs ON scan_job_history(json_extract(payload,'$.monitor_id'),json_extract(payload,'$.finished') DESC,id DESC)
    WHERE status IN ('completed','partial','failed','cancelled','interrupted');
CREATE TABLE IF NOT EXISTS scan_requests(request_id TEXT PRIMARY KEY, fingerprint TEXT, job_id TEXT, created REAL);
CREATE INDEX IF NOT EXISTS scan_jobs_status ON scan_jobs(json_extract(payload,'$.status'));
CREATE INDEX IF NOT EXISTS scan_jobs_finished ON scan_jobs(json_extract(payload,'$.status'),json_extract(payload,'$.finished'));
CREATE INDEX IF NOT EXISTS scan_jobs_created ON scan_jobs(json_extract(payload,'$.created') DESC);
CREATE INDEX IF NOT EXISTS scan_jobs_history_order ON scan_jobs(coalesce(json_extract(payload,'$.created'),updated) DESC,id DESC);
CREATE INDEX IF NOT EXISTS scan_jobs_fingerprint ON scan_jobs(json_extract(payload,'$.fingerprint'));
