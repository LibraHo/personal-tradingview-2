# 扫描/账本 Rust 边界迁移

## 通知收件箱
浏览器 `GET /api/scanner/inbox` 和 `POST /api/scanner/inbox?field=read|clear&cursor=...` 的常规入口由 Rust `market_read::Query` 匹配，经原有 `scanner_worker` 私有通道分发。POST 沿用 query-only 契约，规范正整数最大 9,007,199,254,740,991；不符合原生解析的请求在发送命令之前交原 FastAPI/Pydantic 验证（包括历史支持的数字强制转换）。GET 忽略额外参数，重复 query 参数仍取最后一项。没有新增代理 API 作用域、外部网关白名单或公开路径。

私有分发仅接受 `(0,0)`、`(cursor,0)` 或 `(cursor,cursor)`，拒绝浮点、字符串、布尔、超范围及不一致的游标。使用原有 Rust `scan_inbox` 和同一个 service.db 连接工厂，放入现有 worker 异步线程执行以免 SQLite 等待阻塞调度器。没有增加一套 SQL 或第二个数据库状态；原 ASGI 处理器仍调用同一函数。原有鉴权、跨站写拒绝、离线快照写禁用由监听器统一处理，发送后若私有回执丢失返回错误、不再经 ASGI 重发。

读/清除进度只单调推进，游标必须对应已存在事件；禁止按写入时的最新事件自动推进。对 scanner_inbox_state 的更新不会删除 scan_events 或更改 notification_outbox，不触发实际通知。

## 有意保留的运行时边界
- ScanService/scan_io 使用同一活跃 worker、任务队列、asyncio、provider context、SDK 或日历回调。扫描计划、运行、监控和结果由 Rust 实现。既有取消、复用、回执、runner 所属约束不重写。
- 账本业务已由 native storage / LedgerRequests 支撑。普通文件 SQLite 可走直接读/写，嵌入式连接、SQLite URI、自定义 adapters、已有事务和历史 JSON/Pydantic 兼容仍保留。禁止通过另开连接绕过 caller transaction，也不要用 executescript 引入隐式提交。成功或明确拒绝的直接写终结请求；仅安全的 legacy 退让到嵌入式实现。
- 远程填表已有 PlanFillRequests 原生协调器、provider 选择及幂等 claim。Rust listener 的 local-only claim 在远程分支提交前退让，保持原 external provider/行情上下文回调及请求历史。不得把失败/已 claim 的请求当成再次发送机会。本阶段未改变填表、券商归档、通知送达、交易接口或运行中 NAS。
- Python 的自定义指标执行器、moomoo SDK、测试脚本继续存在，不应为了语言占比重写。下一阶段按具体路由与返回分支观察实际 direct/worker/compatibility；本次改动不是完全删除 Python worker。

## 回归范围
- Rust unit：正常 query/frame、上下界、重复字段、不规范及错误输入在发送前退让、未增加 /api/v1/inbox。
- Python isolated worker：与 ASGI 共同 DB 比对、单调进度/晚到事件/并发/无效游标，保留事件和 outbox。
- Rust listener fixture：模拟 Unix worker、鉴权、跨站写拒绝、保留原 schema fallback body、丢回执不重发。
- 对现有 scanner、ledger、plan fill 的隔离测试进行回归；不读取实际账户、发送通知或部署 NAS。

### 本次离线结果
- Rust 1.88.0 下重新构建 release Python 扩展和 debug launcher，均成功，使用独立构建/扩展目录。
- 126 项 scanner/inbox/ledger/plan fill/归档兼容测试通过（含冻结 V1 参考、临时 SQLite、假账本 provider）。新 worker 测试经过生产 market_worker/worker_call 分发链、无 socket，验证原 ASGI 及 RPC 共用状态，outbox 不变。
- 两项 Rust 无 socket inbox 测试通过（query 合同、scope、worker frame、访问规则、422 原样回执）。本地监听器 socket fixture 已编译；执行被环境 TCP bind 权限拒绝（Operation not permitted），**没有通过监听器运行时验收**，未尝试提升权限。没有用源码/单元测试替代实际监听器调用结论。
- 实际路由注册清单 247 个服务/方法/路径/处理器四元组与 docs/ROUTES.md 集合完全一致。原有 /api/v1/chan 的注册顺序与文档顺序差异继续存在，本阶段没有改变顺序或新增 API。
- 没有真实市场、账户、通知传输或 NAS 部署。
