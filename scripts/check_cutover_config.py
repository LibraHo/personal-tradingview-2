"""Resolve a proposed Docker Compose cutover in memory. Never start services.

Run on the NAS with the path to a complete stage_v1_backup.py snapshot and
the local candidate image. Neither Compose output nor secret values are logged.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess


def require(ok, msg):
    if not ok:
        raise RuntimeError(msg)


def check(path, image):
    require(path.parent == Path.cwd() / 'sealed' and path.is_dir()
            and not path.name.endswith('.incomplete'), 'Expected completed backup under sealed/')
    manifest = json.loads((path / 'manifest.json').read_text())
    for rel, expected in manifest['files'].items():
        f = (path / rel).resolve(strict=True)
        require(path in f.parents, 'Unexpected backup path')
        digest = hashlib.sha256()
        with f.open('rb') as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b''):
                digest.update(chunk)
        require(digest.hexdigest() == expected, 'Backup digest mismatch')
    print('Sealed manifest verified', flush=True)

    def docker(*args, stdin=None):
        data = subprocess.run(['docker', *args], input=stdin, capture_output=True, timeout=50)
        require(data.returncode == 0, 'Docker inspect or Compose validation failed')
        return json.loads(data.stdout)

    current = docker('inspect', 'nas-market-market-1')[0]
    require(manifest['image'] == current['Image'], 'V1 image changed')
    target = docker('image', 'inspect', image)[0]
    require(target['Os'] == 'linux' and target['Architecture'] == 'amd64', 'Unexpected image platform')
    # Use only the image ID from the local engine. No pull, build, up or network action.
    overlay = f"""services:
  market:
    build: !reset null
    image: "{target['Id']}"
    pull_policy: never
    entrypoint: ["nas-market-run","combined"]
    command: []
    healthcheck:
      test: ["CMD","nas-market-run","health-combined"]
"""
    base = ['compose', '-p', 'nas-market-v2', '--project-directory', str(path),
            '--env-file', str(path / '.env')]
    for name in ('docker-compose.yml', 'docker-compose.trade.yml', 'docker-compose.opend-login.yml'):
        base.extend(['-f', str(path / name)])
    model = docker(*base, '-f', '-', 'config', '--format', 'json', stdin=overlay.encode())
    require(set(model['services']) == {'market'}, 'Unexpected services')
    service = model['services']['market']
    require('build' not in service and service['image'] == target['Id'] and
            service['entrypoint'] == ['nas-market-run', 'combined'] and
            service['healthcheck']['test'] == ['CMD', 'nas-market-run', 'health-combined'],
            'Unexpected image entrypoint or health command')
    env = service['environment']
    live = dict(entry.split('=', 1) for entry in current['Config']['Env'])
    require(all(live.get(key) == value for key, value in env.items()), 'Compose environment drift')
    old_defaults = docker('image', 'inspect', current['Image'])[0]['Config']['Env']
    old_defaults = dict(item.split('=', 1) for item in old_defaults)
    require(all(key in env or old_defaults.get(key) == value for key, value in live.items()),
            'Additional live overrides absent in Compose')
    require(not any(k in env for k in ('NAS_MARKET_QUOTE_TRIAL', 'NAS_MARKET_SNAPSHOT_DATE')),
            'Unexpected trial options')
    print('Compose environment matches V1, Rust combined entry and probe selected', flush=True)
    current_ports = {(int(port.split('/')[0]), int(binding['HostPort']), binding['HostIp'])
                     for port, bindings in current['HostConfig']['PortBindings'].items()
                     for binding in bindings}
    mapped = {(int(p['target']), int(p['published']), p.get('host_ip', '')) for p in service['ports']}
    require(mapped == current_ports, 'Port or bind address mismatch')
    networks = {model['networks'][key]['name'] for key in service['networks']}
    require(networks == set(current['NetworkSettings']['Networks']), 'Network mismatch')
    require(all('market' in (cfg['Aliases'] or []) for cfg in current['NetworkSettings']['Networks'].values()),
            'Unexpected existing DNS alias')
    mounts = {item['Destination']: item for item in current['Mounts']}
    volumes = {v['target']: v for v in service['volumes']}
    require(mounts.keys() == volumes.keys(), 'Unexpected mount list')
    folders = {'/data': 'data', '/trade-data': 'trade-data', '/tls': 'trade-tls'}
    for dst, mount in mounts.items():
        v = volumes[dst]
        expected = path / folders[dst] if dst in folders else Path(mount['Source'])
        require(Path(v['source']).samefile(expected) and bool(v.get('read_only')) != mount['RW'],
                'Mount source or permissions mismatch')
    print('Bindings, Docker network, market alias and all mount mappings match')
    print('Dry run only. Do not mount the backup. Final sync and explicit cutover approval required.')


if __name__ == '__main__':
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('backup', type=Path)
    args.add_argument('image')
    opts = args.parse_args()
    try:
        check(opts.backup.resolve(), opts.image)
    except Exception as exc:
        raise SystemExit(str(exc) if type(exc) is RuntimeError else type(exc).__name__)
