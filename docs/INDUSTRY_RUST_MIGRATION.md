# V2 行业流动性与资金流迁移（阶段一）

基线 `61e2ddc03e6ee4c13f84b63b3050276f16b4aac3549bf7ef3fff6b7350c72f02`。本阶段不修改外部行情源、交易功能、路由或数据库表结构，也不部署 NAS。

## 生产调用与边界

- `native/scan/src/industry_liquidity.rs` 负责行业快照分页（50 页上限、重复/缺失代码、数据源改变、总数改变、过期与不完整页校验）、日历和收盘时间判定、按日幂等归档、OpenD 已存日线完整性检验、份额和历史相对成交额。旧日线记录仅补缺失的涨跌幅，保留原始成交额、份额、来源、采集时间和名称。复用 Rust `daily_returns`、`flow_totals`、`relative_flow`、`radar_rest`。
- 东方财富全球指数投影、当日行业资金分批（50 个）、目录回退分页（5 页）、最多 20 个历史交易日、连续两次失败停止、部分记录合并与落库、状态恢复和重试窗口由 Rust 决定。复用 `flow_directory` / `flow_merge`；数据源准入保持 `app/radar.py` 的现有规则。CN 的 `limit_pool` 默认可独立使用东方财富，彻底离线测试必须显式设为 `disabled`，不能仅设全局行情源为 `disabled`。
- `app/industry_liquidity.py` 保留 `asyncio` 生命周期和线程/锁、Python HTTP/SDK、事务连接工厂、兼容函数签名与 JSON 序列化。Rust 通过 PyO3 操作同一 Python 字典和 SQLite 连接，无第二份 Python 业务逻辑或独立数据源；旧表、事务与返回字段顺序不变。此处不是无 Python 部署，也不声称消除 GIL 或跨语言开销。
- `/api/radar/liquidity` 仍经过私有 ASGI 兼容绑定，`/api/radar/heatmap?kind=liquidity` 在 Rust 监听器可经 `market_dispatch → scanner_dispatch → app.state.radar_query` 调用相同 Rust 扩展。直接 HTTP 回退清理留待路由逐项验收阶段。

## 离线验收（Rust 1.88.0，FastAPI 0.115.12，Granian 2.8.10）

```sh
cargo build --release --locked --manifest-path native/scan/Cargo.toml
# 将 libnasmarket_scan_native.so 作为 nasmarket_scan_native.so 放进测试 PYTHONPATH
for f in test_structure_liquidity.py test_industry_native.py test_radar.py test_worker_dispatch.py; do
    python -m unittest discover -s tests -p "$f" -v
done
python scripts/check_industry_parity.py --baseline-source /path/to/original-v2 --benchmark
python scripts/check_industry_transport.py
# 现场有私有 Unix socket 权限时再验证以下进程入口：
python scripts/check_industry_transport.py --launcher /path/to/nas-market-run
```

- 39 项单元与接口测试通过（原结构/流动性 15、此次新增 10、原雷达 9、原私有调度 5）。新增测试包含实际 FastAPI 路由、原生私有 RPC 调度入口、失败拒绝落库、旧表保持、部分资金数据重启恢复、源准入、市场时钟重试和全球指数投影，均使用固定样本/临时数据库。
- 与指定 V2 基线 630 项逐字段 JSON（包含数据类型、字段及记录顺序）和异常类型/文本对照完全一致。20 页 × 40 行模拟快照，交替运行 7 组、每组 30 次，旧 Python 中位 0.232 毫秒、优化版 Rust 中位 0.404 毫秒。PyO3 字典处理增加约 0.17 毫秒，不宣称本次迁移加速；真实 SDK/HTTP 耗时未测量。
- 完整 route inventory 247 条，迁移前后实际生成内容 SHA-256 相同。`check_v1_routes.py` 目前有基线已经存在的一个 `/api/v1/chan` 列表排序差异，本阶段没有引入路由差异。
- Granian 真实回环进程的两个行业历史入口与日线/非法市场/禁用行情源共 5 项 HTTP 检查通过并正常退出。Rust 启动器编译成功；本云环境拒绝创建 AF_UNIX socket（权限复核后仍拒绝），无法完成真实监听器与私有 socket 端到端验收。私有 worker 的 Rust 分发逻辑已在单元/接口测试通过。NAS、真实 OpenD 与东方财富网络采集尚未验收或部署。
