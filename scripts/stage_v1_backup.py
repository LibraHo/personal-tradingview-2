"""NAS-only offline staging. No container changes, external connections or broker API.

Run from the private trial directory beside V1. Never mount a staged backup in
the trial. Each SQLite file is consistent independently. A final copy still
requires a coordinated maintenance window with all writers stopped.
"""
from contextlib import closing
from datetime import datetime, timezone
from pathlib import Path
import hashlib
import json
import os
import shutil
import sqlite3
import stat
import subprocess
import time


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def file_digest(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def db_copy(src, dst):
    start = time.monotonic()

    def throttle(status, remaining, total):
        require(time.monotonic() - start < 600, 'SQLite online backup timed out')
        if remaining:
            time.sleep(.015)

    with closing(sqlite3.connect(src.as_uri() + '?mode=ro', uri=True, timeout=3)) as ro:
        ro.execute('PRAGMA query_only=ON')
        with closing(sqlite3.connect(dst)) as out:
            ro.backup(out, pages=512, progress=throttle, sleep=.25)
            require(out.execute('PRAGMA quick_check').fetchall() == [('ok',)], 'SQLite quick_check failed')
            names = {row[0] for row in out.execute("SELECT name FROM sqlite_master WHERE type='table'")}
            if src.name == 'market.sqlite3':
                wanted = {'settings', 'review_days', 'review_weeks', 'review_rules', 'ledger_plans',
                          'ledger_fills', 'scan_monitors', 'scan_plans', 'scan_tokens', 'scan_requests',
                          'notification_channels', 'notification_outbox', 'monitor_push_routes', 'bars'}
                require(wanted <= names, 'Missing expected production tables')
            require(names, 'Empty database')
    for suffix in ('-wal', '-journal'):
        sidecar = Path(str(dst) + suffix)
        require(not sidecar.exists() or sidecar.stat().st_size == 0, 'Uncheckpointed backup')


def main():
    os.umask(0o077)
    cwd = Path.cwd()
    require(os.geteuid() == 0 and cwd.name == 'nas-market-v2-trial' and
            cwd.stat().st_uid == 0 and stat.S_IMODE(cwd.stat().st_mode) == 0o700,
            'Run inside the private NAS trial directory only')
    meta = json.loads(subprocess.check_output(['docker', 'inspect', 'nas-market-market-1']))[0]
    src = Path(meta['Config']['Labels']['com.docker.compose.project.working_dir']).resolve(strict=True)
    require(src.parent == cwd.parent and src != cwd, 'Unexpected production root')
    mounts = {v['Destination']: Path(v['Source']) for v in meta['Mounts']}
    for dest, directory in (('/data', 'data'), ('/trade-data', 'trade-data'), ('/tls', 'trade-tls')):
        require((src / directory).resolve(strict=True) == src / directory and
                mounts[dest].samefile(src / directory), 'Unexpected production mount')
    databases = {Path(f) for f in ['data/market.sqlite3', 'trade-data/strategies.sqlite3',
                                   'trade-data/trading.sqlite3']}
    files = {Path('.env'), Path('docker-compose.yml'), Path('docker-compose.trade.yml'),
             Path('docker-compose.opend-login.yml')}
    for folder in ('data', 'trade-data', 'trade-tls'):
        for f in (src / folder).iterdir():
            if f.name.endswith(('-wal', '-shm', '-journal')):
                continue
            if f.name.startswith('market-before-') and f.suffix == '.sqlite3':
                continue  # Retain existing historical backups where they are.
            require(f.is_file() and not f.is_symlink(), 'Unrecognized active data entry')
            require(f.suffix != '.sqlite3' or f.relative_to(src) in databases, 'Unknown database')
            files.add(f.relative_to(src))
    require(databases <= files and {Path('trade-data/auth.json'), Path('trade-tls/cert.pem'),
            Path('trade-tls/key.pem'), Path('data/drawing-api-token.txt')} <= files, 'Incomplete input set')
    require(all((src / rel).is_file() and not (src / rel).is_symlink() for rel in files),
            'Missing or linked configuration file')
    require(shutil.disk_usage(cwd).free > sum((src / f).stat().st_size for f in files) * 2 + 2**30,
            'Insufficient backup space')
    parent = cwd / 'sealed'
    parent.mkdir(mode=0o700, exist_ok=True)
    require(not parent.is_symlink() and parent.stat().st_uid == 0 and
            stat.S_IMODE(parent.stat().st_mode) == 0o700, 'Non-private staging parent')
    tag = datetime.now(timezone.utc).strftime('v1-%Y%m%dT%H%M%SZ')
    tmp = parent / (tag + '.incomplete')
    tmp.mkdir(mode=0o700)
    manifest = {}
    for rel in sorted(files):
        source, dest = src / rel, tmp / rel
        dest.parent.mkdir(mode=0o700, exist_ok=True)
        if rel in databases:
            db_copy(source, dest)
        else:
            shutil.copyfile(source, dest)
            require(file_digest(source) == file_digest(dest), 'Configuration changed during backup')
        dest.chmod(0o600)
        manifest[str(rel)] = file_digest(dest)
    for rel in files - databases:
        require(file_digest(src / rel) == manifest[str(rel)], 'Configuration changed before completion')
    (tmp / 'manifest.json').write_text(json.dumps(dict(image=meta['Image'], files=manifest), indent=2))
    tmp.rename(parent / tag)
    print('NAS private backup complete', tag, len(databases), 'databases verified,',
          len(files - databases), 'other files verified')


if __name__ == '__main__':
    try:
        main()
    except Exception as exc:
        raise SystemExit('Backup did not complete: ' + (str(exc) if type(exc) is RuntimeError else type(exc).__name__))
