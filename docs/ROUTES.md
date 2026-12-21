# V1 接口对照

基线包含 OpenD 交易配置。每行对应一个服务、协议方法、路径和处理函数。同一路径在不同服务有独立的鉴权和验收要求。

| 服务 | 方法 | 路径 | 兼容实现 |
|---|---|---|---|
| 看盘 | GET | `/api/status` | `app.main.status` |
| 看盘 | POST | `/api/quote/retry` | `app.main.retry_quote` |
| 看盘 | GET | `/api/cache/status` | `app.main.cache_status` |
| 看盘 | GET | `/api/trading-config` | `app.main.trading_config` |
| 看盘 | GET | `/api/depth` | `app.main.depth` |
| 看盘 | GET | `/api/order-flow` | `app.main.order_flow` |
| 看盘 | GET | `/api/capital-flow` | `app.main.capital_flow` |
| 看盘 | GET | `/api/classified-vwap` | `app.main.classified_vwap` |
| 看盘 | GET | `/api/option-profile` | `app.main.option_volume_profile` |
| 看盘 | GET | `/api/symbols/search` | `app.main.search_symbols` |
| 看盘 | GET | `/api/symbols/names` | `app.main.symbol_names` |
| 看盘 | GET | `/api/chips/summary` | `app.main.chip_summary` |
| 看盘 | GET | `/api/quotes` | `app.main.quotes` |
| 看盘 | GET | `/api/bars` | `app.main.bars_response` |
| 看盘 | GET | `/api/bars/window` | `app.main.bars_window` |
| 看盘 | GET | `/api/bars/older` | `app.main.older_bars` |
| 看盘 | GET | `/api/indicators` | `app.main.indicators` |
| 看盘 | GET | `/api/opening-range` | `app.main.opening_range` |
| 看盘 | POST | `/api/python-indicator/validate` | `app.main.validate_python_indicator` |
| 看盘 | POST | `/api/python-indicator` | `app.main.python_indicator` |
| 看盘 | POST | `/api/strategy/evaluate` | `app.main.strategy_evaluate` |
| 看盘 | POST | `/api/watchlists/import` | `app.main.import_watchlists` |
| 看盘 | POST | `/api/watchlists/import-moomoo` | `app.main.import_watchlists` |
| 看盘 | GET | `/api/settings/{key}` | `app.main.get_setting` |
| 看盘 | PUT | `/api/settings/{key}` | `app.main.put_setting` |
| 看盘 | WS | `/api/stream` | `app.main.stream` |
| 看盘 | GET | `/api/drawings/capabilities` | `app.drawing_api.capabilities` |
| 看盘 | GET | `/api/drawings/objects` | `app.drawing_api.list_objects` |
| 看盘 | POST | `/api/drawings/objects` | `app.drawing_api.create_object` |
| 看盘 | DELETE | `/api/drawings/objects/{identifier}` | `app.drawing_api.change_object` |
| 看盘 | PATCH | `/api/drawings/objects/{identifier}` | `app.drawing_api.change_object` |
| 看盘 | PUT | `/api/drawings/visibility` | `app.drawing_api.visibility` |
| 看盘 | GET | `/api/market-analysis` | `app.market_analysis.options` |
| 看盘 | GET | `/api/market-analysis/fibonacci` | `app.market_analysis.fibonacci` |
| 看盘 | GET | `/api/market-analysis/structure` | `app.market_analysis.structure` |
| 看盘 | GET | `/api/market-analysis/archive` | `app.market_analysis.history` |
| 看盘 | GET | `/api/market-analysis/archive/{job_id}` | `app.market_analysis.archived` |
| 看盘 | POST | `/api/market-analysis/jobs` | `app.market_analysis.submit` |
| 看盘 | GET | `/api/market-analysis/jobs/{job_id}` | `app.market_analysis.poll` |
| 看盘 | POST | `/api/review/ledger/autofill` | `app.plan_autofill.fill` |
| 看盘 | GET | `/api/review/ledger/autofill/history` | `app.plan_autofill.history` |
| 看盘 | GET | `/api/review/ledger/book` | `app.ledger.book` |
| 看盘 | POST | `/api/review/ledger/plans` | `app.ledger.create_plan` |
| 看盘 | PUT | `/api/review/ledger/plans/{ident}` | `app.ledger.edit_plan` |
| 看盘 | GET | `/api/review/ledger/plans/{ident}` | `app.ledger.get_plan` |
| 看盘 | GET | `/api/review/ledger/plans/{ident}/bars` | `app.ledger.get_bar_history` |
| 看盘 | GET | `/api/review/ledger/plans/{ident}/daily` | `app.ledger.get_daily` |
| 看盘 | DELETE | `/api/review/ledger/plans/{ident}` | `app.ledger.remove_plan` |
| 看盘 | PUT | `/api/review/ledger/plans/{ident}/fills/{fill_id}` | `app.ledger.attach_fill` |
| 看盘 | DELETE | `/api/review/ledger/plans/{ident}/fills/{fill_id}` | `app.ledger.detach_fill` |
| 看盘 | POST | `/api/review/ledger/fills` | `app.ledger.create_fill` |
| 看盘 | GET | `/api/review/ledger/fills/{ident}` | `app.ledger.get_fill` |
| 看盘 | POST | `/api/review/ledger/positions` | `app.ledger.positions` |
| 看盘 | PUT | `/api/review/ledger/fills/{ident}/review` | `app.ledger.review_fill` |
| 看盘 | POST | `/api/review/ledger/reconcile` | `app.ledger.reconcile_fills` |
| 看盘 | GET | `/api/review/ledger/broker` | `app.ledger_broker.sync_status` |
| 看盘 | GET | `/api/review/ledger/opend` | `app.ledger_broker.sync_status` |
| 看盘 | POST | `/api/review/ledger/broker/sync` | `app.ledger_broker.sync_now` |
| 看盘 | POST | `/api/review/ledger/opend/sync` | `app.ledger_broker.sync_now` |
| 看盘 | GET | `/api/review/ledger/backlinks` | `app.review.backlinks` |
| 看盘 | GET | `/api/review/dashboard` | `app.review.dashboard` |
| 看盘 | POST | `/api/review/rules` | `app.review.add_rule` |
| 看盘 | PUT | `/api/review/rules/{rule_id}` | `app.review.update_rule` |
| 看盘 | PUT | `/api/review/days/{day}` | `app.review.save_day` |
| 看盘 | PUT | `/api/review/weeks/{day}` | `app.review.save_week` |
| 看盘 | GET | `/api/review/export` | `app.review.export` |
| 看盘 | POST | `/api/v1/review/ledger/autofill` | `app.plan_autofill.fill` |
| 看盘 | GET | `/api/v1/review/ledger/autofill/history` | `app.plan_autofill.history` |
| 看盘 | GET | `/api/v1/review/ledger/book` | `app.ledger.book` |
| 看盘 | POST | `/api/v1/review/ledger/plans` | `app.ledger.create_plan` |
| 看盘 | PUT | `/api/v1/review/ledger/plans/{ident}` | `app.ledger.edit_plan` |
| 看盘 | GET | `/api/v1/review/ledger/plans/{ident}` | `app.ledger.get_plan` |
| 看盘 | GET | `/api/v1/review/ledger/plans/{ident}/bars` | `app.ledger.get_bar_history` |
| 看盘 | GET | `/api/v1/review/ledger/plans/{ident}/daily` | `app.ledger.get_daily` |
| 看盘 | DELETE | `/api/v1/review/ledger/plans/{ident}` | `app.ledger.remove_plan` |
| 看盘 | PUT | `/api/v1/review/ledger/plans/{ident}/fills/{fill_id}` | `app.ledger.attach_fill` |
| 看盘 | DELETE | `/api/v1/review/ledger/plans/{ident}/fills/{fill_id}` | `app.ledger.detach_fill` |
| 看盘 | POST | `/api/v1/review/ledger/fills` | `app.ledger.create_fill` |
| 看盘 | GET | `/api/v1/review/ledger/fills/{ident}` | `app.ledger.get_fill` |
| 看盘 | POST | `/api/v1/review/ledger/positions` | `app.ledger.positions` |
| 看盘 | PUT | `/api/v1/review/ledger/fills/{ident}/review` | `app.ledger.review_fill` |
| 看盘 | POST | `/api/v1/review/ledger/reconcile` | `app.ledger.reconcile_fills` |
| 看盘 | GET | `/api/v1/review/ledger/broker` | `app.ledger_broker.sync_status` |
| 看盘 | GET | `/api/v1/review/ledger/opend` | `app.ledger_broker.sync_status` |
| 看盘 | POST | `/api/v1/review/ledger/broker/sync` | `app.ledger_broker.sync_now` |
| 看盘 | POST | `/api/v1/review/ledger/opend/sync` | `app.ledger_broker.sync_now` |
| 看盘 | GET | `/api/v1/review/ledger/backlinks` | `app.review.backlinks` |
| 看盘 | GET | `/api/v1/review/dashboard` | `app.review.dashboard` |
| 看盘 | GET | `/api/v1/review/rules` | `app.review.list_rules` |
| 看盘 | POST | `/api/v1/review/rules` | `app.review.add_rule` |
| 看盘 | PUT | `/api/v1/review/rules/{rule_id}` | `app.review.update_rule` |
| 看盘 | PUT | `/api/v1/review/days/{day}` | `app.review.replace_day` |
| 看盘 | PATCH | `/api/v1/review/days/{day}` | `app.review.patch_day` |
| 看盘 | GET | `/api/v1/review/days/{day}` | `app.review.get_day` |
| 看盘 | GET | `/api/v1/review/days` | `app.review.list_days` |
| 看盘 | GET | `/api/v1/review/weeks/{day}` | `app.review.get_week` |
| 看盘 | PUT | `/api/v1/review/weeks/{day}` | `app.review.replace_week` |
| 看盘 | GET | `/api/v1/review/export` | `app.review.export` |
| 看盘 | GET | `/api/chart/time-grid` | `app.radar.time_grid` |
| 看盘 | GET | `/api/radar/liquidity` | `app.radar.liquidity` |
| 看盘 | GET | `/api/radar/catalog` | `app.radar.catalog` |
| 看盘 | GET | `/api/radar/members` | `app.radar.members` |
| 看盘 | GET | `/api/radar/heatmap` | `app.radar.heatmap` |
| 看盘 | GET | `/api/radar/emotion` | `app.radar.emotion` |
| 看盘 | GET | `/api/radar/limit-up` | `app.scan_api.limit_board` |
| 看盘 | GET | `/api/radar/analytics` | `app.scan_api.emotion_analytics` |
| 看盘 | GET | `/api/v1/watchlists` | `app.scan_api.watchlists` |
| 看盘 | POST | `/api/v1/scope-preview` | `app.scan_api.scope_preview` |
| 看盘 | GET | `/api/v1/plans` | `app.scan_api.plans` |
| 看盘 | POST | `/api/v1/plans` | `app.scan_api.create_plan` |
| 看盘 | GET | `/api/v1/plans/{ident}` | `app.scan_api.get_plan` |
| 看盘 | PUT | `/api/v1/plans/{ident}` | `app.scan_api.update_plan` |
| 看盘 | DELETE | `/api/v1/plans/{ident}` | `app.scan_api.delete_plan` |
| 看盘 | POST | `/api/v1/plans/{ident}/copy` | `app.scan_api.copy_plan` |
| 看盘 | POST | `/api/v1/plans/{ident}/run` | `app.scan_api.run` |
| 看盘 | GET | `/api/v1/plans/{ident}/results` | `app.scan_api.plan_results` |
| 看盘 | GET | `/api/v1/jobs` | `app.scan_api.jobs` |
| 看盘 | GET | `/api/v1/requests/{request_id}` | `app.scan_api.request_receipt` |
| 看盘 | GET | `/api/v1/jobs/{ident}` | `app.scan_api.job` |
| 看盘 | POST | `/api/v1/jobs/{ident}/retry` | `app.scan_api.retry` |
| 看盘 | POST | `/api/v1/jobs/{ident}/cancel` | `app.scan_api.cancel` |
| 看盘 | POST | `/api/v1/jobs/{ident}/pause` | `app.scan_api.pause` |
| 看盘 | POST | `/api/v1/jobs/{ident}/resume` | `app.scan_api.resume` |
| 看盘 | GET | `/api/v1/push-profiles` | `app.scan_api.push_profiles` |
| 看盘 | POST | `/api/v1/stock-watches` | `app.scan_api.create_stock_watch` |
| 看盘 | GET | `/api/v1/monitors` | `app.scan_api.monitors` |
| 看盘 | POST | `/api/v1/monitors` | `app.scan_api.monitor` |
| 看盘 | GET | `/api/v1/monitors/{ident}` | `app.scan_api.get_monitor` |
| 看盘 | PUT | `/api/v1/monitors/{ident}` | `app.scan_api.update_monitor` |
| 看盘 | DELETE | `/api/v1/monitors/{ident}` | `app.scan_api.delete_monitor` |
| 看盘 | POST | `/api/v1/monitors/{ident}/{action}` | `app.scan_api.monitor_action` |
| 看盘 | GET | `/api/v1/events` | `app.scan_api.events` |
| 看盘 | GET | `/api/v1/health` | `app.scan_api.health` |
| 看盘 | GET | `/api/v1/markets` | `app.scan_api.markets` |
| 看盘 | GET | `/api/v1/sectors` | `app.scan_api.sectors` |
| 看盘 | GET | `/api/v1/sectors/heatmap` | `app.scan_api.heatmap` |
| 看盘 | GET | `/api/v1/sectors/members` | `app.scan_api.members` |
| 看盘 | GET | `/api/v1/emotion` | `app.scan_api.emotion` |
| 看盘 | GET | `/api/v1/limit-up` | `app.scan_api.limit_board` |
| 看盘 | GET | `/api/v1/emotion/analytics` | `app.scan_api.emotion_analytics` |
| 看盘 | GET | `/api/v1/chan` | `app.scan_api.chan` |
| 看盘 | GET | `/api/v1/bars` | `app.scan_api.bars` |
| 看盘 | GET | `/api/v1/quotes` | `app.scan_api.quotes` |
| 看盘 | GET | `/api/v1/tokens` | `app.scan_api.tokens` |
| 看盘 | POST | `/api/v1/tokens` | `app.scan_api.token` |
| 看盘 | DELETE | `/api/v1/tokens/{ident}` | `app.scan_api.revoke` |
| 看盘 | GET | `/api/scanner/watchlists` | `app.scan_api.watchlists` |
| 看盘 | POST | `/api/scanner/scope-preview` | `app.scan_api.scope_preview` |
| 看盘 | GET | `/api/scanner/plans` | `app.scan_api.plans` |
| 看盘 | POST | `/api/scanner/plans` | `app.scan_api.create_plan` |
| 看盘 | GET | `/api/scanner/plans/{ident}` | `app.scan_api.get_plan` |
| 看盘 | PUT | `/api/scanner/plans/{ident}` | `app.scan_api.update_plan` |
| 看盘 | DELETE | `/api/scanner/plans/{ident}` | `app.scan_api.delete_plan` |
| 看盘 | POST | `/api/scanner/plans/{ident}/copy` | `app.scan_api.copy_plan` |
| 看盘 | POST | `/api/scanner/plans/{ident}/run` | `app.scan_api.run` |
| 看盘 | GET | `/api/scanner/plans/{ident}/results` | `app.scan_api.plan_results` |
| 看盘 | GET | `/api/scanner/jobs` | `app.scan_api.jobs` |
| 看盘 | GET | `/api/scanner/jobs/{ident}` | `app.scan_api.job` |
| 看盘 | POST | `/api/scanner/jobs/{ident}/retry` | `app.scan_api.retry` |
| 看盘 | POST | `/api/scanner/jobs/{ident}/cancel` | `app.scan_api.cancel` |
| 看盘 | POST | `/api/scanner/jobs/{ident}/pause` | `app.scan_api.pause` |
| 看盘 | POST | `/api/scanner/jobs/{ident}/resume` | `app.scan_api.resume` |
| 看盘 | GET | `/api/scanner/push-profiles` | `app.scan_api.push_profiles` |
| 看盘 | POST | `/api/scanner/stock-watches` | `app.scan_api.create_stock_watch` |
| 看盘 | GET | `/api/scanner/monitors` | `app.scan_api.monitors` |
| 看盘 | POST | `/api/scanner/monitors` | `app.scan_api.monitor` |
| 看盘 | GET | `/api/scanner/monitors/{ident}` | `app.scan_api.get_monitor` |
| 看盘 | PUT | `/api/scanner/monitors/{ident}` | `app.scan_api.update_monitor` |
| 看盘 | DELETE | `/api/scanner/monitors/{ident}` | `app.scan_api.delete_monitor` |
| 看盘 | POST | `/api/scanner/monitors/{ident}/{action}` | `app.scan_api.monitor_action` |
| 看盘 | GET | `/api/scanner/inbox` | `app.scan_api.inbox` |
| 看盘 | POST | `/api/scanner/inbox` | `app.scan_api.update_inbox` |
| 看盘 | GET | `/api/scanner/events` | `app.scan_api.events` |
| 看盘 | GET | `/api/scanner/health` | `app.scan_api.health` |
| 看盘 | GET | `/{path:path}` | `app.main.frontend` |
| 交易 TLS | GET | `/health` | `app.trade_api.health` |
| 交易 TLS | GET | `/api/trade/auth` | `app.trade_api.auth` |
| 交易 TLS | GET | `/api/trade/drawing-token` | `app.trade_api.drawing_access` |
| 交易 TLS | POST | `/api/trade/setup` | `app.trade_api.setup` |
| 交易 TLS | POST | `/api/trade/login` | `app.trade_api.login` |
| 交易 TLS | POST | `/api/trade/logout` | `app.trade_api.logout` |
| 交易 TLS | GET | `/api/trade/state` | `app.trade_api.state` |
| 交易 TLS | GET | `/api/trade/accounts` | `app.trade_api.accounts` |
| 交易 TLS | GET | `/api/trade/snapshot` | `app.trade_api.snapshot` |
| 交易 TLS | GET | `/api/trade/quote` | `app.trade_api.quote` |
| 交易 TLS | GET | `/api/trade/options` | `app.trade_api.options` |
| 交易 TLS | GET | `/api/trade/options/nearest` | `app.trade_api.nearest` |
| 交易 TLS | GET | `/api/trade/options/size` | `app.trade_api.option_size` |
| 交易 TLS | POST | `/api/trade/unlock` | `app.trade_api.unlock` |
| 交易 TLS | POST | `/api/trade/lock` | `app.trade_api.lock` |
| 交易 TLS | POST | `/api/trade/preview` | `app.trade_api.preview` |
| 交易 TLS | POST | `/api/trade/commit` | `app.trade_api.commit` |
| 交易 TLS | GET | `/api/trade/journal` | `app.trade_api.journal` |
| 交易 TLS | POST | `/api/trade/reconcile` | `app.trade_api.reconcile` |
| 交易 TLS | POST | `/api/trade/acknowledge` | `app.trade_api.acknowledge` |
| 交易 TLS | GET | `/api/trade/presets` | `app.trade_api.presets` |
| 交易 TLS | POST | `/api/trade/protection/resume` | `app.trade_api.resume_protection` |
| 交易 TLS | PUT | `/api/trade/presets` | `app.trade_api.save_presets` |
| 交易 TLS | GET | `/api/trade/agent-settings` | `app.agent_settings.read` |
| 交易 TLS | GET | `/api/trade/plan-agent` | `app.agent_settings.read` |
| 交易 TLS | PUT | `/api/trade/agent-settings` | `app.agent_settings.save` |
| 交易 TLS | PUT | `/api/trade/plan-agent` | `app.agent_settings.save` |
| 交易 TLS | GET | `/api/trade/market-analysis` | `app.market_analysis.options` |
| 交易 TLS | GET | `/api/trade/market-analysis/fibonacci` | `app.market_analysis.fibonacci` |
| 交易 TLS | GET | `/api/trade/market-analysis/structure` | `app.market_analysis.structure` |
| 交易 TLS | POST | `/api/trade/market-analysis` | `app.market_analysis.analyze` |
| 交易 TLS | GET | `/api/trade/market-analysis/archive` | `app.market_analysis.history` |
| 交易 TLS | GET | `/api/trade/market-analysis/archive/{job_id}` | `app.market_analysis.archived` |
| 交易 TLS | POST | `/api/trade/market-analysis/jobs` | `app.market_analysis.submit` |
| 交易 TLS | GET | `/api/trade/market-analysis/jobs/{job_id}` | `app.market_analysis.poll` |
| 交易 TLS | GET | `/api/trade/notifications` | `app.notification_api.read` |
| 交易 TLS | GET | `/api/trade/notifications/profiles` | `app.notification_api.profiles` |
| 交易 TLS | POST | `/api/trade/notifications/channels` | `app.notification_api.create` |
| 交易 TLS | PUT | `/api/trade/notifications/channels/{ident}` | `app.notification_api.update` |
| 交易 TLS | DELETE | `/api/trade/notifications/channels/{ident}` | `app.notification_api.delete` |
| 交易 TLS | POST | `/api/trade/notifications/channels/{ident}/test` | `app.notification_api.test` |
| 交易 TLS | GET | `/api/trade/api-management/inventory` | `app.api_management.inventory` |
| 交易 TLS | GET | `/api/trade/api-management/tokens` | `app.api_management.tokens` |
| 交易 TLS | POST | `/api/trade/api-management/tokens` | `app.api_management.create` |
| 交易 TLS | DELETE | `/api/trade/api-management/tokens/{ident}` | `app.api_management.revoke` |
| 交易 TLS | PUT | `/api/drawings/{path:path}` | `app.chart_gateway.drawing_proxy` |
| 交易 TLS | DELETE | `/api/drawings/{path:path}` | `app.chart_gateway.drawing_proxy` |
| 交易 TLS | PATCH | `/api/drawings/{path:path}` | `app.chart_gateway.drawing_proxy` |
| 交易 TLS | POST | `/api/drawings/{path:path}` | `app.chart_gateway.drawing_proxy` |
| 交易 TLS | GET | `/api/drawings/{path:path}` | `app.chart_gateway.drawing_proxy` |
| 交易 TLS | PATCH | `/api/v1/review/days/{day}` | `app.chart_gateway.review_patch_proxy` |
| 交易 TLS | DELETE | `/api/v1/{path:path}` | `app.chart_gateway.agent_proxy` |
| 交易 TLS | PUT | `/api/v1/{path:path}` | `app.chart_gateway.agent_proxy` |
| 交易 TLS | POST | `/api/v1/{path:path}` | `app.chart_gateway.agent_proxy` |
| 交易 TLS | GET | `/api/v1/{path:path}` | `app.chart_gateway.agent_proxy` |
| 交易 TLS | DELETE | `/api/market/{path:path}` | `app.chart_gateway.market_proxy` |
| 交易 TLS | PUT | `/api/market/{path:path}` | `app.chart_gateway.market_proxy` |
| 交易 TLS | POST | `/api/market/{path:path}` | `app.chart_gateway.market_proxy` |
| 交易 TLS | GET | `/api/market/{path:path}` | `app.chart_gateway.market_proxy` |
| 交易 TLS | WS | `/api/market/stream` | `app.chart_gateway.market_stream` |
| 交易 TLS | GET | `/api/trade/strategies` | `app.strategy_api.listing` |
| 交易 TLS | POST | `/api/trade/strategies/save` | `app.strategy_api.save` |
| 交易 TLS | POST | `/api/trade/strategies/test` | `app.strategy_api.test` |
| 交易 TLS | POST | `/api/trade/strategies/start` | `app.strategy_api.start` |
| 交易 TLS | POST | `/api/trade/strategies/delete` | `app.strategy_api.delete` |
| 交易 TLS | GET | `/api/trade/strategies/events` | `app.strategy_api.events` |
| 交易 TLS | POST | `/api/trade/strategies/arm` | `app.strategy_api.arm` |
| 交易 TLS | POST | `/api/trade/strategies/disarm` | `app.strategy_api.disarm` |
| 交易 TLS | GET | `/api/trade/opend/status` | `app.opend_login_api.status` |
| 交易 TLS | GET | `/api/trade/opend/captcha` | `app.opend_login_api.captcha` |
| 交易 TLS | POST | `/api/trade/opend/input` | `app.opend_login_api.submit` |
| 交易 TLS | GET | `/{path:path}` | `app.trade_api.frontend` |
