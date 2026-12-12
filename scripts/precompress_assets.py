"""Create gzip variants for the Rust static server during image assembly."""
from pathlib import Path
import gzip


def build(root):
    output = root / "gzip"
    output.mkdir(exist_ok=True)
    for asset in (root / "assets").iterdir():
        if asset.suffix not in {".js", ".css", ".wasm"} or asset.stat().st_size < 4096:
            continue
        data = asset.read_bytes()
        packed = gzip.compress(data, compresslevel=9, mtime=0)
        if len(packed) < len(data):
            (output / asset.name).write_bytes(packed)


if __name__ == "__main__":
    build(Path("app/static"))
