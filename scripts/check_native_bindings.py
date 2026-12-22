"""Exercise packaged application imports and required native bindings without network access."""
import nasmarket_scan_native as native
from app import (
    opend_login_api as login, analysis_drawings as d, analysis_archive as a, analysis_jobs as j,
    stock_search as s, trading as t, opend_order_flow, opend_history, market_analytics, radar,
    notifications, opend_wire, scan_service, monitor_sessions, opend_chips, opend_market,
    chart_patterns, depth, main, scan_calendar, indicators, indicator_math, hour_bars, scan_engine,
    market_data, market_flow, extra_indicators, strategy_rules, strategy_store, plan_daily,
    capital_flow, plan_tracking,
)
from app.operator_credentials import OperatorCredentials as CredentialStore
from app.trade_sessions import TradingSessions as SessionStore

assert CredentialStore is native.OperatorCredentials
assert SessionStore is native.TradingSessions
assert isinstance(j.AnalysisJobs().registry, native.AnalysisRegistry)
assert issubclass(t.TradeEngine, native.BrokerAccess)
assert capital_flow.capital_ingest is native.capital_ingest
assert capital_flow.market_zone is native.capital_market_zone
assert depth.us_book_timestamp is native.us_book_timestamp
assert plan_tracking.tracker_enabled is native.tracker_enabled
assert plan_tracking.tracker_persist is native.tracker_persist
assert scan_engine.scan_catalog is native.scan_catalog
assert scan_service.session_slot is native.session_slot
assert monitor_sessions.session_close_for is native.session_close_for
assert monitor_sessions.session_fixed is native.session_fixed
assert monitor_sessions.session_windows is native.session_windows

assert all((
    native.chan_context, native.chan_policy, native.chan_tail_closed, native.chan_report,
    native.ChartForward, native.GatewayStream, native.scoped_token_read, native.scoped_token_issue,
    native.scoped_token_list, native.scoped_token_revoke, native.scoped_inventory, native.scoped_require,
    a._native_archive,
    capital_flow.capital_flow_points, capital_flow.capital_quote,
    capital_flow.capital_vwap, capital_flow.vwap_daily_points,
    chart_patterns._native_patterns,
    d.level_candidates, d.pivots, d.range_candidates, d.stroke_candidates, d.swing_anchors,
    depth.depth_channel, depth.depth_read, depth.depth_release, depth.levels,
    extra_indicators._native_extra,
    hour_bars.market_hour_bars, hour_bars.market_hour_bucket,
    indicator_math._native_smooth,
    indicators._native_bollinger, indicators._native_sma, indicators.native_directional,
    indicators.native_macd, indicators.native_rsi,
    login.opend_login_input, login.opend_login_request, login.opend_restart_allowed,
    login.opend_restart_begin, login.opend_restart_observed, login.opend_restart_safe,
    main.ChartStream, main.StreamMaintenance, main._native_setting, main.chart_key,
    main.drawing_api._drawing_workspace, main.get_public_setting, main.native_cache.job_command,
    main.native_cache.job_control_state, main.native_cache.job_queue_rows,
    main.native_cache.job_session, main.native_cache.read_job, main.native_cache.read_local,
    main.native_cache.save_job_checkpoint, main.native_cache.save_job_progress,
    main.native_cache.write_local, main.put_public_setting, main.stream_notify, main.stream_update,
    market_analytics.analytics_cn, market_analytics.analytics_us, market_analytics.cohort_ladder,
    market_analytics.limit_pool,
    market_data._native_bar, market_data._native_chips, market_data._native_snapshots,
    market_flow.option_volumes, market_flow.project_ticks,
    monitor_sessions._native_fixed, monitor_sessions._native_slot, monitor_sessions._native_windows,
    notifications._native_collect, notifications._native_deliver, notifications._native_recover,
    opend_chips.StockScreenCache, opend_chips.stock_screen_page, opend_chips.stock_screen_request,
    opend_history._native_page, opend_history._native_request,
    opend_market.OpenDQuoteSession._receive_update, opend_market.OpenDQuoteSession.snapshots,
    opend_market.OpenDQuoteSession.subscribe, opend_market.OpenDQuoteSession.unsubscribe_unused,
    opend_market.opend_kline, opend_market.opend_kline_update, opend_market.opend_snapshot_page,
    opend_order_flow._native_book, opend_order_flow._native_request, opend_order_flow._native_state,
    opend_order_flow._native_ticks,
    opend_wire._native_frame, opend_wire._native_snapshot_request,
    plan_daily._native_outcome, plan_daily._native_reference, plan_daily._native_series,
    plan_daily._native_session, plan_daily._native_slots, plan_daily._native_summary,
    plan_daily.plan_backfill, plan_daily.plan_observe_day, plan_daily.plan_report,
    plan_daily.plan_store_day, plan_daily.plan_tracking_worker,
    radar.distribution_summary, radar.radar_request, radar.radar_snapshot,
    s.SymbolDirectory,
    scan_calendar.market_annotate, scan_calendar.market_close_time,
    scan_calendar.market_expected_day, scan_calendar.market_latest_intraday,
    scan_calendar.native_session_fields,
    scan_engine._native_compare, scan_engine._native_scan_rules, scan_engine._native_timeline,
    scan_engine.scan_evaluate, scan_engine.scan_operand, scan_engine.scan_validate_plan,
    scan_service.ScanRun, scan_service.ScanSubmission, scan_service._native_batch,
    scan_service.scan_control_and_drain, scan_service.scan_evaluate_history,
    scan_service.scan_execution_session, scan_service.scan_finish_monitor,
    scan_service.scan_live_identity, scan_service.scan_load, scan_service.scan_monitor_due,
    scan_service.scan_monitor_session, scan_service.scan_record_signals, scan_service.scan_resolve,
    scan_service.scan_retry_submit, scan_service.scan_schedule_loop, scan_service.scan_watchlists,
    strategy_rules.evaluate, strategy_rules.validate_strategy,
    strategy_store.StrategyRegistry,
    t._native_capacity, t._native_commit, t._native_normalize, t._native_preview,
    t._native_reconcile, t._native_trade_log, t.number, t.price,
))
print("Packaged service and native bindings passed")
