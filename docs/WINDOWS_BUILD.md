# Windows 本地构建 NAS 的 Rust 产物

在 Windows 仓库根目录运行以下命令。脚本使用 WSL 内的 Linux 工具链，输出两个可供 Linux x86_64 容器使用的 ELF 文件。它不连接 NAS，不修改容器，也不打包数据库或认证文件。

```powershell
python scripts/build_linux_windows.py
```

当前机器已有一份依赖缓存，可以直接复用。省略 `--crates` 时，脚本从 crates.io 取回缺失的依赖，并依据两份 Cargo.lock 校验 SHA-256。传入 `--crates` 时，该目录只读，必须已有全部依赖。

```powershell
python scripts/build_linux_windows.py --distro UbuntuBaseWsl1 --crates D:/nas/output/v2-build-20261213/v2-deps/crates
```

## 环境与隔离

- Windows 需要 Python 3.11 或更高版本、WSL、curl.exe，源码位于 WSL 可以读取的本地磁盘。默认选择当前 WSL 发行版，实测环境为 Ubuntu 24.04 amd64、WSL 1。
- Ubuntu 需要可用的 apt 包索引、curl、bash、awk、tar、dpkg-deb、flock、sha256sum、OpenSSL 3 动态库，以及 /tmp 的写入和执行权限。第一次使用要能下载 Rust 和 Ubuntu 开发包。脚本不运行 apt install，不修改发行版的配置或全局 Rust 工具链。
- 默认工作目录为仓库同级的 `output/v2-linux-local`。自定义 `--work` 只接受同级 `output` 内的独立子目录，请使用绝对路径。不要指定已有业务目录。Windows 端检查输出路径和链接，WSL 端仅复用当前用户拥有的 `/tmp/nas-market-v2.XXXXXXXX` 私有临时目录。WSL 清理临时目录后，工具链会在下次构建时重新解包。
- 工具链使用 Rust 1.88.0、GCC 13。Ubuntu 开发包取自当前 Noble apt 索引并核对 SHA-256，Rust 工具链核对发布清单中的固定 SHA-256。两个 Rust 工程均使用 `cargo build --release --frozen`，优化级别 1，5 个并发任务。扩展使用 PyO3 abi3-py39，并动态链接 OpenSSL 3。

## 交付和复核

构建成功后，默认目录 `D:/nas/output/v2-linux-local/dist` 包含以下三个文件。

| 文件 | 在 V2 容器中的用途 |
| --- | --- |
| `nas-market-run` | Rust 启动器，镜像内安装到 /usr/local/bin，权限 0755 |
| `nasmarket_scan_native.abi3.so` | Rust Python 扩展，镜像内放到 /app 或 Python 导入目录 |
| `SHA256SUMS` | 传输到独立构建目录后用 `sha256sum -c SHA256SUMS` 校验 |

实测两个文件均为 ELF64 x86_64，最高引用 GLIBC_2.39。目标镜像须提供兼容的 glibc、libgcc_s、libssl.so.3 和 libcrypto.so.3。每次重构后以 readelf 输出及目标容器的实际导入检查为准，不能仅凭 CPU 架构判断兼容性。此流程构建服务端 Rust 启动器和扩展，前端、WASM、Python 依赖和 Docker 镜像仍独立构建。

在匹配的隔离镜像内可运行以下验证。路由测试使用临时目录，不能替代真实行情或交易功能验收。

```sh
python3 -c 'import nasmarket_scan_native as n; n.bind_sqlite(); from app import native_cache as c; assert all((c.read_local, c.write_local, c.job_session))'
python3 scripts/check_v1_routes.py
```
