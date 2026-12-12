"""Shared offline report records for the HTTP and HTTPS compatibility listeners."""
import hashlib
import json
import sqlite3

OWNER = 'a' * 64
OTHER = 'b' * 64


def seed_reports(path):
    with sqlite3.connect(path) as db:
        for i in range(38):
            owner = hashlib.sha256((OTHER if i == 3 else OWNER).encode()).hexdigest()
            report = {'analysis': '盘面 <观察>', '_sa_meta': True, 'seq': i, 'precise': 2**81,
                      'fraction': -0.0, 'tiny': 1e-6, 'refs': [0, None, '层级']}
            db.execute('INSERT INTO chart_reports (owner,job_id,symbol,period,mode,started,completed,report) '
                       'VALUES (?,?,?,?,?,?,?,?)', (owner, 'fixture-'+str(i), 'US.SPY', '5m', 'regular',
                       '2026-01-01T10:00:00Z', '2026-01-01T10:00:03Z', json.dumps(report,ensure_ascii=False)))


def archive_requests():
    for suffix in ('','?before=10','?before=1','?before=0','?before=1.0','/fixture-3','/fixture-17','/missing'):
        for token in (OWNER,OTHER):
            yield suffix, {'X-Analysis-Archive':token}
    for token in ('','X'*64,'a'*63):
        yield '', {'X-Analysis-Archive':token}
