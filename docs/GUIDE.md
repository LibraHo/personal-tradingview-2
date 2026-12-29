# NAS Market V2 使用与部署指南

[返回首页](../README.md) · [部署](#部署) · [从 V1 迁移](#从-v1-迁移) · [功能与交互](#功能与交互) · [图表与提醒](#图表与提醒) · [数据与 API](#数据与-api) · [开发与验收](#开发与验收)

## 项目缘起

上班时，我只能用手机看行情。手机屏幕小，看图不方便，行情 App 里也看不到我自己写的指标。所以我决定在 NAS 上搭一个网页看盘工具，打开浏览器就能看行情，也能用上自己习惯的指标。

NAS Market 是部署在 NAS 上的 A 股与美股看盘、交易计划和复盘工作台。它连接已有的 moomoo OpenD，提供实时与历史 K 线、技术指标、扫描结果，以及按市场保存的交易档案。看盘入口不提供下单功能。可选的 HTTPS 美股交易台见 [交易平台说明](../TRADING.md)。

## 为什么迁移到 V2

最初我只需要在手机上看几只自选股。后来加入多图布局、多周期指标和全市场扫描，同一批历史 K 线要反复读取、聚合和计算。[V1](https://github.com/LibraHo/personal-tradingview-docker) 的 Python 后端在 NAS 上处理这些任务时，等待越来越明显。**V2 最主要的变化是用 Rust 重写计算和数据读写的核心逻辑，让同一台 NAS 更快地处理行情。**

- **服务端**用 Rust 处理历史行情读写、交易时段划分、技术指标和扫描计算。服务入口与交易网关也已接入 Rust。
- **浏览器**使用自研的 [Rust/WASM 图表引擎](../native/chart/README.md) 绘制 K 线、处理缩放和十字光标。生产包不再加载 Lightweight Charts。页面继续使用 React 和 TypeScript。
- **兼容性**方面，V2 沿用原有看盘操作、SQLite 数据格式和 API 路径。Python 继续负责券商 SDK 适配和自定义指标等功能。OpenD 仍独立运行。

### 在同一台 NAS 上快了多少

以下是 V1 和 V2 验收镜像的实测中位耗时。两边使用相同的 A 股和美股样本，分别限制为 1 个 CPU 核心和 530 MiB 内存。每项测量 11 次，并核对返回的行情和指标值。

| 服务端任务 | V1 | V2 | 加速比 |
| --- | ---: | ---: | ---: |
| 读取 1,500 根美股 1 分钟 K 线 | 22.72 毫秒 | 8.50 毫秒 | 2.67 倍 |
| 读取 953 根 A 股 5 分钟 K 线 | 16.56 毫秒 | 9.42 毫秒 | 1.76 倍 |
| 计算美股样本的 MACD | 3.51 毫秒 | 1.23 毫秒 | 2.85 倍 |
| 计算 A 股样本的布林带（BOLL） | 8.40 毫秒 | 1.90 毫秒 | 4.41 倍 |

这些数字衡量的是缓存热读和单项计算，不包含从 OpenD 下载行情或全市场扫描的时间。实际通过局域网读取 900 根已缓存的美股分钟线，接口耗时从 62.76 毫秒降到 55.25 毫秒，缩短约 12%。

浏览器第一次打开图表仍有额外开销。用相同的 900 根模拟 K 线，在 Chrome 无缓存环境中交替加载两个版本各 8 次，V1 首屏中位耗时为 290 毫秒，启用静态资源压缩和 WASM 流式编译的 V2 验收版为 370 毫秒。具体耗时会随设备、网络和数据量变化。

## 重点功能

部分操作手册链接到 V1 迁移时的固定版本。部署命令以本页为准，接口以当前服务生成的 OpenAPI 为准。

| 功能 | 可以做什么 |
| --- | --- |
| 开放 API | 行情、扫描和复盘接口分别提供机器凭证与权限范围。可在 HTTPS「API 管理」查看 OpenAPI、签发或撤销凭证。API 请求有独立的读写权限，浏览器登录不会直接变成 Agent 凭证。 |
| 行情扫描与持续检测 | 自选分组或板块范围内，使用已接入扫描目录的指标自定输出线、参数、比较方式和多周期条件。按 AND/OR、历史窗口与连续根数筛选命中。方案可保存，后台监控按间隔运行并记录事件，网页关闭后仍可继续。详见 [扫描 API](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/SCANNER-API.md)。 |
| 沪深打板行情 | 在 A 股板块雷达中回看最近五个交易日的封板、炸板和回封情况，查看封板时间、换手率及封单金额占比。字段与单位见[扫描 API](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/SCANNER-API.md)。 |
| 交易计划与复盘 | 在图表创建结构化计划，记录入场/出场条件、前高前低、平台、缺口、防守位、止盈位和仓位安排。保存版本历史，关联真实成交。每日与每周复盘可引用计划和成交，并回查引用来源。 |
| Agent 接入 | Agent 可凭 `review:read` / `review:write` 访问复盘 API，读取计划、成交、持仓及日周记录，再按当前版本写入更新。仓库提供 [API 文档](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/REVIEW-API.md)和 [OpenClaw skill 与客户端](../integrations/openclaw/review/SKILL.md)。Agent 草稿也可复制到图表计划编辑器，由用户检查后保存。 |
| AI 盘面分析与计划填表 | 在安全看盘入口的「设置 → AI 助手」配置 OpenClaw。图表中的「AI 盘面分析」展示各周期的行情样本和解读。交易计划编辑器可一键补齐草稿中的空项，核对后保存。详见[交易计划 Agent 接入](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/PLAN-AGENT.md)。 |
| 特色指标 | 除内置指标外，可编写简易价格公式或受限 Python 指标，设置参数、主图/副图及适用周期，并保存模板。Agent 可用独立画线 API 把分析出的支撑位、压力位标在图表上。美股挂单密集线则按 OpenD 盘口深度和自定金额、股数门槛显示买卖盘价位。详见 [指标说明](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/INDICATORS-20261105.md)。 |

扫描支持自定指标条件和已接入的移植公式。在图表中临时编写的 Python 指标目前不会自动加入后台扫描目录。

行情与交易权限以 OpenD 登录账号和券商实际授权为准。Agent 接入用于查询、记录和复盘。计划保存不等于自动下单。

## 部署

一个应用容器可以同时提供 HTTP 看盘和 HTTPS 看盘交易。已有的 [moomoo OpenD](https://github.com/LibraHo/moomoo-opend-docker#部署) 独立运行，更新 NAS Market 无需重启 OpenD。已有 V1 的用户请先看[迁移步骤](#从-v1-迁移)。

### 从零部署看盘

1. 确认 OpenD 已登录，NAS 可通过现有 Docker 网络连接它。将 `.env.example` 复制为 `.env`，核对 `OPEND_NETWORK`、`OPEND_HOST`、`OPEND_PORT`、`OPEND_RSA_SOURCE`。Compose 只读挂载已有 RSA 私钥。不要把密钥、环境文件和数据目录提交到仓库。
2. 核对 `WEB_BIND` 和 `WEB_PORT`。仅供本机反代使用时设置 `WEB_BIND=127.0.0.1`。如需局域网直连，绑定到受信任的 NAS 网卡地址。HTTP 看盘默认没有独立登录保护，请勿把 8088 直接暴露到公网。
3. [Compose](../docker-compose.yml) 默认使用 [Dockerfile.nas](../Dockerfile.nas)，需要本地已有兼容的 `moomoo-opend:local` 基础镜像和 SDK。没有该镜像时，把 Compose 中的 `dockerfile` 改为 `Dockerfile`，使用通用构建。首次部署运行以下命令。

```sh
docker compose build market
docker compose up -d --no-build market
docker compose ps
```

绑定局域网地址后，用浏览器打开 `http://<NAS局域网IP>:8088/`。进入图表后查看 `/api/status` 和 `/api/stream` 的连接情况。远程访问需要在外层配置认证、HTTPS 和 WebSocket 转发。

### 看盘与交易合并部署

按[交易平台说明](../TRADING.md)准备独立的 `trade-data/` 和 `trade-tls/`，核对证书、密钥权限、`TRADING_BIND` 及 `TRADING_PORT`。构建好同一镜像后，在同一项目目录使用[交易配置](../docker-compose.trade.yml)启动合并入口。

```sh
docker compose -f docker-compose.yml -f docker-compose.trade.yml up -d --no-build market
```

合并入口为 `nas-market-run combined`。看盘默认 8088，HTTPS 平台默认 8443。交易台涉及券商权限，首次验证请使用模拟环境。计划、复盘和实盘交易分别管理。

### 每次启动都要编译吗？

已有对应镜像时可以直接启动。重启、修改配置和升级代码的操作不同。合并部署时请始终沿用相同的 Compose 文件组合与项目名。

| 场景 | 操作 |
| --- | --- |
| 重启已有应用 | `docker compose restart market`，沿用现有容器和镜像 |
| 修改部署环境变量或挂载 | `docker compose up -d --no-build market`，根据配置重建容器并复用镜像 |
| 在网页修改自选、指标、计划或复盘 | 直接保存，无需编译。修改 README 也无需更新运行镜像 |
| 更新应用代码 | 在构建机或 NAS 构建新镜像。仅改前端可复用服务端 Rust 构建缓存，改 Rust 源码需重新构建相应组件 |
| 在 Windows 构建后交给 NAS | 使用 Docker 的 Linux 容器环境，选择与 NAS 匹配的目标架构。可用 `docker save` 导出镜像，在 NAS 上 `docker load`，把 Compose 服务的 `image` 指向导入的标签，再用 `--no-build` 启动 |

## 从 V1 迁移

1. **先并行核对。** 新建独立项目、端口和数据目录，使用 SQLite 在线备份生成快照。在隔离环境关闭券商、策略、推送和重复调度。两个版本不要同时写同一数据库，也不要在生产网络上同时注册 `market` 别名。
2. **核对数据。** 行情库包含自选、模板、画线、监控、交易计划、账本、日周复盘和 API 授权等信息。另行备份交易及策略库、认证文件、证书、画线令牌、环境文件与 Compose 配置。逐库检查完整性。保留原始卷和 V1 镜像。
3. **核对外部 Agent。** V2 已对照 V1 的 239 组 HTTP 方法与路径及 2 个 WebSocket 入口。见[接口对照](ROUTES.md)。保留原域名、端口、网络别名、令牌权限与事件游标。先验证只读请求，避免重复提交未确认的任务。长连接需重连。
4. **切换与回退。** 验收后安排停写，核对待处理的通知、策略和订单回执。将 V1 最终数据同步到独立的 V2 生产卷。验收副本可能已清除密钥或关闭监控，不可直接用作生产库。核对两市场盘中推送和重连、HTTPS 登录、监控与复盘后再恢复单套调度。若需回退，先隔离 V2，保存并核对新增记录，再恢复 V1 及原入口。

## AI 双向接入

在「设置 → AI 助手」配置 Agent，NAS Market 可以向它发送所选标的的行情，获取盘面分析、画线候选和交易计划草稿。反过来，外部 Agent 可以在「API 管理」查看接口及凭证范围，按授权读取行情、运行扫描、记录复盘。管理图上对象使用独立的画线凭证。模型网关凭证保存在服务端。

## 功能与交互

- 在「设置 → AI 助手」启用 OpenClaw（或已配置 Agent 的服务端默认连接）后，选中图表并点击「AI 盘面分析」。1 分钟图默认参考小时线和日线，小时图参考日线和周线，日线图参考周线和月线。可以取消参考周期，或自选最多三个更高周期。
- 点击「开始分析」时读取该标的的最新行情。主周期最多取 80 根 K 线，每个参考周期最多取 40 根，包含开高低收和成交量。美股分时沿用当前图表时段，日、周、月线和 A 股使用常规时段。结果列出各周期的实际根数、最后一根的时间及缓存状态。普通看盘、安全看盘和外网反向代理入口都在当前页面弹出分析面板，提交后面板保持打开，完成后原地展示报告。分析期间也可点「返回看盘」，任务完成时会自动打开报告。可以在同一浏览器、同一入口的「归档」中按完成时间重读报告。
- 交易计划的「点位候选 → 斐波那契回撤」按所选参考周期列出最近已确认波段的起止时间、价格与七档回撤位，可选作防守或止盈。在「AI 画线」可预览并添加回撤线。顺势扩展默认在已收盘 K 线突破波段终点后显示，也可手动选择。
- 「AI 画线 → 附近支撑 / 压力」根据最新价、距离及测试后的价格反应筛选候选，并展示所选价位的依据。
- 按 `/` 展开自选并聚焦证券搜索框。输入名称或代码后，「查看」临时看盘，「＋」加入当前分组。「紧凑」切换列表密度并保存在此浏览器。回收站按钮移除标的前会要求确认。
- 在「图表」右上角切换单图、双图或四图。多图共用一排工具，先点选目标图，核对标的与周期后再切换周期、画线或打开计划。双击图表标题或点击「放大当前图」临时放大，再双击或点击「还原布局」返回。手机上点「日期」展开历史定位。
- 多图「联动」默认同步时间范围与十字光标。可分别关闭，也可开启「自选与搜索切换标的」，下次从自选或搜索切换时同步可见图表的证券，各图保留原周期。联动开关只在当前页面生效，刷新后恢复默认。切换的证券和周期仍按原工作区规则保存。
- 行情快照时间与图表 K 线时间可能不同。右上角 OpenD 状态表示数据源连接，旁边的无线图标表示当前图表订阅。缓存行情请核对同步时间。
- 每日复盘默认收起自选，点右上角星标可重新展开。返回图表后沿用图表原先的侧栏设置。
- 美股和 A 股为两个独立工作区，各自保存图表布局、周期、指标、自选分组和“精选”组。可创建、重命名、删除分组，在当前分组添加或移除股票。星标可快速加入或移出精选。旧版美股自选会迁入美股精选组。
- 左侧“从 moomoo 导入分组”通过 OpenD 只读接口读取自定义自选分组和 Favorites。美股和沪深 A 股按代码分别放入对应工作区。同名组按稳定 ID 更新，手工建立的组会保留。导入是手动操作。再次导入会用 moomoo 当前组内股票覆盖上次导入的对应组，不向 moomoo 写回。香港股等当前不支持的市场不会进入工作区。OpenD 对自选接口有限频，分组较多时导入可能需要约一分钟。
- Python 自定义指标允许受限导入 `math` 与 `statistics` 中常用函数，例如 `import math`、`from statistics import mean`。其他包和对象属性访问仍受限制。计算在短时、限内存的独立进程中执行。
- BBI 默认叠加在主图，常用参数为 3/6/12/24。美股与 A 股的指标配置分别保存，可在各自的“指标管理”中增删与调整。分钟线初次只读取最近几天以节省资源。向左拖动至图表边缘或点击“更早 K 线”会按需从本地缓存及 OpenD 加载更早数据，分钟线默认最多保留 30 天。日线默认读取约两年，可按需向前加载至本地五年保留范围。断线重连时会补齐最新 K 线，日线在网页可见时每五分钟校正一次。
- 左侧按“工作区切换 → 自选分组 → 组内股票”排列。股票行展示 OpenD 快照当前价、相对昨收涨跌幅、美股盘后及隔夜涨跌幅（若有）。当前分组每 20 秒批量刷新一次。浏览器页签隐藏时暂停刷新，关闭网页后不再请求快照。后端对相同股票组合做 15 秒缓存。
- 1m、5m、15m、30m、60m、2小时、4小时、日线。全时段、盘前+盘中+盘后、常规时段筛选。
- A 股支持同样的 K 线周期，但只显示常规交易时段。时间轴使用北京时间。美股继续使用美东时间和原有时段选择。
- 日线默认读取最近 730 天，可通过 `DAILY_HISTORY_DAYS` 调整。分钟线默认读取最近 5 天，可通过 `HISTORY_DAYS` 调整。历史范围由 OpenD 权限、股票上市日期及可提供的数据决定。
- MACD、VWAP、BBI、ATR、DMI/ADX、EMA、SMA、BOLL、RSI、成交量与均量。可添加多个指标，参数用 JSON 编辑，模板存 SQLite。例如 MACD 可填 `{"fast":12,"slow":26,"signal":9}`，VWAP `{"reset":"session"}` 或 `day` / `never`。
- 在「指标管理」中展开「成交量」，可切换「预测收盘成交量」。此项默认开启，每个成交量指标单独保存。开启后，副图在最新一根未收盘 K 线的实量柱上方，用同色虚线空心柱显示预计剩余成交量。虚线顶部是预计收盘总量。分时优先取过去最多 20 根同一时段、同一时刻的已收盘柱的中位数。同一时刻样本不足 3 根时，改用同一交易时段最近的量柱。开盘初期主要参考历史量，随后逐步增加当前成交节奏的权重。收盘后虚线消失。缺少交易日历或不足 3 根历史样本时只显示实量。
- 在“指标管理”中，每个指标可分别选择适用的图 1–4 和周期 1m、5m、15m、30m、60m、2小时、4小时、日线。两个条件同时满足才绘制。已有指标没有范围配置时默认用于所有图和周期，已有工作区与模板可继续使用。范围随工作区和指标模板保存到 NAS SQLite。
- 自定义指标可选“简易公式”或“Python”。Python 模式提供 `O/H/L/C/V` 价格与成交量序列、`TIME/SESSION/TRADE_DATE` 元数据、`PARAMS` 数值参数，以及 `SMA/EMA/REF/HHV/LLV` 函数。把一条序列或最多 8 条序列组成的字典赋给 `result`。编辑后可保存进指标模板，并同样选择主图/副图及适用图、周期。新建时可设置参数默认值，添加后在指标管理中单独调整每个参数。语法错误在编辑处标出行号，运行错误显示在图表。示例见下方。Python 代码在独立进程按需计算，限制 4000 字符、500 个语法节点、5000 根 K 线、128 MB 内存及 3 秒运行时间。仅允许受限导入 `math` 和 `statistics`，不允许文件、网络操作或第三方包。
- 可画水平价格线和两点趋势线并持久化。多图可同步时间轴与十字光标。不同股票价格轴不共用尺度，十字光标的横向价格值仅作参考。
- 当前 K 线通过 OpenD 回调写入缓存和 WebSocket。同时间戳用 SQLite 主键覆盖，处理校正与重复推送。浏览器断线 5 秒重连。后端每 20 秒检查订阅并重新订阅，每 10 分钟重新拉取最近两天用于修正缺口。最近历史默认 2 分钟以内不重复请求。非交易时段或无成交时不会生成虚假 K 线。

## 图表与提醒

### MACD 副图

- MACD 的线条和柱色可在「线条与配色」中调整。默认正柱绿、负柱红，同侧缩短时用浅绿、浅红。DIF 固定为蓝色，DEA 固定为金色。勾选「下行时变浅」后，两条线各自与上一根比较，仅下行段变浅。
- 在「设置 → 指标管理 → 副图」中打开 MACD 设置，直接勾选钱袋、②、笑脸、量能虚线、零轴黄灯或计数。结构、背离、钝化、钝化消失、死叉不死与金叉不金始终沿用各自的显示设置。主图标识单独调整。
- 量能按涨跌签名累计成交量，取 EMA(3) 与 EMA(9) 的差，再做 EMA(3)，按近 100 根 DIF 波幅与量能波幅之比的一半缩放。假设流通股本固定，归一化时相消。缺量时断线并重新预热。量能虚线比上一根上升超过 0.001 时亮黄灯，不代表实际资金流向。
- 钱袋要求金叉且 DIF < 0。② 从 DEA 上穿零轴起计第二次金叉。笑脸要求前一负柱为含当前柱在内近 20 根最低且本根回升，随后过滤 10 根。斐波那契数字按同侧柱计至 55，零柱重置。提示以正在显示的 K 线为准，未收线时可以变化。

**量能线读图**

先看带黑边的虚线斜率，再看零轴。深色图上是银白色，浅色图上是深蓝灰色。零轴下方抬头，说明负向量能减弱。零轴上方回落，说明正向量能减弱。若虚线走平，动量变化不大。

沿钱袋或笑脸所在的那一根找黄灯。虚线从 −0.008 升到 −0.005，会亮灯。接着升到 −0.0045，升幅只有 0.0005，这根就不会亮灯。灯灭也可能只是上升放缓。

还可以看量能线是否在 DIF 仍下行时先转升，再核对 DIF 是否转升、有没有低位金叉。连续三根上升和连续三根亮灯是两种不同的条件。若同时参考底背离或底部结构，只看当时已经确认的标记。参考更大周期时，使用已经收完的 K 线。信号出现后价格仍可能下跌。

在「指标说明」中打开 MACD，点击图例查看对应位置和触发条件。也可以从 MACD 设置里的「指标教程」直接进入。

点「指标观察」可对照钱袋、黄灯、量能先拐头和笑脸等组合。默认比较信号当天与第 5 个交易日的收盘价，也可切换到第 1、3、10、20 天。选「30 分钟」后按信号之后的 K 线根数计，遇午休和隔夜顺延。「上涨 / 样本」只统计有足够后续行情的信号。「查看其余组合」可展开全部 19 组。

观察表使用 9 只 ETF 在 2024-12-24 至 2026-12-22 的固定历史样本，不随当前标的或参数变化。钱袋出现前量能先拐头，且到钱袋当根连亮 3 灯时，日线第 5 天有 19/25 次上涨，30 分钟线第 5 根有 157/296 次上涨。两个周期的结果不能直接套用。部分组合样本很少，同日信号和观察区间可能重叠。展开表下方的「样本、计算方法和其他组合规则」可核对统计口径。

在「设置 → 指标管理 → 独立副图指标」拖动手柄或使用上下箭头排序。第二周期 MACD 只在当前 K 线周期小于所选周期时显示，切换周期保留设置，排序时两个 MACD 一起移动。

### 画线提醒、磁吸与测量

- 在「画线」中选水平线或趋势线。默认只画线。选中已有线，点铃铛或「画线 → 画线提醒」，打开「启用突破提醒」，选择向上突破或向下跌破后保存。每条线可挂一个提醒。想更换方向或判断时间，先关闭并保存，再重新启用。
- 默认按常规交易时段每 30 秒检查一次，等所选周期的 K 线收盘确认。上破要求上一根收盘价不高于当时的线价、本根收盘价高于本根线价，下破反之。仅碰线或连续停留在同侧不会重复触发。「盘中预览」使用未收盘的价格，信号可能回撤，短暂穿越也可能落在两次检查之间。
- 记录在行情监控中查看。外部推送默认关闭，勾选「同时推送」并选择已启用的渠道才推送。取消推送可继续记录。关闭提醒并保存只保留画线。提醒不会下单。
- 画线同步保存后，移动时自动更新条件，隐藏时继续监控，删除时停止并保留历史记录。提醒绑定原标的、周期和画线 ID，复制的新线需单独启用。若提示未同步，请等工作区保存后重新打开。交易计划中单独启动的监控沿用启动时的条件。
- 趋势线请在原周期、默认复权、美股常规时段下设置，确保两端在已加载行情内。无论线段的显示长度，提醒都按两个锚点自动计算每根 K 线的价格变化，向右延伸。画到当前 K 线也可保存，等有两根可比较的 K 线再判断。例如相邻两根五分钟 K 线的锚点从 100 升到 101，午休后的下一根线价是 102。午休、隔夜和周末不额外计数，缺失的行情也不会自动补成 K 线。
- 「画线 → 磁吸」可开关。画线或拖动趋势线端点时，靠近 K 线会吸附到 12 像素内最近的开、高、低、收价格，离开后自由定位。
- 「画线 → 测量与计划」保留水平测量和垂直测量。「风险收益」可拖动三条线或输入入场、防守、目标价，填写股数估算盈亏，填写风险预算计算可承担的整数股数。计算保留六位小数的价格精度，不含手续费、滑点及买入单位限制。做空仅供测算。做多可选「带入买入计划」，核对后点「应用测量值」，再自行保存计划。

### 画线与缠论

- 「画线」可添加文字、中枢、震荡区间和带中线的水平通道。先点一个角，再点对角完成区间。文字点一次定位，可在样式中修改。
- 「画线管理」和「添加所选画线」均支持多选周期。按「应用」保存，未选中的周期不显示。全部删除会先确认，范围为当前标的所有周期，含隐藏项。
- 「AI分析 → 归档」可打开新版保存的画线快照、缠论结构和 AI 解读。数据不足时按提示确认补取历史或更高周期，也可以取消。

「画线管理」中每条线可选择只在当前周期或同一标的所有周期显示。跨周期查看时改为单周期，会保留在当前查看的周期。AI 画线也可在添加前统一选择显示范围。

在「图表 → AI分析 → AI 画线 → 缠论」计算当前周期的参考笔。在真实 K 线上查看最近六笔、最近三笔重叠与买卖点候选。第一、二类保留历史平台与动能依据，第三类核对离开当时的重叠区及首次回试。这里是笔级近似，不能视为确认信号。点击「AI 解读这组笔」才会将行情和结构提交给配置的 AI 助手。数据变化后需重新计算。

- 缠论买卖点以小箭头指向拐点。问号表示候选或待确认，× 表示失效。悬停可查看价格、中枢边界和锁笔确认时间。递归模式默认叠加笔中枢，可切换为仅递归层。
- 「缠论结构」指标设置新增确认、递归和区间套提示。原模板默认参考模式。120m、240m 可用，交易计划与监控可单独选锁笔条件。所有锁笔条件自动使用严格顶底约束和收盘确认，无需切换版本。详见[设置、接口与统一验收](CHAN_ENGINE.md)。
- B/S 仅用于历史结构复核，默认不随画线添加。拐点被识别时，价格可能早已离开。用 tests/replay_chan.py 从标准输入读取多组按时间升序的行情，格式为 [[组名,周期,[[秒时间戳,开,高,低,收,成交量],…]],…]。脚本逐根截断并冻结首次出现的候选，用下一根开盘对照后续第 5、10、20 根收盘。输出仅供本地复核，其中 30m 组包含案例行情，请勿公开原始结果。
- 缠论参考笔默认显示三笔重叠区。可勾选平台震荡区间对照最高与最低端点。条件推演的三条虚线表示方向和触发顺序，不能用于推算时间或目标价。

缠论中已回到失效边界的点单独列在历史说明里，末笔仍可能延伸时标为待确认。候选须有后续反向笔，标记的日期为拐点时间。旧归档和已经保存的手动画线保持原样。

### 行业和板块

在「市场雷达 → 板块排行」切换最新行情、成交额与历史排名、A 股主力净流入。点击日期回看当日排名，可比较近 10 或 20 个交易日，按名次升幅、累计净流入或连续流入排序。

成交额来自当前行业行情源，按收盘归档。A 股主力净额按东方财富行业分类单独统计，大单和超大单合计，盘中数据可能变化。排名基于当日有效行业，缺少记录的区间不计算累计值。两个来源的行业成分可能不同。

- 行业资金优先分批读取当日主力净额并落库，再尝试补齐 20 个交易日。历史接口失败时，保留当天和以往已取得的记录，状态栏标明覆盖范围。首次启动后按交易时段检查，读取外部数据需已启用对应来源。
- 行业流动性按价格涨跌着色，数值和排名跟随指标选项。资金页首次需主动采集，换页不会取消。全球指数的海外报价来自已启用的东方财富通道，各市场报价可能延迟。
- 市场雷达默认显示市场情绪。「成交额与排名」的 A 股日线历史从已有 OpenD 缓存读取，按最近一次收盘归档的行业名单回看。只保存该批行业都有成交额的日期。热力图快照与日线各自排名。外部行业主力净流入需单独点击读取，按东方财富行业分类。

### 交易计划与消息推送

- 在交易计划编辑器中，打开「计划监控」可预览并分别启动入场、出场、止损和止盈提醒。每项使用启动时的条件，防守价固定。计划后续修改或删除时，请在「我的提醒」管理已有监控。提醒不会下单。

「设置 → 消息推送 → 新建方案」可选 Webhook 或邮件。邮件使用发件邮箱作为 SMTP 账号，支持 465 隐式 TLS 和 587 STARTTLS。每个方案填写一个收件邮箱，使用服务商签发的授权码。保存后可发送测试消息，再将方案绑定到监控。要同时收到 PushDeer 和邮件，请分别创建并选中两个方案。

### 登录与助手

单容器部署时，8088 提供看盘页面，8443 提供安全登录和管理入口。可在设置顶部核对当前页面版本。

外网可以从看盘页的「设置 → 登录」进入消息推送或 API 管理。使用独立网关时，将 `PUBLIC_TRADING_URL` 设为网关的 HTTPS 来源地址。

合并部署模式支持在同一个 HTTPS 域名下登录。仅当可信的 HTTPS 代理和容器同机、且其他客户端无法以代理的源 IP 连接时，才可在私有环境配置中将 `PUBLIC_TRADING_URL` 设为看盘页的 HTTPS 来源地址，并将 `MARKET_RELAY_PEER` 设为容器实际看到的代理 IPv4 地址。两项均须精确匹配。应用不从转发头推断代理身份，写入和 WebSocket 请求必须保留浏览器的 Origin。未设置 `MARKET_RELAY_PEER` 时关闭同域转发。

「设置 → API 管理 → 接口目录」提供免登录的接口说明，管理凭证仍需在安全入口登录。

「设置 → AI 助手」按接口类型选择服务。Agent 网关包括 OpenClaw、Hermes、Open WebUI，以及提供 Chat Completions 接口的自建 Agents SDK 服务。模型预设包括 OpenAI、DeepSeek、Gemini、千问、MiniMax 和 Claude。自定义服务可选 Chat Completions 或 Messages，填写包含版本路径的 HTTPS 基础地址。选择直连服务后核对模型 ID，填写该服务的 API Key 并保存。切换服务后可留空沿用该服务已保存的密钥。云端分析和计划填表会将相关输入发给所选服务商，可能产生费用。

## 行情源与复权

复权用于消除拆股、分红等公司行动给历史走势图带来的价格跳变。例如一股拆成两股，拆股前收盘 100 元，拆股后每股 50 元。前复权把此前的 100 元调整到约 50 元，便于跨日计算均线和涨跌幅。后复权以较早的价格为基准向后调整。不复权保留当时的成交价格。图表和指标默认前复权，报价、成交、交易计划价位及下单校验使用实际价格。每个市场可以单独选择图表口径。

看盘服务启动时读取 MARKET_DATA_PROVIDER（默认 opend）、MARKET_DATA_ADJUSTMENT（默认 qfq，也支持 none、hfq）和 MARKET_DATA_ROUTES（JSON 对象）。先合并公共配置 * 和市场配置 US 或 CN，同名项以市场配置为准。每项能力先取合并后的单项设置，再取 default，最后使用全局源。通过 Compose 修改环境变量后需重新创建容器。禁用某项能力可显式设为 disabled。下面的示例将美股交给 Alpaca，沪深日线读腾讯本地归档，券商关闭。

~~~dotenv
MARKET_DATA_PROVIDER=disabled
MARKET_DATA_ROUTES={"US":{"default":"app.alpaca_data:factory","adjustment":"qfq"},"CN":{"history":"app.tencent_archive:factory","adjustment":"none","limit_pool":"disabled"}}
BROKER_PROVIDER=disabled
~~~

路由键包括 history（历史 K 线）、live（推送）、snapshots（报价快照）、search_symbols（搜索）、names（名称）、depth（盘口）、ticks（逐笔）、option_profile（期权分布）、catalog 和 members（板块与成分）、heatmap 和 emotion（热力图与涨跌分布）、limit_pool（涨跌停池）、chip_summary（当前筹码汇总）、trading_days（日历）、watchlists（自选）。可通过 GET /api/status?market=CN 核对各项来源和能力。

启动前配置 Alpaca 凭证及 TENCENT_ARCHIVE_DIR。[Alpaca 配置](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/ALPACA-DATA.md) · [腾讯归档配置](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/TENCENT-ARCHIVE.md) · [券商配置](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/BROKER-PROVIDERS.md)

历史和实时使用不同源时，两侧必须声明相同的 bar_profiles[复权口径] 和相同的 bar_label（start 或 end），明确保证价格、量、时间及公司行动口径兼容。否则图表显示原因并通过历史接口定时刷新。OpenD 原生推送只用于前复权，每批检查推送口径。

接入新源时，将服务端的 `MARKET_DATA_PROVIDER` 设置为可导入的 `模块名:工厂函数`。工厂无参数，返回满足 [行情适配器协议](../app/market_data.py) 的实例。使用长期稳定、独有的 `source_id`，声明可用的 `adjustments` 与 `live_adjustments`。适配器负责交易所代码、交易时段、币种、手数和字段别名的转换。

| 适配器入口 | 约定 |
| --- | --- |
| `fetch_bars(key, days, end_date, adjustment)` | key 是 (证券代码、周期、时段)。返回覆盖结束日及前 days 个自然日的 K 线，days 为 0 时只取结束日。结束日缺省取当地今天。时间为 UTC 秒，价格使用指定口径，成交量以股计，成交额以报价货币计。无法核实单位或没有数值时返回 null。可选 `fields` 保存附加的数值字段。 |
| `snapshots(symbols)` | 返回 (快照列表, 是否过期)。使用统一的 symbol、price、change_percent，按数据源覆盖范围提供盘前、盘后与夜盘字段。 |
| `subscribe_bars(key, adjustment, emit)` | 支持推送时实现。把指定周期的标准 K 线列表传给 emit，并返回取消订阅函数。仅提供历史行情时将 live_adjustments 设为空。 |
| 其他可选能力 | 股票目录 search_symbols、names，盘口 depth、逐笔 ticks、期权 option_profile，板块 catalog、members、heatmap、emotion，交易日历 trading_days。沪深涨跌停池默认使用东方财富，也可实现 limit_pool(kind, day) 并返回同结构数据。自选导入使用 watchlists()，返回由 name、kind 和 symbols 构成的分组列表。历史归档可实现 history_status(symbol)，返回 stale、archive_as_of 和 history_notice。账户、订单与成交由独立的 BROKER_PROVIDER 配置。 |

[指标输入清单](../app/indicator_inputs.json) 由图表、后端指标和扫描共用。指标可声明所需字段、复权口径及允许的 providers。缺少必需数据时，图表标出指标、字段和受影响的 K 线根数，其他指标继续计算。例如价格数据可以计算 MACD，VWAP 需要成交量，主力共振还要用实际成交额与原始价格作比较。

K 线、历史抓取状态和分页覆盖范围按来源、复权口径隔离。前复权按交易所当地日期分开缓存，每天首次读取会重新抓取所需区间，以反映公司行动。升级前的无标记缓存保存在原数据库的 legacy_bars、legacy_cache_sync、legacy_history_windows 表。首次加载需要上游可用。布局、自选和交易记录沿用原数据。历史和实时源组合拥有独立缓存，逐根 K 线记录实际来源。

### 筹码快照与机构动向

在设置的连接页展开“筹码汇总快照”，可按市场分页查看获利比例、筹码区间重合度。行情路由使用 chip_summary，接口为 GET /api/chips/summary?market=CN&offset=0&limit=20。两个比例使用 0 至 1，页面显示为百分比。空值表示该证券的对应字段缺失。OpenD 的这两个字段是当次查询的快照，上游未提供筹码计算时间。

历史行情适配器能提供逐根筹码时，声明 historical_chips = True，设置页才开放添加「机构动向」。有两种输入形式。

- 每根 K 线的 fields 提供 chip_winner_95（成本低于本根收盘价 95% 的筹码占比，0 至 1）和 chip_cost_85（累计达到 85% 对应的成本价，与本根收盘价使用相同复权口径）。
- 或在该根 K 线的 chip_distribution 对象中提供 symbol、period、mode、time、adjustment，以及 levels。levels 的每项为 [价格, 持股数量]，数量为非负整数股。适配器负责把证券、交易周期、当期有效的持仓分布和价格基准对齐。服务再核对五个标识，按价位计算上述两个输入。密度区间须由数据源先明确其离散价位语义。相同价位等于获利判定阈值时不计入获利股数。

任一必需输入缺失时，机构动向的图表、HTTP 指标和选股都提示受影响的字段并停止该指标计算。换手率、今日汇总及其他时点的分布均无法补足这一历史输入。OpenD 当前仅接入汇总快照。

## 数据与 API

| 接口 | 用途 |
| --- | --- |
| `GET /api/bars?symbol=US.SNDK&period=5m&mode=all&days=5` | 历史数据与缓存状态。日线使用 `period=1d&mode=regular`，省略 `days` 时默认 730 天 |
| `GET /api/bars?symbol=SH.600519&period=5m&mode=regular` | A 股历史 K 线。深市使用 `SZ.000001` 格式 |
| `GET /api/indicators?symbol=US.SNDK&period=5m&mode=all&name=MACD&params={...}` | 服务端指标计算 |
| `GET /api/v1/chan?symbol=US.QQQ&period=5m&mode=regular` | OpenClaw 只读查询（Bearer · read）。[结构字段、确认时间、客户端与回放说明](../integrations/openclaw/chan/README.md) |
| `GET /api/market-analysis/structure?symbol=US.QQQ&period=1m&mode=regular&chan_policy=strict` | 缠论完整报告。加 `&overlay=true` 只取 `structure`、行情末根时间 `source_bar` 和序列版本 `series_revision`。主图勾选六根成笔时加 `&six=true`，不复权时加 `&adjustment=none`。 |
| `WS /api/stream?symbol=US.SNDK&period=5m&mode=all` | 实时 K 线与连接心跳 |
| `GET /api/status` | OpenD 状态、订阅数量 |
| `POST /api/python-indicator/validate` | 检查自定义 Python 指标语法及可用函数 |
| `POST /api/python-indicator` | 按当前图表的 SQLite K 线计算 Python 指标，不重复请求 OpenD |
| `GET /api/quotes?symbols=US.SNDK,US.SNXX` | 批量股票快照，最多 100 只。价格、涨跌幅和可用的盘前/盘后/夜盘字段 |
| `GET/PUT /api/settings/workspace`、`templates` | 保存布局、自选与模板 |

`bars` 表以 `(scope, symbol, period, mode, time)` 为主键，`scope` 区分行情源及复权版本。时间是 UTC Unix 秒。美股按美东时间解析，隔夜 20:00 至次日 04:00 归入次交易日。A 股按北京时间解析，VWAP 默认按交易日重置，午间休市不另起一日。MACD/EMA 默认连续跨时段计算，但先按选择的时段过滤数据，切换时段后重算。无交易时段没有补零 K 线。时区转换由 IANA 数据处理。

在“指标管理 → 新建自定义指标 → Python”中选择主图或副图，粘贴下面的示例。

```python
fast = EMA(C, PARAMS["fast"])
slow = EMA(C, PARAMS["slow"])
diff = fast - slow
signal = EMA(diff, PARAMS["signal"])
result = {"MACD": diff, "Signal": signal, "Histogram": diff - signal}
```

参数默认值填写 `{"fast":12,"slow":26,"signal":9}`。参数仅支持有限大小的数字，最多 20 个。名称须以字母开头。

输出每条线必须与当前 K 线根数相同。没有数值的位置用 `None`。网页打开且图表有数据时才计算，实时 K 线更新时最多约 10 秒重算一次。Python 指标只读取本地 SQLite 中已有的 K 线，不连接交易接口。

## 备用数据源

可配置 OpenD、Alpaca 美股只读接口、腾讯沪深本地日线归档，以及东方财富沪深涨跌停池。沪深未显式设置 limit_pool 且默认源缺少该能力时，使用东方财富，状态接口显示实际选源。行情源临时不可用时可读取同一配置下的缓存。归档图表显示最后交易日期，实时扫描使用过期数据时提示原因。

## OpenD 行情与权限

| 项目 | 结论 |
| --- | --- |
| 全时段历史 K 线 | `request_history_kline(..., session=Session.ALL)`。仅美股、60 分钟及以下，OpenD 至少 9.2.4207。日线仅提供常规时段视图。 |
| A 股历史与实时 K 线 | 使用 `SH.600519`、`SZ.000001` 格式，按北京时间解析。请求使用 `Session.NONE`。A 股不使用美股的 `Session.ALL`。行情权限取决于 OpenD 登录账号。 |
| 全时段实时 K 线 | `subscribe(..., session=Session.ALL)`。仅支持 K 线、分时与逐笔等相应订阅类型。隔夜行情需美股 LV1 或更高权限。 |
| 单独隔夜 K 线 | `Session.OVERNIGHT` 不能用于历史 K 线或实时订阅。本项目从 `ALL` 数据中按美东时间筛选。 |
| 权限 | OpenAPI 行情权限可能与 moomoo App 不同。若权限不足，接口返回真实错误。某些证券可能没有隔夜交易或对应数据。 |
| 额度 | 订阅每只股票每种数据类型占 1 个额度。官方列出的基础订阅额度为 100，具体账号可能不同。历史 K 线配额按过去 7 天请求过的不同股票计算，不按周期重复计数。 |
| 频率 | 官方建议请求间隔至少 0.5 秒。服务对历史分页延迟 0.52 秒，缓存避免重复查询。 |
| 自选报价 | `get_market_snapshot` 可批量获取价格、昨收，以及美股盘前、盘后和隔夜独立价格与涨跌幅字段。只有 OpenD 实际返回数值时网页才显示对应标签。数值与实时性仍受账号权限及证券交易情况限制。 |

相关文档包括[订阅](https://openapi.moomoo.com/moomoo-api-doc/en/quote/sub.html)、[历史 K 线](https://openapi.moomoo.com/moomoo-api-doc/en/quote/request-history-kline.html)、[市场快照](https://openapi.moomoo.com/moomoo-api-doc/en/quote/get-market-snapshot.html)、[实时回调](https://openapi.moomoo.com/moomoo-api-doc/en/quote/update-kl.html)、[权限与额度](https://openapi.moomoo.com/moomoo-api-doc/en/intro/authority.html)、[股票代码与时段](https://openapi.moomoo.com/moomoo-api-doc/en/qa/quote.html)。A 股 OpenAPI 行情权限可能因账户和 OpenD 登录地区而不可用，网页会显示真实错误。

## 资源预算

默认 Compose 为看盘容器配置 1 CPU、384 MiB，合并部署为 1.5 CPU、640 MiB。请根据并发图表、扫描任务和 NAS 实际负载调整。`MAX_ACTIVE_STREAMS=32` 为本服务的资源保护上限，并非 moomoo 账号额度。实际订阅仍受 OpenD 额度和行情权限限制。默认每日清理 30 天前的分钟线和 1825 天前的日线，分别由 `CACHE_RETENTION_DAYS`、`DAILY_CACHE_RETENTION_DAYS` 调整。SQLite 文件不会立刻缩小，需停服务后执行维护压缩。

## 周期与指标参考

两小时/四小时的数据边界与 A 股适配见 [HOUR-PERIODS-20261104.md](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/HOUR-PERIODS-20261104.md)。

开盘 5 分钟高低线在「设置 → 指标管理 → ORB5」中开启，规则及接口见 [OPENING-RANGE-20261104.md](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/OPENING-RANGE-20261104.md)。

常用指标扩展与工具栏快捷开关见 [INDICATORS-20261104.md](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/INDICATORS-20261104.md)。

V1 新增的 20 种常用指标与测试记录见 [INDICATORS-20261105.md](https://github.com/LibraHo/personal-tradingview-docker/blob/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs/INDICATORS-20261105.md)。

## 开发与验收

开发约定见 [AGENTS.md](../AGENTS.md)，本次 Rust 迁移与验证范围见 [v2.4.0 说明](V2_4.md)。

- 画线拖动、区间校验、走势路径与行业涨跌分布使用 Rust/WASM。服务端的笔、中枢、买卖候选、影线失效检查和分时段量能统一由 Rust 计算。测试用旧算法只保留在 tests/chan_reference.py，生产不再回退。

- [12 组功能的进度与剩余工作](REMAINING.md)
- [架构、界面语言与迁移计划](DESIGN.md)
- [V1 → V2 接口对照](ROUTES.md)
- [扫描内核与云端基准](../native/scan/README.md)
- [完整手动扫描的 V1/V2 对照与复现](SCAN_PARITY.md)
- [V1 参考文档与操作说明](https://github.com/LibraHo/personal-tradingview-docker/tree/5f5afaa38c7dd43f97323f96c4aa56a508d37760/docs)

### 构建通用镜像

`docker build -t nas-market-v2 .` 使用 BuildKit 在容器内编译 Rust 启动器和扩展，并构建浏览器应用。若构建网络需要代理签发的证书，可以通过 `docker build --secret id=build_ca,src=/path/to/ca-bundle.pem -t nas-market-v2 .` 提供包含公共根证书及代理根证书的完整信任链。构建步骤临时挂载该文件。运行镜像沿用基础镜像的信任链。

通用镜像中的扩展仅用于该 Linux 运行环境。NAS 配方仍为本地基础镜像构建兼容的 manylinux 扩展。OpenD 保持独立运行。

### 从源码运行本地看盘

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

### 源码运行交易网关

交易网关使用 Rust 执行平台认证、会话校验、工单预览、确认提交及未知回执核对。通用和 NAS 镜像已安装扩展。从源码运行交易网关或执行全部测试，使用上述看盘步骤构建的同一扩展。更新 Rust 源码后重新构建。

```bash
python -m pip install maturin==1.9.4
maturin develop --manifest-path native/scan/Cargo.toml --release --locked
```

### Rust 历史读写

通用镜像和 NAS 市场应用的构建配方会安装 Rust 扩展。看盘近期行情、历史翻页、指定日期窗口与手动扫描通过进程内只读 SQLite 连接按同一组复合键取数。Rust 计算美股与 A 股的时段、交易日和收盘确认。Rust 使用同一 SQLite 实现在事务内写入历史下载和实时修正，并处理 K 线与报价标准化、筹码、逐笔和期权成交量。Python 入口仍负责行情源调用、权限、复权路由和刷新调度。缓存初始化、保留期限清理和状态明细也使用同一扩展。可选的 Axum 回环服务共用同一个 Rust 查询库，提供近期窗口读取。

```bash
cargo build --manifest-path native/cache/Cargo.toml --release --locked
python scripts/check_history.py --rust-reader native/cache/target/release/nas-market-cache
```

单独验证 HTTP 读取时，先初始化 V2 数据库，在两个进程中设置同一绝对路径的 DB_PATH 和同一 NAS_MARKET_CACHE_PORT（例如 3101）。运行上面构建的 Rust 程序，再启动看盘服务。取消端口变量后，近期读取也走进程内路径。设置 NAS_MARKET_RUST_HISTORY=0 后重启可对照 SQLite 读取。时段标注直接使用 Rust，冻结的 V1 提供独立的对照实现。

### 自动化验收

普通分支推送检查 Rust 服务与 WASM 编译、Python 语法、前端构建和随仓库发布的静态文件，并对 Rust 缠论引擎做逐根回放，核对预览与保存后的框线。合并请求、标签推送和手动触发 `V1 parity` 时执行完整回归。仅手动勾选 `benchmark` 时测量完整扫描速度。

```bash
python scripts/check_v1_routes.py
python -m unittest discover -s tests -v
(cd web && npm ci && npm run build)
```

NAS 发布前，在源码目录运行 `node web/test-chan-geometry.mjs` 和 `python scripts/review_features.py --check-chan-image`。后者通过 SSH 按当前版本解析 NAS 候选镜像，在隔离容器中回放模拟行情。两项通过后核对输出的镜像 ID 与准备切换的镜像 ID 一致。测试失败或镜像发生变化时先保留原服务。回放核对几何关系，不评估交易收益。

CI 另行编译 Rust 扩展、运行前端测试和构建通用 Docker 镜像。随仓库发布的 NAS 镜像配方依赖 NAS 上的本地 OpenD 基础镜像。行情权限、交易账户和真实成交以 NAS 单独验收为准。

## A 股重要事件和计划快讯

- A 股「行情监控 → 后台监控 → 新增监控 → 重要新闻与计划风险」可创建一项统一任务，自动跟随新闻缓存与活跃计划。最近 7 天新增的重要新闻、计划更新后的重要事件和未来 3 天计划财报进入同一通知列表。相同日期、证券、标题的事件合并，风险等级升高会追加提醒。风险提示供人工核实。首次启用与恢复时跳过已有消息，暂停、恢复、删除和编辑推送均在原监控列表操作。默认只发站内通知，监控本身不发起 OpenD 请求，不开启新闻采集或 AI，缓存模式需先在新闻中心更新数据。
- 新闻任务的「触发记录」和顶部通知均可打开对应事件。已有读取接口 `GET /api/v1/monitors` 可通过 `news_trigger` 识别此类任务，`GET /api/v1/events?monitor_id=任务ID&before=0` 可读取最近事件。新闻结果带有 `news_day`、`news_title`、`news_label`、`news_level` 及 `news_upgrade`。监控不自动交易。
- MACD 风云副图默认分层显示，柱数、图标、顶部和底部信号各占一行。缩小到较长时间范围时，密集的文字分两行排开，短线指向对应的 K 线。点击 MACD 标题旁的「分层」可切回「原位」，再次点击恢复分层。开关仅保存在本浏览器，不改变指标参数或监控条件。
- 「设置 → 指标管理 → MACD → 严格确认顶底结构」默认开启。收盘价须突破前一同向柱段的极值并刷新当前柱段极值，DIF 峰谷须严格弱于所比较的前段。沿用两位有效数字，顶钝化后 DIF 连降两根、底钝化后连升两根才确认，走平或再创新价位会中断计数。柱子换向时仅允许首根完成确认。每段至多确认一次，不回填至转折点。关闭可恢复原识别规则。只影响图表，扫描、监控、交易计划沿用原规则。
- MACD 风云副图的信号点支持鼠标悬停或触摸查看含义。黄点代表钝化，粉点代表结构形成。靠近边界时，文字移至空闲位置。
- 「设置 → 自选与图表显示」管理紧凑自选和 MACD 信号分层，两个开关均只保存在当前浏览器。
- 「设置 → 指标管理 → 缠论结构 → 设置」下，参考、确认模式可分别打开笔中枢和「线段中枢 · L1」。「确认线段」绘制与青色框同源的橙色实线。参考模式下可另开「参考线段」查看原参考笔划分的虚线，紫色框表示笔中枢。递归模式可按层级选择。证据不足时不会补画。
- 向前加载早期 K 线时，已收盘的历史结构按需从 NAS 行情缓存计算和存储。缓存与标的、周期、时段、价格口径、成笔规则和原始行情对应。价格修订会重新计算。仅保留有依据的历史图层，未完成的尾笔不会作为确认笔保存。
- 顶栏铃铛内的 A 股、美股开关分别控制本浏览器的通知列表、角标和弹窗。单市场的已读和清除仅限本机，两个市场都打开时操作共享通知进度。后台监控和外部推送继续按原设置执行。
- 从 Market 顶栏的「新闻中心」打开侧栏，旧链接 `/news` 也会回到行情工作区。按自选分组、个股、公告、财报和风险筛选，选择报道后可查看来源和 AI 解读。图表工具栏可开关「重要事件」。点击标记可查看关联报道，在当前图上展开事件详情，比较 1、3、5 个交易日的个股与指数表现。日期精度有限，涨跌不代表因果关系。
- 在 A 股交易台点击「计划快讯」或打开 `/news/desk`。计划更新日之后的重要消息和未来三天内已收录的财报进入待复核。同日无精确时间的消息另作提示。「标记已复核」仅保存在当前浏览器。
- 在新闻侧栏展开采集状态，在交易台计划快讯展开「AI 计划复核」，两者独立启停，每次服务启动默认关闭。关闭浏览器不会停止已开启的任务。首次安装没有历史记录时，先启动采集。行情页和列表读取数据卷中的快照，刷新新闻页面不会直查 OpenD。自动采集使用每 30 秒最多 7 次的本服务预算，先处理执行中计划，行情快照按批次更新，日线从 Market 现有缓存读取。
- 单条解读使用原始标题或财报指标。计划复核还会把触发说明、条件和更新时间送至已配置的 OpenClaw invest 通道，最多每 10 分钟 8 次。结果不验证技术条件、不修改计划、不触发交易。自动复核只检查已同步的近期重要事件。
- 程序读取使用原有 Bearer 令牌。以 `/api/v1/news` 为根，支持根路径检索和 `/groups`、`/watchlist`、`/events?symbol=SZ.300750`、`/calendar`、`/interpretations`、`/quotes?symbols=SZ.300750`、`/bars?symbol=SZ.300750&period=1d` 等 GET 请求。新闻和行情需要 read，计划相关的 `/plans`、`/checks`、`/analysis`、`/analysis/status` 和 `/snapshot` 需要 review:read。只有 `/live?symbol=SZ.300750` 和 `/quotes/live?symbol=SZ.300750` 触发单次 OpenD 直查。不要向外部分享令牌、含计划信息的快照或缓存。
