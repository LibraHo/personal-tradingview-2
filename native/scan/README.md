# Rust 扫描试点

现有扫描规则通过 `app.indicators.sma` 计算收盘价 SMA 和成交量均线。Rust 扩展复用这些入口，用与 CPython 相同的加法顺序计算每个窗口。CPython 3.11 和 3.12 的浮点求和算法不同，扩展分别实现两者，以保持阈值附近的扫描结果一致。扩展处理有限浮点数和空值，整数及其他类型交回 Python。

扫描规则的条件判断也可按批交给 Rust。支持 12 种比较和交叉条件，保留空值、相等和前一根 K 线的判断语义。超过浮点精确表示范围的整数及自定义数值类型整列交回 Python。

仓库镜像默认安装扩展并启用 SMA 与条件比较。源码启动可在安装扩展后独立设置 `NAS_MARKET_RUST_SMA=1` 和 `NAS_MARKET_RUST_COMPARE=1`。对应变量取消或设为 `0` 后重启进程即可回退。Rust SMA 只在 CPython 3.11 和 3.12 上启用。

## 复现

在仓库根目录准备项目的 Python 虚拟环境和 Rust 工具链，然后运行以下命令。

```bash
source .venv/bin/activate
python -m pip install maturin==1.9.4
maturin develop --manifest-path native/scan/Cargo.toml --release --locked

NAS_MARKET_RUST_SMA=0 NAS_MARKET_RUST_COMPARE=0 python -m scripts.benchmark_scanner --profile
NAS_MARKET_RUST_SMA=1 NAS_MARKET_RUST_COMPARE=0 python -m scripts.benchmark_scanner
NAS_MARKET_RUST_SMA=1 NAS_MARKET_RUST_COMPARE=1 python -m scripts.benchmark_scanner
NAS_MARKET_RUST_SMA=1 NAS_MARKET_RUST_COMPARE=1 python -m unittest discover -s tests -p 'test_native_*.py' -v
```

检查输出中的 `sma_backend` 和 `comparison_backend` 是否与启用的开关相符，再比较 `scan_results_sha256`。该摘要涵盖每个标的的完整扫描返回值，包括信号、指标值与时间戳。

通过 `/api/scanner` 的试点测试用同一批缓存数据提交两次手动扫描，对照 Python 和 Rust 任务结果。两次任务均完成，临时 SQLite 中的行情记录逐行相同，监控事件数为零。真实 NAS 与 OpenD 的端到端耗时待实测。

基准使用固定种子生成 128 个标的，每个标的含 512 根日 K 线。规则同时使用价格上穿 SMA50、MACD 柱线为正和成交量高于 20 日均线。数据写入临时 SQLite，以现有读缓存和交易时段标注函数走完整的离线计算路径。每个计时先预热一次，再取 7 次运行的中位数。内存值为整个基准进程的峰值，包含数据生成和校验。基准没有连接 OpenD。

## 第一阶段云端结果

在 Linux x86-64、CPython 3.12.14、Rust 1.88.0 上分别按 Python → Rust 和 Rust → Python 的顺序各测一轮。下表给出两轮中位数的范围。

| 项目 | Python | Rust SMA |
|---|---:|---:|
| 单标的 SMA50 | 0.707–0.718 ms | 0.079–0.080 ms |
| 单标的 SQLite 历史读取和解析 | 2.891–2.896 ms | 2.874–3.037 ms |
| 批量 SQLite 读取和解析 | 388–395 ms | 391–414 ms |
| 批量交易时段标注 | 167–170 ms | 175–178 ms |
| 批量扫描计算 | 369–371 ms | 236–243 ms |
| 本地缓存扫描全流程 | 917–963 ms | 822–849 ms |
| 基准进程峰值内存 | 254.6 MiB | 255.0–255.4 MiB |

四次运行都命中 16 个标的，完整扫描输出的 SHA-256 均为 `0b970e77f3b19b902004fb729a07638562397e1b986d7427c3a4eed1dc24488f`。读取、解析和标注仍占了大部分本地缓存扫描时间。

## 批量条件判断云端结果

在同一云端平台上使用相同数据，按 Python → Rust SMA → Rust SMA 与 Rust 条件判断、再按相反顺序各测一轮。下表给出两轮中位数的范围。

| 项目 | Python | Rust SMA | Rust SMA 与条件判断 |
|---|---:|---:|---:|
| 批量扫描计算 | 347–353 ms | 222–241 ms | 124–128 ms |
| 本地缓存扫描全流程 | 900–930 ms | 776–826 ms | 675–676 ms |
| 基准进程峰值内存 | 254.8–255.1 MiB | 254.6–255.2 MiB | 254.6–255.1 MiB |

六次运行的完整扫描输出与第一阶段的摘要一致。与仅启用 Rust SMA 相比，新增条件判断将本地缓存扫描全流程耗时降低约 13%–18%。

## SQLite 读取与交易时段标注

SQLite 读取每批解析一次复权口径并按行情源复用时间标签。时段标注复用同一交易日的收盘边界，周线和月线每批只排序一次交易日历。这些优化也适用于默认的 Python 扫描配置。

两项 Rust 加速均开启，使用同一份 128 标的 × 512 根日 K 线数据，按旧版 → 优化版 → 优化版 → 旧版测量。首次全流程时间记录在填充 SQLite 后第一次遍历时，其余时间为预热后每轮 7 次测量的中位数。

| 项目 | 优化前 | 优化后 |
|---|---:|---:|
| 批量 SQLite 读取和解析 | 399–429 ms | 241 ms |
| 批量交易时段标注 | 173–175 ms | 86–89 ms |
| 首次本地缓存扫描全流程 | 695–738 ms | 468–474 ms |
| 预热后本地缓存扫描全流程 | 717–753 ms | 478–479 ms |

按两轮分别配对，预热后的全流程耗时降低约 33%–36%。四次运行的 `cached_bars_sha256`、`annotated_bars_sha256` 和 `scan_results_sha256` 分别一致，均命中 16 个标的。另对比了 1,890 批不同时段、交易日类型和周期的标注，输出和缺失日历错误均与优化前一致。

## 进程内读取和时段

同一扩展提供近期、向前翻页和闭区间三类只读缓存查询。进程内包装器绑定应用已经加载的 SQLite 实例，避免读写双方分开管理同一个 WAL 文件的锁。仅在临时内存数据库上加载已导入的本地扩展；无法绑定时沿用 Python 缓存读取。所有常规时段扫描周期都可直接在 Rust 中计算开盘边界、收盘时间和确认标记。支持美股半日、A 股午休、周月末交易日及盘后交易日期切换，保留其他 K 线字段。非整数时间戳等兼容输入沿用 Python 的时间语义。设置 NAS_MARKET_RUST_HISTORY 或 NAS_MARKET_RUST_SESSIONS 为 0 可以分别回退，JSON 摘要及完整任务计时见 [完整扫描对照](../../docs/SCAN_PARITY.md)。
