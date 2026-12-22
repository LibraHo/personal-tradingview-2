#!/bin/bash
# Called by build_linux_windows.py. Do not source this file.
set -euo pipefail
umask 077
export LC_ALL=C
repo=$1
revision=$2
work=$PWD
[[ "$(uname -m)" = x86_64 && "$(. /etc/os-release && echo "$VERSION_ID")" = 24.04 ]] || {
    echo "Requires Ubuntu 24.04 amd64 under WSL" >&2; exit 1
}
if [[ ! -f .wsl-path || ! -d $(cat .wsl-path) ]]; then
    mktemp -d /tmp/nas-market-v2.XXXXXXXX > .wsl-path
fi
root=$(cat .wsl-path)
[[ "$root" =~ ^/tmp/nas-market-v2\.[a-zA-Z0-9]{8}$ && ! -L "$root" &&
   "$(stat -c '%u:%a' "$root")" = "$(id -u):700" ]] || {
    echo "Invalid build cache. Select a separate --work directory." >&2; exit 1
}
exec 9>"$root/build.lock"
flock -n 9 || { echo "Build already running" >&2; exit 1; }
mkdir -p "$root"/{sys,cargo,tmp} downloads
export HOME="$root" TMPDIR="$root/tmp"
export PATH="$root/toolchain/bin:$root/sys/usr/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH="$root/sys/usr/lib/x86_64-linux-gnu"
export CARGO_HOME="$root/cargo" CARGO_TARGET_DIR="$root/target" CARGO_BUILD_JOBS=5
export CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_DEBUG=0 PYO3_NO_PYTHON=1
export OPENSSL_NO_VENDOR=1 OPENSSL_INCLUDE_DIR="$root/sys/usr/include"
export OPENSSL_LIB_DIR="$LD_LIBRARY_PATH" OPENSSL_STATIC=0

fetch() {
    local file="$1" hash="$2" url
    shift 2
    if [[ -f "$file" ]] && echo "$hash  $file" | sha256sum -c --status; then return; fi
    for url in "$@"; do
        if curl -fsSL --retry 2 --max-time 300 "$url" -o "$file.part" &&
           echo "$hash  $file.part" | sha256sum -c --status; then
            mv "$file.part" "$file"
            return
        fi
    done
    echo "Could not download and verify $file" >&2
    exit 1
}

# Use the original Noble release's package entries in the local apt cache.
# dpkg-deb extracts only. No package install or source configuration is changed.
if [[ ! -f "$root/prepared" ]]; then
    packages=(gcc-13-x86-64-linux-gnu cpp-13-x86-64-linux-gnu libgcc-13-dev
              binutils-x86-64-linux-gnu libc6-dev linux-libc-dev libssl-dev
              libisl23 libmpc3 libmpfr6 libbinutils libctf-nobfd0 libctf0
              libgprofng0 libjansson4 libsframe1 libcrypt-dev xz-utils)
    for pkg in "${packages[@]}"; do
        read -r hash path < <(apt-cache show "$pkg" |
            awk '/^Filename: /{file=$2} /^SHA256: /{hash=$2} END{print hash,file}')
        [[ "$hash" =~ ^[0-9a-f]{64}$ && "$path" == pool/main/* ]] || {
            echo "No apt package metadata for $pkg in the selected distro" >&2; exit 1
        }
        deb="downloads/${path##*/}"
        fetch "$deb" "$hash" "https://mirrors.tuna.tsinghua.edu.cn/ubuntu/$path" \
              "https://archive.ubuntu.com/ubuntu/$path"
        dpkg-deb -x "$deb" "$root/sys"
    done
    for bin in ar ranlib as ld nm strip readelf; do
        ln -sfn "x86_64-linux-gnu-$bin" "$root/sys/usr/bin/$bin"
    done
    for lib in crypto ssl; do
        ln -sfn "/usr/lib/x86_64-linux-gnu/lib$lib.so.3" "$LD_LIBRARY_PATH/lib$lib.so.3"
    done
    sed -i "s@ /usr/lib/x86_64-linux-gnu/libc_nonshared.a@ $LD_LIBRARY_PATH/libc_nonshared.a@g" "$LD_LIBRARY_PATH/libc.so"
    cat > "$root/sys/usr/bin/cc" <<'SH'
#!/bin/sh
p="$(dirname "$0")/.."
exec "$p/bin/x86_64-linux-gnu-gcc-13" -B"$p/bin/" -B"$p/lib/x86_64-linux-gnu/" -isystem "$p/include/x86_64-linux-gnu" -isystem "$p/include" "$@"
SH
    chmod +x "$root/sys/usr/bin/cc"
    ln -sfn cc "$root/sys/usr/bin/gcc"
    # SHA-256 for Linux x86_64 components in the rust-1.88.0 release manifest.
    while read -r part hash; do
        name="$part-1.88.0-x86_64-unknown-linux-gnu"
        fetch "$part.tar.xz" "$hash" "https://static.rust-lang.org/dist/2025-06-26/$name.tar.xz"
        tar xJf "$part.tar.xz" -C "$root"
        (cd "$root/$name" && ./install.sh --prefix="$root/toolchain" --disable-ldconfig)
    done <<'HASHES'
rustc b049fd57fce274d10013e2cf0e05f215f68f6580865abc52178f66ae9bf43fd8
cargo 856962610ee821648cee32e3d6abac667af7bb7ea6ec6f3d184cc31e66044f6b
rust-std 36d7eacf46bd5199cb433e49a9ed9c9b380d82f8a0ebc05e89b43b51c070c955
HASHES
    rustc -V
    cargo -V
    touch "$root/prepared"
fi

vendor="$root/vendor"
if [[ -f "$vendor/.complete" && "$(cat "$vendor/.complete")" != "$revision" ]]; then
    vendor="$root/vendor-$revision"
fi
if [[ ! -f "$vendor/.complete" ]]; then
    mkdir -p "$vendor"
    tar xf vendor.tar -C "$vendor"
    echo "$revision" > "$vendor/.complete"
fi
cat >"$CARGO_HOME/config.toml" <<EOF
[source.crates-io]
replace-with = "vendor"
[source.vendor]
directory = "$vendor"
[net]
offline = true
EOF
cd "$repo"
cargo build --manifest-path native/scan/Cargo.toml --release --frozen --features pyo3/abi3-py39
cargo build --manifest-path native/launcher/Cargo.toml --release --frozen
mkdir -p "$work/dist"
cd "$work/dist"
cp "$CARGO_TARGET_DIR/release/libnasmarket_scan_native.so" nasmarket_scan_native.abi3.so.tmp
cp "$CARGO_TARGET_DIR/release/nas-market-run" nas-market-run.tmp
mv -f nasmarket_scan_native.abi3.so.tmp nasmarket_scan_native.abi3.so
mv -f nas-market-run.tmp nas-market-run
for file in nasmarket_scan_native.abi3.so nas-market-run; do
    readelf -h "$file" | grep -E 'Class|Machine'
    readelf -d "$file" | grep NEEDED
    readelf --version-info "$file" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1
done
readelf -Ws nasmarket_scan_native.abi3.so | grep PyInit_nasmarket_scan_native
sha256sum nas-market-run nasmarket_scan_native.abi3.so > SHA256SUMS
cat SHA256SUMS
