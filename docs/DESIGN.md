# NAS Market V2 设计与迁移验收

## 基线与目标

V1 参照 LibraHo/personal-tradingview-docker 的提交 `5f5afaa38c7dd43f97323f96c4aa56a508d37760`。云工作区在这个提交上另有已实测的 SMA、条件判断、缓存解码和日历优化。V2 第一版以兼容实现承接现有功能，独立构建和运行；新实现逐次接管同一入口。历史样本、路由清单与回归测试共同界定兼容范围。

## 运行架构

浏览器的看盘入口由 Uvicorn 加载 app.main，静态 React 应用与 HTTP、WebSocket 同源。交易入口由 app.trade_api 提供 TLS、登录会话、账户授权和订单操作，chart_gateway 只转发允许的市场能力。合并部署由 app.launch 监督两个单进程服务。OpenD 作为独立容器运行，应用通过 moomoo SDK 连接它。行情按市场、能力、复权和来源路由，支持 OpenD、Alpaca、腾讯本地归档与东方财富。订单走独立的 broker_provider。

历史数据读取、实时修正和扫描共享 SQLite。行情主键包含来源范围、标的、周期、时段和时间，来源范围含复权及修订版本。工作区、画线修订、扫描任务和通知回执持久化。交易有独立账库和幂等记录。迁移首选 SQLite 一致性快照，将行情与交易数据分别恢复到 V2 专用卷；记录行数、范围、修订、游标和未完成任务，核对后才开放写入。切换期间每类状态只允许一个写入者，尤其是监控通知和订单。回退时先停止 V2 写入并核对新增状态，再切换入口。

## 设计语言

延用 React、TypeScript、Lightweight Charts 和现有 CSS 变量。看盘页用顶部市场导航、左侧自选组、中央多图和工具栏组织操作。深浅主题通过 ThemeProvider 与 NAS 设置同步，本地偏好用于首屏。保留紧凑控件、可见键盘焦点、选中态、涨跌配色设置、断线标记与窄屏导航。图表的主副图、十字光标、画线、右侧空白区与时段底色随原组件迁移。更换后端前后用相同主题、视口、自选、周期和固定数据比对。优先从过大的 main.tsx 中按页面抽离数据请求与状态；每次抽离都复核保存、恢复、缩放和切换标的行为。

## 迁移顺序

1. **兼容基线。** 保留现有页面、两个应用入口、集成客户端和测试。按服务、方法、路径和 WebSocket 建立接口台账。新库独立构建，禁用外部行情和交易进行本地验收。
2. **只读历史图表。** 保持前端请求不变，先验证 V2 快照的 K 线。比较每根的 OHLCV、来源、复权、起止标签、隔夜归属、分页边界及 stale/error 响应。Axum/Tokio 服务从只读查询开始，验证完整契约后按路由切换。
3. **扫描和指标。** Rust 内核保留 Python 回退。固定样本逐根核对预热空值、数值、交叉条件、最终命中和时戳。自定义 Python 指标继续使用限制资源的工作进程。评估端到端耗时和峰值内存。
4. **实时、任务与写入。** 先旁路比较同一推送流，再迁断线续订、历史补齐、扫描检查点、通知幂等和复盘写入。以一个手动任务为首个切换单位。
5. **交易。** 保留 TLS、会话、限额、预览到期、订单号和 UNKNOWN 核对流程。用模拟券商复现拒绝、超时、部分成交、重启恢复、撤改和止损；真实 NAS 与账号验收单列。

## 功能对应与证据

各行初始由同名 V1 模块在 V2 提供。每个模块移交给 Rust 时应记录实现文件、固定输入、输出差异、开关和验收结果。完整 HTTP/WS 清单另见 ROUTES.md，路由存在仅代表接口表面一致。

