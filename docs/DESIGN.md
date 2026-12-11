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

### 当前图表覆盖

| 用户操作 | 已接入 Rust 的主图能力 | 验收边界 |
|---|---|---|
| 看 K 线和指标 | OHLC 蜡烛、信号着色、福来 K 线、成交量及指标柱体、实线、阶梯线、曲线、虚线、SAR 散点及命中。信号文字按可见范围和十字光标位置避让。 | 账本成交日图使用同一 crate。主图仍在 Lightweight Charts 5.2.1 窗格内绘制，保留原始序列的价格轴和选项。 |
| 缩放与移动 | 初始可见范围、横坐标与命中、自由视口滚轮、桌面拖动、右侧线性轴缩放、主窗格双指缩放、四种价格模式下的 OHLC 投影。 | 主图 OHLC 直接用价格轴的基准值、逻辑范围、边距及对数参数，保留 V1 逐根投影的运算顺序。无有效价格范围时沿用宿主坐标。单指拖动和长按仍由宿主处理。 |
| 阅读坐标和价格 | 秒至年的时间刻度权重、标签密度与空槽筛选；价格刻度间距、对数重算、边缘取整与碰撞处理；网格与十字光标描边。OHLC 磁吸使用开、高、低、收，副图直方柱按柱值吸附。 | 宿主提供价格范围、本地化、字体测量、Canvas 和窗格布局。价格轴的成交价与自定义水平线标签使用 Rust 处理边缘与相互遮挡，字体和具体文本仍由宿主提供。主副窗格、隐藏序列、独立价格轴和不同报价精度均有对照。 |
| 看时段、定位和联动 | 盘前、盘后和隔夜底色按交易日分组裁剪；筛选可见高低价并定位标签；管理多图就绪状态、用户拖动、程序更新与回传抑制。 | 时间范围和十字光标通过目标图表的公共接口应用。 |
| 画线与测量 | 插值或按周期推算缺失时刻、端点吸附、趋势线延长和拖动校验；水平线、趋势线、斐波那契与测量线的命中、重叠选择和测量标签布局。 | 浏览器负责字宽测量、画线路径绘制、样式编辑及保存。 |

云端以相同的 K 线、视口和交互回放比较开发版与生产版。在 1× 和 2× 下，各比较 322 个场景的整图像素、时间与价格坐标，覆盖鼠标、触摸、历史前插、末根修正、分数报价、负价格和对数轴。价格轴对照还核对格式化函数收到的每一个刻度值。时间轴用 Rust 计算刻度短线像素位置、文字基线和边缘对齐，浏览器按字体测量并绘制。其中 8 组覆盖固定两端、长中文时段文字、字重、字号和刻度显隐对照，另有 4 组密集价格标签与倒置价格轴对照。真实 OpenD 推送及 NAS 性能单独验收。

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

## 浏览器业务与设置存储

`native/browser` 是与图表引擎分开的 Rust/WASM 应用状态库。首个接入功能为看盘与交易页的共享深浅主题。每个页面实例独立管理首屏偏好、远端同步、并发切换与错误回退。React 目前负责按钮和错误提示的呈现，浏览器绑定负责 HTTP、定时器及本地缓存。自动化对照包含旧读取晚于新写入返回、连续点击、页面卸载和保存失败。

主题、模板与盘口偏好通过原设置 API 调用 `native/settings`。Rust 在与 Python 共用的 SQLite 实现上开启事务，初始化竞争时返回已保存的值。原设置 JSON、缓存响应头、鉴权与校验沿用原契约。工作区中的画线及其修订仍由原事务统一读写。关闭 `NAS_MARKET_RUST_SETTINGS`（设为 0）可运行 Python 设置存储对照。

## 浏览器和扫描共用的指标计算

`native/indicators` 同时供浏览器 WASM 和 Python 扩展使用。看盘页的基础 SMA、EMA 和高级指标的 EMA、Wilder RMA 已接入。扫描服务在镜像启用的 `NAS_MARKET_RUST_SMA=1` 下将普通浮点序列交给同一 crate，特殊数字对象和整数保留原算术语义。基础扫描 EMA 用加权和，浏览器及高级 EMA 用差值更新，分别保持 V1 的运算顺序。缺值时 EMA 保留上次有效值，RMA 清除种子并重新预热。MACD、KC、TRIX 等通过既有指标入口调用共享例程。其余指标组合、参数和呈现仍待迁移。

