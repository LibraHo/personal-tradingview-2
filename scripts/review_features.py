"""Build an offline V2 trial overlay. Run with --apply to update only the review container."""
import argparse
import gzip
import hashlib
import io
import os
import json
from pathlib import Path
import re
import shlex
import subprocess
import tarfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = 'nas-market-v2-review'
BASE = 'nas-market:v2.0.0-rc.1_nas.5'
if zipfile.is_zipfile(Path(__file__).parent):
    with zipfile.ZipFile(Path(__file__).parent) as package:
        VERSION = package.read('version').decode('ascii')
else:
    VERSION = json.loads((ROOT/'web/package.json').read_text(encoding='utf-8'))['version']
if not re.fullmatch(r'[0-9]+[.][0-9]+[.][0-9]+(?:-recovery[.][0-9]+)?', VERSION):
    raise ValueError('Expected major.minor.patch or major.minor.patch-recovery.N')
IMAGE = 'nas-market:v'+VERSION
CHECKS = ['check_feature_review.py','check_trial_analysis.py','check_trial_restore.py','check_trial_tls.py']


def bundle():
    if zipfile.is_zipfile(Path(__file__).parent):
        with zipfile.ZipFile(Path(__file__).parent) as package:
            return package.read('features.tar.gz')
    files = {'Dockerfile': (f'FROM {BASE}\nLABEL org.opencontainers.image.version="v{VERSION}"\n'
                            'COPY nasmarket_scan_native.abi3.so /app/\n'
                            'COPY app/ /app/app/\n'
                            'COPY checks/ /opt/feature-checks/\n').encode()}
    extension = Path(os.environ.get('NAS_MARKET_NATIVE', ROOT/'native/scan/target/release/libnasmarket_scan_native.so'))
    files['nasmarket_scan_native.abi3.so'] = extension.read_bytes()
    if not files['nasmarket_scan_native.abi3.so'].startswith(b'\x7fELF'):
        raise ValueError('Expected the Linux Rust extension')
    for name in ('main','market_analysis','radar','structure','industry_liquidity','ledger','scan_api'):
        path = 'app/'+name+'.py'
        files[path] = (ROOT/path).read_bytes()
    files['app/scan_catalog.json'] = (ROOT/'app/scan_catalog.json').read_bytes()
    for name in CHECKS:
        files['checks/'+name] = (ROOT/'scripts'/name).read_bytes()
    for name in ('test_structure_liquidity.py', 'chan_reference.py', 'replay_chan.py', 'test_chan_geometry.py', 'test_chan_scan.py'):
        files['checks/'+name] = (ROOT/'tests'/name).read_bytes()
    static = ROOT/'app/static'
    files['app/static/index.html'] = (static/'index.html').read_bytes()
    if f'name="application-version" content="{VERSION}"'.encode() not in files['app/static/index.html']:
        raise ValueError('Unexpected static asset version')
    for asset in sorted((static/'assets').iterdir()):
        if asset.suffix not in {'.js','.css','.wasm','.svg','.png','.woff2'}:
            raise ValueError('Unexpected file '+asset.name)
        data = asset.read_bytes()
        files['app/static/assets/'+asset.name] = data
        if asset.suffix in {'.js','.css','.wasm'} and len(data)>=4096:
            packed = gzip.compress(data,mtime=0)
            if len(packed)<len(data):
                files['app/static/gzip/'+asset.name] = packed
    for name,data in files.items():
        if name.endswith('.py'):
            compile(data,name,'exec')
    output = io.BytesIO()
    with tarfile.open(fileobj=output,mode='w') as tar:
        for name,data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info,io.BytesIO(data))
    return gzip.compress(output.getvalue(),mtime=0)


def remote(command, data=None, timeout=120):
    cmd=['ssh','-o','BatchMode=yes','-o','ConnectTimeout=7','zspace-nas',command]
    return subprocess.run(cmd,input=data or b'',stdout=subprocess.PIPE,
                          check=True,timeout=timeout).stdout.decode().strip()


def inspect(field):
    return remote('docker inspect --format '+shlex.quote('{{'+field+'}}')+' '+PROJECT)


def check():
    if inspect('.State.Health.Status')!='healthy':
        raise RuntimeError('Trial is not healthy')
    if inspect('.HostConfig.NetworkMode')!=PROJECT+'_review':
        raise RuntimeError('Unexpected trial network')
    if inspect('index .Config.Labels "com.docker.compose.project"')!=PROJECT:
        raise RuntimeError('Trial project mismatch')
    return inspect('.Config.Image')


def verify_chan_image():
    # Check the exact image without touching the running service or mounting user data.
    image_id = remote("docker image inspect -f '{{.Id}}' "+IMAGE)
    if not re.fullmatch(r'sha256:[0-9a-f]{64}', image_id):
        raise RuntimeError('Invalid image digest')
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode='w:gz') as tar:
        for name in ('test_chan_geometry.py', 'test_chan_scan.py', 'replay_chan.py', 'chan_reference.py'):
            tar.add(ROOT/'tests'/name, arcname=name)
    run = ('docker run --rm -i --network none --read-only --tmpfs /tmp:rw,mode=1777,size=64m '
           '--cap-drop ALL --security-opt no-new-privileges --memory 512m -e PYTHONPATH=/app '
           '--entrypoint sh '+image_id+" -c 'cd /tmp && tar xzf - && python3 -B -m unittest -f -v test_chan_geometry test_chan_scan'")
    remote(run, data.getvalue(), timeout=240)
    print('Chan geometry and scanner passed', IMAGE, image_id)