| 用户能力 | V1 → V2 基线模块 | 关键验收 |
|---|---|---|
| 多图看盘、工作区、分组、搜索、自选报价 | main.tsx、StockSearch、stock_search、main | 切市场、布局和自选恢复，多图同步与实时更新 |
| 主题、指标库、外观、公式、受限 Python | Theme、IndicatorLibrary、indicators、tdx_indicators、python_indicator_worker | 参数、模板、线型与预热值一致，异常和超时可见 |
| 画线、斐波那契、测距、分析画线 API | DrawingsPanel、drawing_api、analysis_drawings | 周期作用域、并发修订、令牌权限 |
| 历史翻页、分时、交易日历、聚合、缓存 | main、market_data、scan_calendar、hour_bars | 美股隔夜/半日、A股午休、缓存陈旧与缺口 |
| 板块、市场雷达、涨跌停、资金流 | radar、market_analytics、market_flow、capital_flow | 路由、排序、来源和权限不足 |
| 盘口、逐笔、筹码、期权 | depth、opend_chips、option_tools | 时间、盘口方向、空值、行情权限 |
| 扫描与历史、计划与监控、推送 | scan_api、scan_service、scan_engine、notifications | 幂等提交、暂停恢复、去重、游标、投递回执 |
| 交易计划、策略规则、保护、自动跟踪 | plan_tracking、plan_daily、strategy_api、protection | 有效时段、触发边界与重启 |
| 账本、成交历史、每日复盘 | ledger、ledger_broker、review、TradeBook、DailyReview | 成交归属、关联、编辑及跨日统计 |
| 盘面分析、Agent 与开放接口 | market_analysis、analysis_jobs、api_management、integrations/openclaw | 异步任务状态、令牌作用域、读写契约 |
| OpenD 登录与连接管理 | opend_login_api、opend_connection、integrations/opend_login | 登录生命周期、重试、恢复订阅 |
| HTTPS 交易台、账户、预览、下单与撤改 | trade_api、trading、opend_broker、chart_gateway | 身份与来源校验、幂等、未知订单人工核对 |

## 首次验收范围

以本仓库源码构建前端，启动只读看盘，验证 HTTP 首页、静态资源、SQLite 历史行情与运行时接口清单，并执行后端回归测试。用临时数据和禁用适配器检查云端应用；真实 OpenD 登录、交易权限和交易所行情需在 NAS 实测。

## 已接入的 Rust 读取路径

第一步将索引查询拆到回环地址上的 Axum 服务，原看盘入口保留 scope、鉴权与时段标注职责。Rust 通过只读 SQLite 连接按最近时间窗口取数，输出按时间升序排列。Python 入口在未配置端口或内部服务失败时回到兼容实现。check_history.py 会验证真实 HTTP 路由、Rust 路径实际被调用以及停进程后的回退。迁移台账当前将 GET /api/bars 的缓存读取标为部分 Rust，其余业务响应由兼容实现提供。

## 验收定位

| 功能 | V2 自动化验收入口 |
|---|---|
| 历史、工作区、主题和图表 | scripts/check_history.py、tests/test_theme_settings.py、web/test-chart-viewport.mjs |
| 来源与时段 | tests/test_market_routes.py、tests/test_candle_labels.py、tests/test_hour_aggregation.py |
| 指标和画线 | tests/test_python_indicator.py、tests/test_drawing_api.py、web/test-drawings.mjs |
| 雷达、盘口和期权 | tests/test_radar.py、tests/test_depth.py、tests/test_options.py |
| 扫描与通知 | tests/test_scan_api.py、tests/test_scan_jobs.py、tests/test_notifications.py |
| 计划、策略和保护 | tests/test_strategies.py、tests/test_protection.py、web/test-trade-plans.mjs |
| 账本、复盘和分析 | tests/test_ledger.py、tests/test_review.py、tests/test_analysis_jobs.py |
| 交易、登录与外部客户端 | tests/test_trade_api.py、tests/test_opend_login_lifecycle.py、tests/test_openclaw_scan_client.py |
