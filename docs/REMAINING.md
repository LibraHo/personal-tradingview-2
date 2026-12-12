# V2 迁移进度与剩余工作

只维护一个 V2。功能基线为 [V1 的 12 组能力](DESIGN.md#功能对应与证据) 和 [接口清单](ROUTES.md)。12 组均已接入 Rust。看盘侧有 169 个 HTTP 方法与路径组合、1 个 WebSocket，交易侧有 70 个 HTTP 方法与路径组合、1 个 WebSocket。这是验收范围，不能直接换算为完成率。

## 当前分工

| 并行方向 | 已接入的生产实现 | 尚需处理 |
|---|---|---|
| 看盘与自选 | 自选组、报价计划、分屏、复盘跳转、时段选择、十字线读数、模板读写校验、旧工作区恢复和跨页状态切换走 Rust/WASM | 已核对混合自选导入与本地组保留，继续核对旧工作区文件和临时扫描范围 |
| 指标与设置 | 指标计算、适用范围、主副图、均线多周期校验、通达信品种规则和表单默认值、数值范围、编辑校验走 Rust | 核对扩展指标的跨字段约束与参数持久化 |
| 画线与自有 K 线引擎 | `native/chart` 已接管生产图表，Rust 管理时间轴合并、历史修正、实时追加、画线归一化、形态锚点、测量、复制与撤销 | 多图就绪、重建和十字线隔离已有定向用例，保留自定义绘图回调 |
| 行情与历史 | 缓存、时段、聚合、翻页、行情路由、订阅、Alpaca 请求与错误映射走 Rust | 已覆盖并发快照、版本变化和重连等待，联机核对各行情源的限流行为 |
| 雷达与资金 | 雷达筛选、排序、批量报价、资金流和分类 VWAP 的请求计划、投影、过期回执与覆盖提示已接入 Rust | 核对不同权限下恢复刷新与多图切换 |
| 盘口、逐笔、筹码与期权 | 深度、逐笔分类、筹码及期权汇总使用 Rust | 已覆盖逐笔切后台、到期日重试和权限错误提示，联机确认行情授权 |
| 扫描、监控与推送 | 扫描执行、跨周期对齐、重试、暂停清理、重启恢复、推送与规则编辑走 Rust | 监控和自选组事务已对照，继续核对规则保存和中断任务恢复 |
| 计划、策略与保护 | 交易计划的参数继承、条件编辑、策略市场限制、试算状态、参考价分组、策略草稿、授权检查、服务端收线判定和保护已有 Rust 实现 | 已核对轮询顺序、授权审计和重启后的并发领取，继续核对编辑试算联动和授权过期 |
| 账本、成交与复盘 | 账本、成交归档、日周复盘、纪律、分页、局部更新、导出和成交日图已接入 Rust | 已核对跨页回执、成交合并、日周引用和模拟对账，授权环境复核真实归档 |
| 盘面分析与开放接口 | Rust 监听器分发任务提交、轮询、同步分析和斐波那契，复用各自服务的队列与归档 | 核对代理异常及令牌权限，保留非标准输入的框架校验 |
| OpenD 连接与登录 | 名称和目录读取、会话、订阅、登录输入校验、状态、验证码与重启检查走 Rust | 保留必要的 SDK 连接适配。联机验收登录、重连、订阅恢复与重启互斥 |
| 交易与 HTTPS | Rust 监听器、交易预览、账户选择、只读查询、委托命令和回执已接入 | 核对非标准输入与远程代理回退。授权环境核对模拟账户、撤改、未知回执与对账 |

## 云端核对记录

- `scripts/check_main_candles.py --bundle production` 在设备像素比 1 和 2 下各通过 8,302 个场景。覆盖坐标、事件、刻度、绘图和逐像素对照，包含鼠标移出后的意外移动与重新移入时的多信号标签。
- `web/test-history-tools.mjs` 和 `web/test-chart-viewport.mjs` 覆盖快照与推送交错、切换图表、视区反馈抑制和十字线隔离。
- `web/test-flow-recovery.mjs` 和 `web/test-review.mjs` 覆盖权限错误、超时、重试和旧回执。逐笔、足迹和期权分布使用固定行情，在 1100 和 390 像素宽度下与 V1 对照通过。
- 自选混合分组、监控事务、复盘引用、成交写入、策略轮询与存储共 13 项定向检查通过。数据来自固定样本、临时 SQLite 与冻结的 V1，未访问真实账户。对应测试为 `test_watchlist_import`、`test_monitor_lifecycle_parity`、`test_review_ledger_links`、`test_ledger_fills_parity`、`test_strategy_monitor_parity` 和 `test_strategy_store_parity`。
- 云端使用锁定依赖编译 Rust 启动器和 Python 扩展，装入运行镜像。禁用外部网络和券商连接，使用临时数据库及 PKCS#8 密钥。合并入口的 HTTP、HTTPS、WS、WSS、登录、分析任务隔离及 24 项行情网关响应通过检查。接口管理页的 227 个公开操作与镜像内生成的清单一致。完整路由清单另含框架路由、兜底路径和 WebSocket，共 241 条。
- 通用 Dockerfile 已在 Linux amd64 上从源码构建。容器内的启动器与扩展使用 Rust 1.88.0 编译。云端只在构建期间挂载 CA 证书包。断网镜像的 241 条路由与 V1 清单逐项匹配，31 个静态文件的 SHA-256 与仓库构建产物相同。使用 EC 证书和 TLS 1.3 验证了合并入口的登录、HTTP、HTTPS、WS 和 WSS。模拟 OpenD 报文与 SDK 请求一致，禁止创建 pandas DataFrame 时名称查询和目录入库均通过。NAS 配方依赖现场的基础镜像，须在获授权环境另行构建。

## 入口与回退清单

下表按 [V1 接口清单](ROUTES.md) 中的服务和处理模块归组，包含 WebSocket 及兜底路由。可用 `scripts/check_v1_routes.py` 检查方法、路径与绑定名称。处理入口列出 Rust 模块名，不能据此判断联机行为已经验收。

| 服务 | 对照模块 | 条目 | 生产入口和仍需共享的资源 |
|---|---|---:|---|
| 看盘 | main、radar | 32 | chart_http、chart_stream、market_read，行情连接、名称刷新、订阅与公式执行由私有工作进程提供 |
| 看盘 | drawing_api | 6 | drawing_routes，复用工作区修订号和画线凭证 |
| 看盘 | market_analysis | 6 | analysis_read、analysis_http，使用看盘服务的分析队列 |
| 看盘 | review、ledger、ledger_broker、plan_autofill | 59 | review_routes、review_edits、ledger_routes、ledger_edits、archive_status。远程填表和旧数据库兼容分支仍经框架绑定到 Rust |
| 看盘 | scan_api | 67 | scanner、scanner_worker、market_read，任务控制和监控沿用正在运行的调度器 |
| 交易 | trade_api、strategy_api、opend_login_api | 35 | trade_http、broker_read、broker_command，共用会话、券商连接、策略授权、登录重启锁 |
| 交易 | market_analysis | 7 | analysis_read、analysis_http，单独的任务队列及交易端同步分析 |
| 交易 | agent_settings、api_management、notification_api | 14 | agent_settings、operator_tokens、api_inventory、notification_routes，凭证和通知配置仅限获授权的交易会话 |
| 交易 | chart_gateway | 15 | market_forward、market_stream，默认合并部署走本地回环，外部上游或代理配置保留框架转发 |

公开请求在 Rust 监听器完成适用的准入检查。需要框架处理的情况包括部分模型校验、非标准编码、外部上游、旧记录和前端兜底路径。私有通道与 ASGI 共用业务实例，向工作进程提交命令后不因丢失回执再次提交。

## 交付边界

- Rust 承担业务判断。Python 可保留 moomoo SDK 会话与回调、HTTP 框架绑定和用户自定义 Python 指标执行。React 和浏览器绑定继续负责 DOM、Canvas、网络及输入事件。每次迁移以生产调用路径为准。
- OpenD 保持独立容器。标准证券名称查询和目录刷新走 `Qot_GetStaticInfo`，不创建 pandas DataFrame。当前 moomoo-api 10.11.7108 在导入时检查 pandas，部署仍要安装。自定义 SDK 方法保留原接口。
- `native/launcher/src/main.rs` 仍启动 Python 工作进程。`chart_http.rs` 和 `trade_http.rs` 保留私有 ASGI 回退。后续按路由核对业务归属，避免重复实现。
- 后续优先处理表中仍未覆盖的交互与异常场景，按变更范围回归。真实 NAS、OpenD 和账户验收须在授权环境完成。
