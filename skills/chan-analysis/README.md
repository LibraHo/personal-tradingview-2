# Chan Analysis / 缠论分钟分析技能

可移植 Agent Skill：安装时把此目录整体复制到所用代理的 skills 目录（目录名用 `chan-analysis`），入口 [SKILL.md](SKILL.md)。普通 Python 也可直接用，无第三方包、网络请求、券商凭据或下单能力。

```sh
python scripts/analyze.py bars.csv --timestamp-role open --levels 1 --output report.json --check-prefixes
python scripts/analyze.py bars.csv --levels 1,5,15,30 --clock-tz America/New_York --anchor 09:30 --output multi.json
python -m unittest discover -s tests -v
```

默认只分析 1 分钟。输入为有明确时间语义的真实 OHLC CSV；[方法](references/method.md)说明聚合、证据时间、边界约定、解析和复盘限制。[教程](references/tutorial.md)包含手算与练习，[原文索引](references/lessons.md)覆盖108课。输出是可复核结构证据，不是推荐信号；不要把内部 `confirmed` 理解为稳赚或原文所有流派都认可。测试中的数值系纯手算/软件夹具，不替代真实市场验证。

用自有行情复核前视与收线边界：`python scripts/audit_real.py bars.csv --levels 1,5,15,30`。见 [真实行情验证](references/validation.md)；样本不随仓库分发。

装好技能后可直接要求 Agent：`用 chan-analysis 分析这个 CSV 的 1 分钟走势，输出已确认、候选和证据不足，并标出每个事件的极值 K 线与实际确认收盘时间。`
