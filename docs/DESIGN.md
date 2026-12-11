# NAS Market V2 设计与迁移验收

## 全量 Rust 重写目标

V1 对照提交为 `5f5afaa38c7dd43f97323f96c4aa56a508d37760`。最终交付包含独立的 Rust 行情、扫描和交易服务，Rust/WASM 浏览器应用，以及自有的 Rust K 线引擎。原有 241 条 HTTP 方法与路径组合及 WebSocket 路径和下方 12 组用户能力逐项验收。OpenD 继续使用现有独立容器、端口、账号和协议。Rust 客户端适配它。用户提供的自定义 Python 指标属于兼容输入，目标是在隔离执行环境保留既有脚本语义；执行器与权限边界单列验收。

阶段状态分为「兼容实现」「Rust 已接入」「V1 对照通过」「旧依赖已退出」。完成一项要同时覆盖生产入口、固定数据对照、异常路径和发布构建。当前后端入口仍是 FastAPI，页面仍用 React/TypeScript，主图依赖 Lightweight Charts。已有扫描内核和历史缓存服务属于局部接入。

## 图表库的边界

V1 浏览器依赖 TradingView 开源的 Lightweight Charts，锁定 5.2.1。V2 自有引擎作为同仓独立 crate 放在 `native/chart`，可独立构建为 WebAssembly。成交日图、主看盘图、指标副图和复盘共用同一引擎；现阶段使用一个 GitHub 仓库同步提交引擎、调用方和对照样本。

| 层 | 输入与职责 | 验收 |
|---|---|---|
| Rust 行情服务 | 处理 OpenD 等来源、交易日历、复权、聚合、实时修正和历史翻页，输出有明确口径和时间标签的 OHLCV | 同一快照或回放逐根比较数值、时区、收盘确认和缺口 |
| Rust 图表库 | 接收 OHLCV、布局、样式和指针输入，生成蜡烛、坐标轴、十字光标、指标和画线的绘制结果 | 同数据对照缩放与平移锚点、坐标反算、选中时间、画线命中、多窗同步和高分屏截图 |
| 浏览器应用 | 组织页面、权限、工作区与用户设置；浏览器绑定负责把输入和 Canvas 绘制命令传递给引擎 | 逐页对照旧版操作和状态恢复，保留移动端与键盘路径 |

第一批接入账本成交日图，保留原行情请求、标的/期权切换、周期与市场时区。主看盘图的 OHLC 蜡烛、信号着色及福来 K 线叠加均已接入 Rust/WASM 位图绘制。用 5 分钟线和日线在 1×、2× 像素比下核对整图像素与价格、时间坐标，涵盖缩放、十字光标、合成行情追加与末根修正。主图的默认可见范围、K 线横坐标、横向命中及自由视口的滚轮缩放和平移已接入 Rust。主窗格桌面鼠标平移、手动线性价格范围下的双向拖动、右侧线性价格轴的拖动缩放，以及 OHLC 在普通、对数、百分比和以 100 为基准四种模式下的像素投影均已接入 Rust。主窗格自由视口的双指缩放由 Rust 计算间距和锚点。盘前、盘后和隔夜底色由 Rust 按连续 K 线和交易日分组，裁剪到窗格边界。图内可见最高价和最低价标签由 Rust 独立筛选影线上下端点，保留并列极值的首根 K 线，并按屏幕空间放置标签。成交量、MACD 等内置指标及通达信副图的柱状序列使用 Rust 位图绘制。内置及通达信指标的实线、阶梯线和变色虚线路径由 Rust 生成，覆盖资金流和分类 VWAP 的盘中折线与日线点标记。SAR 散点、贝塞尔曲线以及这三类线型的命中距离也由 Rust 生成。信号文字布局由 Rust 选择可见标签，优先保留十字光标下的同一根 K 线上的文字。时间轴的跨秒至跨年分级、首根权重估算、刻度密度、均匀分布与空白交易位的筛选已接入 Rust。主副窗格的网格线及十字光标的横竖线由 Rust 生成像素坐标、线宽和虚线间距。磁吸光标按屏幕距离在可见序列中选择价格，OHLC 模式覆盖开、高、低、收，对副图直方柱按柱值吸附。价格刻度的候选间距、对数重算、边缘取整与避免标签重叠由 Rust 处理。光标轴标签、价格轴的范围、本地化与绘制、单指拖动和长按、时间轴标签的本地化与绘制及窗格布局仍依赖 Lightweight Charts。多图联动的就绪状态、用户拖动与程序更新的区分、回传抑制及重新加载已由 Rust 管理。时间范围和十字光标继续通过目标图表的公共接口应用。价格参考点退化时沿用宿主坐标换算。测试在单个浏览器中回放滚轮、连续触控板事件、双指缩放和鼠标拖动，逐像素比较截图，并在含左右空白的整个宽度上比对命中的 K 线。真实 OpenD 推送及 NAS 性能待验收。