九转计数和 AROON 的完整数值序列已在浏览器与服务端共用 Rust 实现。AROON 用双端队列保留周期内最近一次最高价和最低价，等价价格优先最近一根。九转计数按四根前的收盘价比较，保留反转、相等中断与九次后重新计数。

扫描器将条件周期与决策时刻的对齐、历史偏移及五种时间条件交给 Rust。历史决策只选截止时刻前已确认的高周期，实时预览允许当前未收线的高周期。连续次数的起点未知时仍按原语义区分已知下界和精确次数。方案校验、任务调度、最终结果组装及持久化继续由兼容入口负责。

图表右侧空白区通过原 `GET /api/chart/time-grid` 调用 Rust 的交易日历投影，支持沪深午休、美股半日、隔夜归属、日周月跨组和完整尾盘时段。日历仍由路由选定的行情源提供。

## 已接入的 Rust 读取路径

近期历史、历史翻页、固定日期窗口和扫描共用 native/history 的只读 SQLite 查询。查询按行情来源、标的、周期、时段和时间走索引，保留原字段、数值类型和升序结果。默认镜像通过进程内 Rust 扩展读取。启动时在临时内存连接上绑定 Python 所用的 SQLite 扩展 API，使 Rust 只读连接与现有写入共享 WAL 锁。近期历史也可配置独立的回环 Axum 服务。读取或扩展加载失败时兼容入口能回退。美股与 A 股的常规、盘前、盘后及隔夜标注、早收盘、日周月确认和历史日历缺口处理接入 Rust。时区换算使用 chrono-tz 内置的纽约和上海规则，在云端与 Python ZoneInfo 对照历史夏令时和跨日边界。OpenD 的美股 120m、240m 历史与实时修正使用 Rust 按纽约隔夜、盘前、常规和盘后开盘时间分桶。相同源时间的末次修正覆盖旧值，成交量和成交额保留原始整数精度和缺值。交易日与半日表仍由原行情适配器提供，扫描调度及交易写入仍在原服务。自动化证据见 tests/test_native_history.py、tests/test_native_calendar.py 及 docs/SCAN_PARITY.md。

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

## 行情标准化与逐笔、期权

历史、开盘五分钟和实时推送共用 Rust 的 OHLC、UTC 秒、量额及扩展字段校验。对匹配标的、周期、时段、复权和时间的离散筹码分布，Rust 计算 WINNER 与 COST，严格保留 95% 边界及 85% 累计份额。行情快照保留来源、缺值、负涨跌幅和原行序。超出原生整数范围的筹码及提供自定义映射行为的输入沿用 Python 兼容路径。

OpenD 逐笔保留完整序号，期权链按合约首次出现顺序每批取 400 个快照，Rust 汇总各行权价的看涨和看跌成交量。缺少成交量与零成交分别呈现。SDK 调用、权限错误和限流仍由原适配器负责。设置 `NAS_MARKET_RUST_QUOTES=0` 可对照原实现；测试也可通过 `NAS_MARKET_V1_REFERENCE` 指向冻结的 V1 源码。

## 历史 K 线写入

历史下载与实时推送使用 `native/history` 在一次 WAL 事务内按来源、标的、周期、时段及时间覆盖 K 线。同一批出现多次的时间以最后一条为准。生产入口沿用 V1 的扩展字段 JSON、来源回退和末八条观察时间规则。写入与 Python 查询、检查点共用同一 SQLite 实现。原生事务出错即回滚并传回 SQLite 错误；在打开事务前遇到自定义绑定值、注册的标量适配器或超宽整数时交回 sqlite3 处理。环境变量 `NAS_MARKET_RUST_HISTORY_WRITE=0` 可单独关闭原生写入。

WMA、VWMA、DC、STOCH、CCI、WR、ROC、MOM、OBV、CMF、VORTEX 的完整序列共用 `native/indicators/src/extra.rs`。浏览器按原 JavaScript 运算顺序计算，扫描端按 CPython 版本选择 CCI 的求和方式，并保留整数零和缺值。主图与扫描器分别用冻结 V1 的同一侧作为对照：11 个指标、4 组周期参数、4 组行情，在每一侧比较 176 组完整输出。扫描端使用规范浮点行情，自定义标量及超宽整数沿用兼容入口。

MACD 的 DIF、信号线和柱线通过一个 Rust 入口逐根更新。扫描器保留加权 EMA，浏览器保留差值更新及缺值处理。原生扫描回归在手动任务入口核对每个标的实际调用 MACD，并逐条对照证据与命中结果。
