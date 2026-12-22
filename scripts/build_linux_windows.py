r"""Windows + Ubuntu 24.04 WSL -> Linux amd64 Rust binaries, without system installs.

Run with Python 3.11+ on Windows:
  python scripts/build_linux_windows.py [--crates D:\path\to\verified\crate\cache]
Output is under ../output/v2-linux-local/dist by default. The Python runtime,
web assets and container image are assembled separately on the target host.
"""
import argparse
import concurrent.futures
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tarfile
import tomllib

REPO = Path(__file__).resolve().parents[1]


def download(package):
    (name, version), sha = package
    file = f'{name}-{version}.crate'
    path = crates / file
    if path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == sha:
        return path
    if args.crates:
        raise ValueError('missing or invalid file in read-only cache: ' + file)
    temp = path.with_suffix('.part')
    subprocess.run(['curl.exe', '--fail', '--silent', '--show-error', '--location',
                    '--retry', '2', '--max-time', '300',
                    f'https://static.crates.io/crates/{name}/{file}', '-o', str(temp)], check=True)
    if hashlib.sha256(temp.read_bytes()).hexdigest() != sha:
        raise ValueError('invalid crate: ' + file)
    temp.replace(path)
    return path


def vendor(deps):
    with tarfile.open(cache/'vendor.tmp', 'w') as tar:
        for (name, version), sha in sorted(deps.items()):
            ident = f'{name}-{version}'
            path = crates/(ident+'.crate')
            files = {}
            with tarfile.open(path, 'r:gz') as t:
                for p in t:
                    if p.isdir():
                        continue
                    if not p.isfile() or not p.name.startswith(ident+'/') or '..' in p.name.split('/'):
                        raise ValueError('unsafe path: ' + p.name)
                    b = t.extractfile(p).read()
                    files[p.name[len(ident)+1:]] = hashlib.sha256(b).hexdigest()
                    p.mode &= 0o755
                    tar.addfile(p, io.BytesIO(b))
            data = json.dumps({'files': files, 'package': sha}).encode()
            meta = tarfile.TarInfo(ident+'/.cargo-checksum.json')
            meta.size = len(data)
            tar.addfile(meta, io.BytesIO(data))
    (cache/'vendor.tmp').replace(cache/'vendor.tar')
    print('Verified', len(deps), 'dependency packages', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--work', type=Path, default=REPO.parent/'output'/'v2-linux-local')
    parser.add_argument('--crates', type=Path, help='Read-only directory of existing .crate archives')
    parser.add_argument('--distro', help='Ubuntu 24.04 WSL distribution (default WSL distro if omitted)')
    args = parser.parse_args()
    # Keep all writes below the sibling output folder. Never use the source
    # tree, a filesystem root or a symlinked profile directory as a build cache.
    output = REPO.parent / 'output'
    cache = args.work.resolve()
    if (output.resolve() != output or cache == output or not cache.is_relative_to(output)
            or args.work.absolute() != cache):
        parser.error('--work must be a non-symlinked subdirectory of ' + str(output))
    cache.mkdir(parents=True, exist_ok=True)
    for item in cache.iterdir():
        if item.resolve() != item:
            raise ValueError('unexpected link in build cache: ' + item.name)
    crates = (args.crates or cache/'crates').resolve()
    if not args.crates:
        crates.mkdir(parents=True, exist_ok=True)
    deps = {}
    for crate in ('scan', 'launcher'):
        lock = REPO / 'native' / crate / 'Cargo.lock'
        for dep in tomllib.loads(lock.read_text(encoding='utf-8'))['package']:
            if 'checksum' in dep:
                key = (dep['name'], dep['version'])
                if deps.setdefault(key, dep['checksum']) != dep['checksum']:
                    raise ValueError('conflicting lockfiles: ' + str(key))
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        list(pool.map(download, deps.items()))
    revision = hashlib.sha256(repr(sorted(deps.items())).encode()).hexdigest()
    stamp = cache/'vendor-revision'
    archive = cache/'vendor.tar'
    def signature():
        with archive.open('rb') as stream:
            return revision + ' ' + hashlib.file_digest(stream, 'sha256').hexdigest()
    if not (archive.is_file() and stamp.is_file() and stamp.read_text() == signature()):
        vendor(deps)
        stamp.write_text(signature())
    wsl = ['wsl.exe'] + (['-d', args.distro] if args.distro else []) + ['-e']
    src = subprocess.check_output(wsl + ['wslpath', '-u', str(REPO)], encoding='utf-8').strip()
    script = Path(__file__).with_suffix('.sh').read_text(encoding='utf-8')
    subprocess.run(wsl + ['bash', '-c', script, 'v2-build', src, revision],
                   cwd=cache, check=True)
