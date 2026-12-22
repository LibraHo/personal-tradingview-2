# NAS Market V2 缠论结构与确认时间

## 指标设置

在图表添加「缠论结构」，打开指标设置。旧模板继续显示参考笔。切换模式会保留其他模式的配置，点「恢复缠论默认参数」只清除这个指标的参数。修改图层或模板不会改写已保存的交易计划及监控。

| 模式 | 参数及用途 |
|---|---|
| 参考（默认） | 七根起笔，可选六根合并 K 线。严格、均衡、提前控制参考候选与观察项。均衡会在 5m 有匹配的 1m 行情时复核回试，提前可显示待确认观察项。主图默认严格。 |
| 确认 | 锁定新笔及笔中枢。箭头指向历史极值，悬停查看确认时间。信号须等确认 K 线收盘后才可知。 |
| 递归 | 从确认线段构建更高层结构。默认叠加笔中枢和全部递归层，可选仅递归层或 L1、L2、L3。层级由同一周期内的结构产生。买卖点仍按笔级判断。 |

可独立控制笔、分型、线段、中枢、信号、已失效信号和背驰等图层。MACD 对照固定使用 12、26、9。确认与递归共用同一套锁笔规则，不受参考笔参数影响。画线和 AI 分析仍可独立选择参考参数。

### 什么时候确认

顶分型中心 K 线的最高价和最低价都必须严格高于底分型中心 K 线。相等或包含均不成笔。首笔尚未锁定时可以从已见分型中重选起点。出现合规的后继反向端点，且其右侧首根非包含 K 线已经收盘，才锁定上一笔。

图表、交易计划、监控、API 和 AI 统一计算，设置里不需要选算法。技术字段 `analysis.profile` 与 `audit.profile` 均为 `locked-new-pen-v2`。原有参考笔、信号代码和参数保留。保存的历史报告不会重写，新计算的锁笔时间和信号可能与此前候选版不同。

### 如何看中枢和线段

参考模式的紫框取连续三笔的重叠区间。后续参考笔与原区间仍相交时，框会延长。第 33 课讨论的是次级别走势，不能按九笔强制截断。确认模式给出笔中枢，递归模式按确认线段分层计算。两者都不能单凭图表周期证明完整的次级别走势已经形成。

线段增加对首笔破坏的识别。反向第一笔完全包住分界点前最后一个标准特征元素时，等反向走势至少形成三笔重叠并严格越过首笔终点再确认。若原走势先创新极值，撤销候选。API 中 `reason=first_reversal_break` 标识该情形，图表和分析均以 `known_bar` 为确认时间。

## 周期与输入

1m、5m、15m、30m、60m、120m、240m、1d、1w、1mo 均可计算主周期结构。优先采用行情的收盘标记。没有标记时按时区、分钟标签和交易时段保守判断，无法确认的日、周、月末根继续等待。美股常规盘短尾按 16:00 处理，A 股 240m 不能在午休确认。节假日和特殊收盘依赖行情源标记。

确认与递归模式可开启「区间套提示」。按主周期最近一条锁定笔的起止时间统计完全落在内部的次级笔，计算截止到主周期最后已收线的时间标签。120m 参考 60m、30m，240m 参考 120m、60m，1m 不额外请求。来源、时段或复权不匹配时报告不兼容。参考结果只作区间观察，不参与主周期信号或自动下单。

- `structure.analysis` 包含版本、数据质量、能力、分型、锁定笔、线段、中枢、递归层、背驰、信号和尾部。原 `structure.strokes`、`platforms`、`candidates` 等对应参考路径。`audit` 复用锁定结果并提供对照关系。
- `time` 为原极值标签，`known_bar` 为确认 K 线的标签。开盘打标的行情必须再等该根收盘。历史复核需同时检查确认和失效时间。当前只使用 `state=confirmed` 的有效点，`stale`、`unverified`、`invalid` 均不可触发。数据质量检查覆盖同一常规连续交易时段的明显缺根，不能识别所有跨日停牌和缺口。
- `GET /api/v1/chan?symbol=US.QQQ&period=120m&context=true` 使用原有 read 权限。主图结构接口同样支持可选参数 `context`。开关默认关闭。AI 收到近期锁定结构摘要及裁剪偏移，完整结构保存在画线快照中。OpenClaw 用法见[客户端说明](../integrations/openclaw/chan/README.md)。

## 交易计划、扫描与提醒

既有 B1、B2、B2S、B3 及对应卖点仍为参考候选。显式选择带 `_LOCKED` 的八种条件才启用锁笔信号。含锁笔条件的组合按收盘评估。普通「锁笔信号 ≥ 1」在来源周期的确认 K 线上产生事件，纯锁笔事件按来源周期、类型和确认标签去重。混合条件、偏移、计数等继续按组合规则判断。计划不推算锁笔触发价，提醒不会自动下单。

扫描至少需要 80 根已收盘 K 线，尽量取到 639 根。图表在较短历史中仍能展示已形成的结构。复核两端需对齐标的、来源、时段、复权、起止标签和数据修订版本。只有在左端固定且历史未修订时才可验证逐根追加的因果性。窗口移动后会重算，已经保存的旧候选不自动迁移。

## 开发和验收