画线使用宿主时间轴上的采样点。Rust 在缺失时间戳时按相邻 K 线插值，在首末 K 线外按周期推算，并将拖动端点吸附到对应时刻。趋势线的左右延长、端点命中及拖动校验已接入 Rust。水平线、趋势线、斐波那契与测量线共用 Rust 命中距离和重叠选择规则。测量标签在 Rust 中按浏览器实测字宽换行和定位。浏览器继续负责画线路径绘制、样式编辑、文本本地化和保存。

## 现有运行架构

浏览器的看盘入口由 Uvicorn 加载 app.main，静态 React 应用与 HTTP、WebSocket 同源。交易入口由 app.trade_api 提供 TLS、登录会话、账户授权和订单操作，chart_gateway 只转发允许的市场能力。合并部署由 app.launch 监督两个单进程服务。OpenD 作为独立容器运行，应用通过 moomoo SDK 连接它。行情按市场、能力、复权和来源路由，支持 OpenD、Alpaca、腾讯本地归档与东方财富。订单走独立的 broker_provider。

历史数据读取、实时修正和扫描共享 SQLite。行情主键包含来源范围、标的、周期、时段和时间，来源范围含复权及修订版本。工作区、画线修订、扫描任务和通知回执持久化。交易有独立账库和幂等记录。迁移首选 SQLite 一致性快照，将行情与交易数据分别恢复到 V2 专用卷；记录行数、范围、修订、游标和未完成任务，核对后才开放写入。切换期间每类状态只允许一个写入者，尤其是监控通知和订单。回退时先停止 V2 写入并核对新增状态，再切换入口。

## 设计语言

迁移期间用现有 React、TypeScript、Lightweight Charts 界面对照 Rust/WASM 版本，保留现有 CSS 变量。看盘页用顶部市场导航、左侧自选组、中央多图和工具栏组织操作。深浅主题通过 ThemeProvider 与 NAS 设置同步，本地偏好用于首屏。保留紧凑控件、可见键盘焦点、选中态、涨跌配色设置、断线标记与窄屏导航。图表的主副图、十字光标、画线、右侧空白区与时段底色随原组件迁移。更换后端前后用相同主题、视口、自选、周期和固定数据比对。优先从过大的 main.tsx 中按页面抽离数据请求与状态；每次抽离都复核保存、恢复、缩放和切换标的行为。

## 实施与退出条件

| 顺序 | 实现范围 | 退出条件 |
|---|---|---|
| 1 · 冻结功能基线 | 对照历史快照、HTTP/WS 契约、两端页面、主题和交易状态机 | 每项功能能定位到 V1 实现、固定输入、预期输出和 V2 入口 |
| 2 · K 线引擎 | 先接入成交日图，迁移 OHLC、价格/时间坐标、缩放、拖动、十字光标及高分屏；再接主图、实时追加与修正、历史翻页、多图同步、时段背景、指标副图、画线及命中测试 | 用相同 OHLC、视口、时区和交互回放核对 V1；覆盖主图和叠加层后移除 Lightweight Charts |
| 3 · 行情与扫描 | Rust 接管 SQLite、行情源、复权、历史与时段标注、所有内置指标、跨周期规则、任务落库与恢复 | 逐根比对行情、信号、时间及指标，覆盖空值、半日、隔夜与恢复；从 Rust 公共入口提交任务到读取结果 |
| 4 · 实时行情与业务 API | 实现 OpenD 客户端适配、WS 订阅与续订、雷达、期权、分析、策略、监控及通知 | 回放断线、重复事件和历史补齐，核对顺序、权限、幂等与持久化；逐条移交接口 |
| 5 · 全部浏览器页面 | Rust/WASM 接管工作区、指标设置、扫描器、画线编辑、账本、复盘和交易界面的状态与交互 | 新旧页面按角色、主题、移动端、键盘与鼠标逐项对照，生产前端退出 React 和 TypeScript 业务实现 |
| 6 · 交易、发布与切换 | 独立 Rust 交易入口接管 TLS、会话、预览、下单、撤改、保护与对账；重建 NAS 镜像 | 先在模拟券商复现拒绝、超时未知、部分成交及重启，再在 NAS 单独验收；每类写入只有一个服务负责；全量验收后退出 Python 应用服务 |

成交日图和主图作为两项独立验收。测试脚本、生成的浏览器加载代码和外部 OpenD 单独记录。每次交付记录功能覆盖、尚存依赖和验证范围。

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