def apply(data):
    current = check()
    if current==IMAGE:
        print('Trial already uses',IMAGE)
        return
    if current!=BASE and not re.fullmatch(r'nas-market:v[0-9]+[.][0-9]+[.][0-9]+',current):
        raise RuntimeError('Unexpected review image')
    if current==BASE and not inspect('.Image').startswith('sha256:0f9be6eec322'):
        raise RuntimeError('Expected the verified R5 review image')
    if remote('docker image inspect --format "{{.Id}}" '+current)!=inspect('.Image'):
        raise RuntimeError('Local review image tag changed')
    folder = inspect('index .Config.Labels "com.docker.compose.project.working_dir"')
    manifest = inspect('index .Config.Labels "com.docker.compose.project.config_files"')
    if not folder.startswith('/') or not re.fullmatch(r'[^,]+\.ya?ml',manifest) or not manifest.startswith(folder+'/'):
        raise RuntimeError('Unexpected review Compose configuration')
    compose = ('cd '+shlex.quote(folder)+' && test -f review.env && REVIEW_IMAGE={image} '
               'docker compose --env-file review.env -p '+PROJECT+' -f '+shlex.quote(manifest))
    if IMAGE not in remote(compose.format(image=IMAGE)+' config --images').splitlines():
        raise RuntimeError('Review Compose does not select the new image')
    remote('docker exec '+PROJECT+' python3 -B -c '+shlex.quote(
        "import importlib.util,os;assert os.path.realpath(importlib.util.find_spec('app.main').origin)==('/app/app/main.py') "
        "and os.environ.get('NAS_MARKET_QUOTE_TRIAL')=='1' and os.environ.get('BROKER_PROVIDER')=='disabled'"))
    print('Building offline review image',flush=True)
    remote('docker build --network none --pull=false -t '+IMAGE+' -',data,300)
    run = ('docker run --rm --network none --read-only --tmpfs /tmp:rw,mode=1777,size=128m '
           '--cap-drop ALL --security-opt no-new-privileges --memory 896m -e PYTHONPATH=/app '
           '--entrypoint python3 '+IMAGE+' -B ')
    print(remote(run+'-m unittest discover -s /opt/feature-checks -p test_chan_geometry.py'))
    print(remote(run+'-m unittest discover -s /opt/feature-checks -p test_structure_liquidity.py'))
    print(remote(run+'/opt/feature-checks/check_feature_review.py',timeout=210))
    if check()!=current:
        raise RuntimeError('Trial changed during verification')

    def switch(image):
        remote(compose.format(image=image)+' up -d --no-deps --pull never --no-build market',timeout=150)
        for _ in range(45):
            if inspect('.State.Health.Status')=='healthy' and check()==image:
                return
            time.sleep(4)
        raise RuntimeError('Review health check failed')

    try:
        switch(IMAGE)
        remote('docker exec -i '+PROJECT+' python3 -B -',b"""
import json,urllib.request
def read(path):
    with urllib.request.urlopen('http://127.0.0.1:8000'+path,timeout=12) as r:
        return r.read()
assert b'name="application-version" content="__VERSION__"' in read('/')
for market in ('CN','US'):
    data=json.loads(read('/api/radar/heatmap?kind=liquidity&market='+market))
    assert data['market']==market and isinstance(data['days'],list)
""".replace(b"__VERSION__",VERSION.encode("ascii")))
    except (Exception,KeyboardInterrupt):
        print('Review update failed. Attempting rollback to previous image.',flush=True)
        switch(current)
        raise
    print('Review running on',IMAGE,'(review.env unchanged)')


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--apply',action='store_true')
    parser.add_argument('--portable',type=Path)
    parser.add_argument('--output',type=Path)
    parser.add_argument('--check-chan-image',action='store_true',help='Test current V2 image on NAS without switching services')
    args=parser.parse_args()
    if args.check_chan_image:
        if args.apply or args.portable or args.output or zipfile.is_zipfile(Path(__file__).parent):
            parser.error('--check-chan-image runs alone from a source checkout')
        verify_chan_image()
        raise SystemExit(0)
    data=bundle()
    print('Review bundle SHA256',hashlib.sha256(data).hexdigest(),flush=True)
    if args.output:
        args.output.write_bytes(data)
    if args.portable:
        with zipfile.ZipFile(args.portable, 'w') as package:
            package.writestr('__main__.py',Path(__file__).read_bytes())
            package.writestr('version',VERSION)
            package.writestr('features.tar.gz',data)
    if args.apply:
        try:
            apply(data)
        except subprocess.CalledProcessError as exc:
            if exc.returncode==255:
                raise SystemExit('SSH unavailable. Check access to zspace-nas and the trial status.') from None
            raise