算法与增量会话见 [native/chan](../native/chan/README.md)。Rust 服务负责确认、质量检查、参考策略合并和监控。Python 沿用 FastAPI、鉴权与读行情回调，React 处理表单与画布，计划参数经 WASM 保存。没有引入第三方 Python 引擎的运行依赖。

在 Linux、Python 3.12、Rust、Node 和 Chromium 环境中安装 requirements-dev.txt、web 的 npm ci 依赖及 wasm32-unknown-unknown 目标。运行 `bash scripts/check_chan.sh` 验证 Rust、服务、设置、画线、计划、监控、浏览器 WASM 和静态文件。可用 PYTHON 指定解释器。真实回放仅从本地标准输入读取，不提交行情。交易表现需另行做带成本的样本外回测。

切换 8088 前还需通过 `node web/test-chan-geometry.mjs` 与 `python scripts/review_features.py --check-chan-image`，并核对候选镜像 ID。离线测试不替代镜像验收。

### 离线速度对照

可选运行 `python scripts/benchmark_chan.py --engine <可信的Chanlun-Engine源码目录> --baseline <旧版扩展.so> < closed30m.csv`。两项可独立省略。运行环境需已安装待测的 NAS Rust 扩展。外部适配器按 [Chanlun-Engine v0.30.4](https://github.com/noahnan-max/Chanlun-Engine/tree/cb1ee0662e747b4bc0e523dfd46d8b102dfb47b3) 的快照接口校验。该脚本只适用于时间连续的 30 分钟样本。CSV 无表头，依次为开盘 Unix 秒、开、高、低、收和成交量。外部快照使用相应的收盘标签，比较时按原始序号和极值价格配对。每档预热后反序交替取 9 次中位数。NAS 计入参考选笔、可视化、审计和 JSON 解码，各引擎输出内容不同，不含行情 I/O、分页、HTTP 或浏览器渲染。

### 典型场景与跨引擎复核

在仓库根执行 `bash scripts/check_chan.sh`。常见场景可直接查看以下断言。

| 样例 | 断言 |
|---|---|
| `native/chan/src/tests.rs` 的 `lock_clocks_and_third_point_lifecycle` | 自 0 编号。第 5 号极值到第 10 号才锁定，第 18 号形成中枢，第 34 号确认三买或三卖，后续触边仅追加失效时间。 |
| `feature_gap_waits_for_reverse_fractal_and_cancels_on_break` | 特征序列有缺口时等待反向分型，突破原极值后取消等待。 |
| `report_omits_only_raw_block_details` | 服务省去合并块的 JSON 构造，逐个前缀核对其余字段与完整模式一致，包含非法数据样例。 |
| `tests/test_chan_scan.py` | 三买和三卖按确认根触发，跨周期按来源收盘，重复扫描同一事件只写一次，十个周期均验证。 |
| `tests/test_chan_service.py` | A 股午休、美股夏令时与夜盘跨日、短尾、缺根、未收盘、过期与只读 API。 |

无需历史行情即可执行 `python scripts/check_chan_scenarios.py`。加 `--engine "$ENGINE"` 时，自动在两个引擎运行三买和三卖镜像样例，核对 14 个快照的笔端点和确认时刻，并断言 NAS 信号确认与失效。第三方使用线段中枢，因此这个短样例预期没有对应形态。下列三个脚本均要求 Python 能加载本仓库的 Release 扩展，可参考 `scripts/check_chan.sh` 创建临时链接。不要向生产服务目录写入测试用模块。

**双引擎验证**使用 [Binance 现货公开月档](https://data.binance.vision/?prefix=data/spot/monthly/klines/BTCUSDT/30m/)，三个文件名分别为 `BTCUSDT-30m-2024-01.zip`、`BTCUSDT-30m-2024-02.zip`、`BTCUSDT-30m-2024-03.zip`，存放在仓库外。脚本校验原始压缩文件摘要和连续性。外部 Python 适配器使用上节指定的可信提交，NAS 侧加载当前 Release 扩展。这些脚本只做本地对照，不连接行情服务。

```bash
python scripts/verify_chan_cross.py --archives "$ARCHIVES" --engine "$ENGINE" --all-prefixes
python scripts/verify_chan_cross.py --archives "$ARCHIVES" --engine "$ENGINE" --width 639
python scripts/check_chan_optimization.py --archives "$ARCHIVES" --before "$PREVIOUS_SO" --legacy "$LEGACY_SO" --engine "$ENGINE" --check-prefixes --runs 15
```

默认每 319 根独立起算，跨引擎汇总只比较完整窗口，同时报告排除的尾窗长度。笔和段用两侧原始 K 线序号和极值价格配对，第三方线段从首末笔还原原始坐标。NAS L1 与第三方 L0 都由线段构成，只对照起始序号和核心上下沿。确认时间另计。两边分别逐根截断重算笔和线段，核对与各自全窗按确认时间裁剪的结果。输出中的 `mismatching_prefix_counts` 非空时须调查。此检查不能证明不同定义的交易信号等价。

性能脚本加载 `PREVIOUS_SO` 指向的同一算法的优化前扩展（不得用不同锁笔规则做字节一致性检查）和可选的 `LEGACY_SO`（v2.14.33）。用三个独立的 .so 文件，避免相同文件被重复加载。每档独立预热，交替次序计时。打开 `--check-prefixes` 时，含尾窗逐根比较优化前后的参考端点和整份 JSON 字节。计时范围与上节相同。只加载可信源码及扩展。
