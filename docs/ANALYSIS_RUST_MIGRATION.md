# V2 盘面分析业务迁移（阶段二）

阶段一基线 `e73c8a9e37963f5b2c35b51eb1949d4dd90a75d843d02ba243f06feafcf1d957`。没有替换缠论算法、复写已有中枢/背驰逻辑、修改数据库或对外接口，也没有发布到 NAS。

## 生产调用路径

- `native/scan/src/analysis_orchestration.rs` 统一参考/比较周期（含 A 股 240m→日线规则）、展开采样窗口、数据预检、时区与收线检查。缺失/过期、重复时间、交易时段缺口沿用原 `analysis_valid_bars` / `sample_issues`；不根据未来 K 线补造信号。保留现有 Python `datetime`/`ZoneInfo` 的精确历史时区、DST 和小数时间戳行为，再传给 Rust 的缺口与收盘判定。
- `analysis_windows.rs` 的原闭合 K 线和逐步扩展逻辑仅抽取调用函数，原 `analysis_adaptive_strokes` 接口不变；返回最终 preview 使用的确切 OHLCV 窗口，确保成交量、端点和参考结构使用同一份历史，不再由 Python 闭包复制最后一次窗口。Rust 逐点复核 K 线时间和价位是否一致，不一致仍返回 409。
- 原 `chan_report`/`chan_service`/`chan_retest_checks` 算法不变：只在非 strict 的 5m、存在未完成回试且非 stale 时请求 1m 参考数据。周期、行情源、时段、复权不一致不能提供复核；现有 1m 复核引擎先截断至上级已知 K 线。下级结构按需读取，明确区分 unavailable / incompatible / insufficient / observed，不把回看端点当成当时的信号。
- 复用同一 Rust 收线处理于主图和 `ReportContext.sample`。复核 key 仍取原 symbol / mode / adjustment / evidence（忽略展示 inclusion）/ 完整 OHLCV 的 Python `json.dumps(sort_keys=True)` 字节再 SHA-256。整数、浮点、Unicode、空白及字段排序全部保留；可选图示、审计与下级参考不改变 key。Rust 统一参考平台提案组装、预检、冲突判定、绘图参考和 AI 报告选择。
- `app/market_analysis.py` 从 395 行降至 227 行，剩余主要为提示词、Pydantic 输入模型、HTTP 响应/任务提交适配、外部数据和 AI 接入。`app/structure.py` 的采样业务已改为同一 Rust 入口，独立 AI 复核仍保留原适配器。不声称无 Python/GIL；保留兼容绑定直到通过路由阶段验收。

## 验收（Rust 1.88.0，FastAPI 0.115.12）

```sh
cargo build --release --locked --manifest-path native/scan/Cargo.toml
# 使用新编译的 nasmarket_scan_native.so，并按 CI 固定 V1 参考源码。
# 旧页 I/O 回退在离线测试中应立刻失败，不连接任何真实服务。
export MARKET_INTERNAL_URL=http://127.0.0.1:1
export NAS_MARKET_V1_REFERENCE=/path/to/frozen-v1
for f in test_market_analysis.py test_market_analysis_orchestration.py 'test_analysis_*.py' 'test_chan_*.py' test_structure_liquidity.py test_industry_native.py test_radar.py test_worker_dispatch.py; do
    python -m unittest discover -s tests -p "$f" -v
done
python scripts/check_market_analysis_orchestration.py \
    --baseline-source /path/to/prior-v2 \
    --baseline-extension /path/to/prior-extension \
    --candidate-extension /path/to/new-extension --benchmark
# 已安装 web 的锁定依赖时：
node web/test-chan-geometry.mjs
node web/test-chan-views.mjs
```

- 优化版扩展实际载入成功。126 项测试通过：盘面分析 16、阶段二新增 7、分析各组件 32、缠论各组件 32（含凭证 `/api/v1/chan`）、结构/行业 15、行业 native 10、雷达 9、worker 分发 5。新增实际看盘与 TLS 测试应用（临时 FakeBroker，未发送订单）覆盖授权、结构一致性、overlay key、已知/未来 K 线边界，并通过 Rust `analysis_dispatch` 回放共享提交/轮询队列与校验。
- 使用原生扩展分别独立进程执行旧 V2 和本阶段版本，381 个固定样本的有序 JSON、异常与 provider 调用记录完全匹配。覆盖周期/模式/展开、DST 前后收盘、无效及小数时间、数据缺口、重复/缺失记录、旧页不可用与版本变化、可选下级证据、六笔标注、错误 key、报告上下文与提交冲突。固定窗口微基准 7 组，每组 15 次：旧版中位 0.473ms，新版 0.502ms，约 +0.029ms，仅是本地离线样本，未测真实行情/AI 延时，不宣称加速。
- Node 几何与视图检查通过，涵盖确认时钟、递归层级、截取快照与设置恢复。真实生成路由 247 条，内容及 SHA-256 `c6717fa3c7c3a81f6ed2fa6e3f2ca42365e35cfe00b14517e1f03c668326decd` 与阶段一及初始基线一致。
- 未测试真实 NAS 容器、真实行情/AI、未部署。私有 Unix socket 仍受云环境限制；验证了其原生分发函数，而非声称生产套接字端到端通过。`scripts/review_features.py --check-chan-image` 是 NAS 镜像核对，待授权部署环境执行。
