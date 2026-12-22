"""Create a new writable trial from a verified, closed SQLite backup only."""
from pathlib import Path
import os
import shutil
import sqlite3


def main():
    os.umask(0o077)
    source = Path('snapshots/market-01.sqlite3')
    if not source.is_file() or any(p.exists() and p.stat().st_size
                                   for p in (Path(str(source) + suffix) for suffix in ('-wal', '-journal'))):
        raise SystemExit('Expected a closed, standalone backup')
    root = Path('review')
    root.mkdir(mode=0o700, exist_ok=False)
    for directory in ('data', 'trade', 'tls'):
        (root / directory).mkdir(mode=0o700)
    path = root / 'data/market.sqlite3'
    shutil.copyfile(source, path)
    with sqlite3.connect(path) as db:
        db.execute('PRAGMA secure_delete=ON')
        for table in ('notification_outbox', 'monitor_push_routes', 'notification_channels',
                      'scan_tokens', 'plan_fill_settings'):
            db.execute(f'DELETE FROM {table}')
        db.execute("UPDATE scan_monitors SET payload=json_set(payload,'$.enabled',json('false'))")
        db.execute("UPDATE scan_jobs SET payload=json_set(payload,'$.status','paused',"
                   "'$.phase','paused') WHERE json_extract(payload,'$.status') "
                   "IN ('running','pausing','queued','cancelling')")
        if db.execute('PRAGMA quick_check').fetchall() != [('ok',)]:
            raise RuntimeError('Working database check failed')
        print('Isolated review copy ready, bars:', db.execute('SELECT count(*) FROM bars').fetchone()[0])
    db.close()


if __name__ == '__main__':
    main()
