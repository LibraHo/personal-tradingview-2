SELECT m.payload,r.bindings,
    (SELECT h.payload FROM scan_job_history h WHERE json_extract(h.payload,'$.monitor_id')=+m.id
     AND h.status IN ('queued','running','pausing','paused','cancelling') ORDER BY h.created DESC,h.id DESC LIMIT 1),
    (SELECT h.payload FROM scan_job_history h WHERE json_extract(h.payload,'$.monitor_id')=+m.id
     AND h.status IN ('completed','partial','failed','cancelled','interrupted')
     ORDER BY json_extract(h.payload,'$.finished') DESC,h.id DESC LIMIT 1)
    FROM scan_monitors m LEFT JOIN monitor_push_routes r ON r.monitor_id=m.id
