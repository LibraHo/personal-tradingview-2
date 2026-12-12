# NAS Market V2

V2 的目标是用 Rust 重写服务端、浏览器业务界面和 K 线引擎，保留 V1 的功能与交互。OpenD 继续独立运行。当前版本沿用 V1 的看盘和交易入口。12 组功能已接入 Rust，239 条 HTTP 方法与路径组合和 2 个 WebSocket 入口已与 V1 清单核对。真实 NAS、OpenD 和账户联机验收仍需授权环境。

主图由 V2 直接创建。自有 [Rust 图表引擎](native/chart/README.md) 通过 WASM 与浏览器的 Canvas 绑定协作。生产包不加载 Lightweight Charts，开发依赖保留其类型和对照样例。页面仍使用 React 和 TypeScript，部分服务仍经 Python 适配。

- [12 组功能的进度与剩余工作](docs/REMAINING.md)
- [架构、界面语言与迁移计划](docs/DESIGN.md)
- [V1 → V2 接口对照](docs/ROUTES.md)
- [扫描内核与云端基准](native/scan/README.md)
- [完整手动扫描的 V1/V2 对照与复现](docs/SCAN_PARITY.md)
- [V1 参考文档与操作说明](https://github.com/LibraHo/personal-tradingview-docker/tree/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs)

## 构建通用镜像

`docker build -t nas-market-v2 .` 使用 BuildKit 在容器内编译 Rust 启动器和扩展，并构建浏览器应用。若构建网络需要代理签发的证书，可以通过 `docker build --secret id=build_ca,src=/path/to/ca-bundle.pem -t nas-market-v2 .` 提供包含公共根证书及代理根证书的完整信任链。构建步骤临时挂载该文件。运行镜像沿用基础镜像的信任链。

通用镜像中的扩展仅用于该 Linux 运行环境。NAS 配方仍为本地基础镜像构建兼容的 manylinux 扩展。OpenD 保持独立运行。

## 本地只读看盘

从源码启动看盘需要 Rust 工具链。在仓库根目录执行以下命令。应用使用自己的数据目录。仓库随附与当前前端对应的静态文件，修改前端或 WASM 后，在 web 目录执行 npm run build:static 更新随仓库发布的文件。通用和 NAS 镜像均从当前源码构建前端。

```bash
python -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements.txt -r requirements-dev.txt maturin==1.9.4
maturin develop --manifest-path native/scan/Cargo.toml --release --locked
mkdir -p data
export DB_PATH="$PWD/data/market.sqlite3"
export MARKET_DATA_PROVIDER=disabled BROKER_PROVIDER=disabled
cargo build --manifest-path native/launcher/Cargo.toml --release --locked
native/launcher/target/release/nas-market-run chart --local-port 8089
```

Linux 本地看盘使用与镜像相同的 Rust 入口。`--local-port 8089` 只绑定 `127.0.0.1`，可在另一终端运行 `native/launcher/target/release/nas-market-run health-chart --local-port 8089` 检查。合并部署沿用 8000 和 8443 端口。

正式行情源、复权和历史缓存的 scope 必须一致。要对照现有数据，先用 SQLite backup 创建独立快照，再使用与快照相同的行情源配置。NAS 试运行使用独立 Compose 项目、数据目录和宿主端口。

## 源码运行交易网关

交易网关使用 Rust 执行平台认证、会话校验、工单预览、确认提交及未知回执核对。通用和 NAS 镜像已安装扩展。从源码运行交易网关或执行全部测试，使用上述看盘步骤构建的同一扩展。更新 Rust 源码后重新构建。

```bash
python -m pip install maturin==1.9.4
maturin develop --manifest-path native/scan/Cargo.toml --release --locked
```

## Rust 历史读写

通用镜像和 NAS 市场应用的构建配方会安装 Rust 扩展。看盘近期行情、历史翻页、指定日期窗口与手动扫描通过进程内只读 SQLite 连接按同一组复合键取数。Rust 计算美股与 A 股的时段、交易日和收盘确认。Rust 使用同一 SQLite 实现在事务内写入历史下载和实时修正，并处理 K 线与报价标准化、筹码、逐笔和期权成交量。Python 入口仍负责行情源调用、权限、复权路由和刷新调度。缓存初始化、保留期限清理和状态明细也使用同一扩展。可选的 Axum 回环服务共用同一个 Rust 查询库，提供近期窗口读取。

```bash
cargo build --manifest-path native/cache/Cargo.toml --release --locked
python scripts/check_history.py --rust-reader native/cache/target/release/nas-market-cache
```

单独验证 HTTP 读取时，先初始化 V2 数据库，在两个进程中设置同一绝对路径的 DB_PATH 和同一 NAS_MARKET_CACHE_PORT（例如 3101）。运行上面构建的 Rust 程序，再启动看盘服务。取消端口变量后，近期读取也走进程内路径。设置 NAS_MARKET_RUST_HISTORY=0 后重启可对照 SQLite 读取。时段标注直接使用 Rust，冻结的 V1 提供独立的对照实现。

## 验收

普通分支推送检查 Rust 服务与 WASM 编译、Python 语法、前端构建和随仓库发布的静态文件。合并请求、标签推送和手动触发 `V1 parity` 时执行完整回归。仅手动勾选 `benchmark` 时测量完整扫描速度。

```bash
python scripts/check_v1_routes.py
python -m unittest discover -s tests -v
(cd web && npm ci && npm run build)
```

CI 另行编译 Rust 扩展、运行前端测试和构建通用 Docker 镜像。随仓库发布的 NAS 镜像配方依赖 NAS 上的本地 OpenD 基础镜像。行情权限、交易账户和真实成交以 NAS 单独验收为准。
