# 从 OpenClaw 读取缠论

查询 NAS Market 图表时使用 `python3 scripts/nas_chan.py US.QQQ --period 5m`。用户提供 CSV、要求逐根回放或研究原技能规则时，沿用 `scripts/analyze.py`。

- 加 `--context` 按主周期最近锁定笔的区间查询下级周期。例如在 NAS Market 仓库运行 `python3 integrations/openclaw/chan/nas_chan.py US.QQQ --period 120m --context`。摘要的 `analysis` 对应完整响应的 `structure.analysis`。区分 `time` 和 `known_bar`，以确认 K 线收盘为准。只读取有效的 `confirmed` 信号。参考区间和同周期递归层分开解释。
- `--all-legs` 展开所有可见中枢的笔，默认只展开最近一个。`--full` 保留全部结构、分型、线段、背驰、买卖点候选、观察项、条件推演和复核结果。
- 默认 1m、常规时段、主图严格口径。按图表传 `--mode regular|extended|all`、`--unadjusted` 和 `--six`。多周期逐个请求，逐个标明时间、交易时段及复权。以响应 source 的实际口径为准。
- 先报标的、周期、最后已收 K 线时间、来源和 stale。时间戳是 Unix 秒，按交易所当地时间展示。行情过期或缺失时不报有效信号。接口失败时说明原因，不编造行情，不隐式改用其他数据源。
- 问中枢时先看主图 centers 或完整响应 structure.platforms。列出上下沿、延伸笔数、相对位置，按要求展开起止时间及价格。position 只比较最后已收价和中枢，越界不等于已经形成三买或三卖。tail 是待确认走势。
- 主图结构和审计严格区分。audit.chart_centers 的 platform 对应 structure.platforms 下标，legs 的 from_index 和 to_index 指向 structure.strokes 的 [时间, 价格]。clipped 表示窗口裁剪，不能把首个可见点当作形成起点。
- matched_center 为复核中枢下标，0 有效，null 表示没有同起点同上下沿的匹配。matched_known_bar 是两端都匹配的复核笔证据时间。known_bar 标记证据所在 K 线，只有收线之后才可使用。复核从相同窗口连续计算，新笔、跨间隔、不补缺。--six 只改变主图口径。未匹配不等于主图错误，不把复核状态当作下单指示。
- 只报告 structure.candidates 中仍可用的候选，检查 basis 对应哪个中枢。分开描述 observations 的待确认、失效和证据不足记录。不要把历史候选归到最近中枢。

## 接口和部署

将本目录的 `nas_chan.py` 放入现有 `chan-analysis/scripts/`，在技能说明中引用本页。客户端仅发送 `GET /api/v1/chan`，参数为 `symbol`、`period`、`mode`、可选的 `adjustment=none` 和 `six=true`。需要已有 Bearer 的 `read` 权限。沿用扫描客户端的 NAS_MARKET_API_URL、NAS_MARKET_SCAN_TOKEN_FILE 和 NAS_MARKET_CA_FILE。只允许内部服务或受信任的 HTTPS 地址。凭证留在本机，不在对话中粘贴。

`structure` 使用与主图相同的行情采样、分析引擎和严格参数。`audit` 复用 `structure.analysis` 中 Rust 延后确认的新笔和笔中枢，不替换主图笔，不复算原 CSV 工具的线段及交易信号。复核分型须等右侧合并块锁定，再由合格的反向端点锁定上一笔。中枢上下沿由前三笔交叠固定，离开后经已锁定的回试整笔不触及边界才记录 exit。窗口前移、历史修订或切换交易时段可能改变结果。

逐根验证请在带有本项目 Rust 扩展的隔离环境执行 `python tests/test_chan_geometry.py`。样本须使用相同的已收线数据、时区、交易时段和复权方式，原技能用新笔并选 `--gap-policy bridge`。技能默认的 `split` 会在缺口处重新开始计算。时间和结构对齐不代表预测准确率。
