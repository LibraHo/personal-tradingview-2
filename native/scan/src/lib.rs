mod advanced_lines;
mod advanced_numeric;
mod agent_client;
mod agent_settings;
mod alpaca;
mod alpaca_http;
mod alpaca_reference;
mod analysis_archive;
mod analysis_drawings;
mod analysis_jobs;
mod analysis_levels;
mod analysis_pattern_rows;
mod analysis_patterns;
mod analysis_price_tests;
mod analysis_ranges;
mod analysis_report;
mod analysis_orchestration;
mod analysis_sample;
mod analysis_strokes;
mod analysis_windows;
mod chan_segments;
mod market_v2;
mod industry_liquidity;
mod chan_report;
mod chan_service;
mod analytics_task;
mod archive_sync;
mod basic_indicators;
mod broker_access;
mod broker_archive;
mod broker_options;
mod broker_provider;
mod broker_rpc;
mod calendar;
mod capital;
mod capital_service;
mod chart_gateway;
mod chart_grid;
mod chart_indicators;
mod chart_strategy;
mod chart_stream;
mod depth;
mod drawing_api;
mod drawings;
mod extended_session;
mod extra;
mod extra_numeric;
mod history;
mod history_access;
mod history_fetch;
mod history_lifecycle;
mod history_page;
mod history_projection;
mod history_read;
mod history_request;
mod history_scope;
mod history_write;
mod indicator_dispatch;
mod hour_bars;
mod indicator_input;
mod indicator_worker;
mod job_store;
mod ledger_batch;
mod ledger_conditions;
mod ledger_embedded;
mod ledger_import;
mod ledger_input;
mod ledger_records;
mod ledger_requests;
mod limit_feedback;
mod limit_ladder;
mod limit_pool;
mod login_socket;
mod macd_events;
mod macd_lines;
mod market_breadth;
mod market_data;
mod market_feed;
mod market_flow;
mod market_manifest;
mod market_routes;
mod market_runtime;
mod monitor_clock;
mod monitor_create;
mod monitor_edits;
mod monitor_notice;
mod monitor_settings;
mod monitor_views;
mod msigm8_numeric;
mod notification_bindings;
mod notification_embedded;
mod notification_profile;
mod notification_worker;
mod notifications;
mod opend_accounts;
mod opend_broker;
mod opend_callback;
mod opend_capacity;
mod opend_chips;
mod opend_commands;
mod opend_fills;
mod opend_funds;
mod opend_handlers;
mod opend_handshake;
mod opend_history;
mod opend_lifecycle;
mod opend_names;
mod opend_options;
mod opend_order_flow;
mod opend_orders;
mod opend_packet;
mod opend_portfolio;
mod opend_positions;
mod opend_push;
mod opend_query;
mod opend_quotes;
mod opend_receive;
mod opend_session;
mod opend_socket;
mod opend_static;
mod opend_streams;
mod opend_submit;
mod opend_trade_quote;
mod opend_trade_wire;
mod opend_transport;
mod opening_range;
mod opening_session;
mod option_queries;
mod order_commit;
mod order_normalize;
mod order_numbers;
mod order_preview;
mod plan_autofill;
mod plan_backfill;
mod plan_boundary;
mod plan_calendar;
mod plan_daily_review;
mod plan_defense;
mod plan_fill;
mod plan_journal;
mod plan_observation;
mod plan_persist;
mod plan_schedule;
mod plan_tracker;
mod protection;
mod python_db;
mod quote_http;
mod quote_status;
mod quote_streams;
mod radar;
mod radar_provider;
mod review;
mod review_db;
mod review_embedded;
mod review_journal;
mod rule_timeline;
mod scan_audit;
mod scan_backfill;
mod scan_batch;
mod scan_boundaries;
mod scan_cache_coverage;
mod scan_calendar_input;
mod scan_decisions;
mod scan_evaluate;
mod scan_execution;
mod scan_execution_scope;
mod scan_history_evaluation;
mod scan_history_rows;
mod scan_io;
mod scan_load;
mod scan_operand;
mod scan_persistence;
mod scan_plan;
mod scan_projection;
mod scan_queue;
mod scan_records;
mod scan_restart;
mod scan_results;
mod scan_run;
mod scan_scheduler;
mod scan_scope;
mod scan_session_gate;
mod scan_signals;
mod scan_submission;
mod scan_tail;
mod scan_tasks;
mod scanner_dispatch;
mod scoped_api;
mod session_compat;
mod settings;
mod sixpulse;
mod sixpulse_numeric;
mod strategy;
mod strategy_commands;
mod strategy_config;
mod strategy_market;
mod strategy_monitor;
mod strategy_order;
mod strategy_registry;
mod strategy_store;
mod stream_maintenance;
mod symbol_search;
mod symbol_snapshot;
mod tdx;
mod tdx_compat;
mod tencent_archive;
mod trade_clock;
mod trade_journal;
mod trade_log;
mod trade_sessions;
mod trading_credentials;
mod trading_presets;
mod vwap_store;
mod watchlists;
mod webhook;
mod worker_dispatch;
mod worker_transport;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyInt, PyList};

use nas_market_indicators::{ema, rma, window_average, EmaFormula, SumMode};

fn float_values(values: &Bound<'_, PyList>) -> Option<Vec<Option<f64>>> {
    values
        .iter()
        .map(|value| {
            if value.is_none() {
                return Some(None);
            }
            let number = value.downcast_exact::<PyFloat>().ok()?.value();
            number.is_finite().then_some(Some(number))
        })
        .collect()
}

#[pyfunction]
fn macd<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyList>,
    fast: f64,
    slow: f64,
    signal: f64,
) -> PyResult<Option<Bound<'py, pyo3::types::PyDict>>> {
    let Some(series) = float_values(values) else {
        return Ok(None);
    };
    if series.iter().any(Option::is_none) {
        return Ok(None);
    }
    let lines = py.allow_threads(move || {
        nas_market_indicators::macd(series.into_iter(), fast, slow, signal, EmaFormula::Weighted)
    });
    let out = pyo3::types::PyDict::new(py);
    for (col, name) in ["macd", "signal", "hist"].iter().enumerate() {
        out.set_item(name, PyList::new(py, lines.iter().map(|r| r[col]))?)?;
    }
    Ok(Some(out))
}

#[pyfunction]
fn rsi<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyList>,
    period: f64,
) -> PyResult<Option<Bound<'py, PyList>>> {
    let Some(closes) = values
        .iter()
        .map(|v| {
            let price = v.downcast_exact::<PyFloat>().ok()?.value();
            price.is_finite().then_some(price)
        })
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(None);
    };
    let result = PyList::empty(py);
    // V1 seeds the scanner's gains/losses with zero even on an empty series.
    if closes.is_empty() {
        result.append(100)?;
    } else {
        let points = py.allow_threads(|| {
            nas_market_indicators::rsi(closes.into_iter(), period, EmaFormula::Weighted)
        });
        for value in points {
            match value {
                None => result.append(100)?,
                Some(value) => result.append(value)?,
            }
        }
    }
    Ok(Some(result))
}

#[pyfunction]
fn bollinger<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyList>,
    period: usize,
    scale: f64,
    compensated: bool,
) -> PyResult<Option<Bound<'py, pyo3::types::PyDict>>> {
    let Some(closes) = float_values(values) else {
        return Ok(None);
    };
    if period == 0 || closes.iter().any(Option::is_none) {
        return Ok(None);
    }
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    // CPython float_pow uses the platform libm pow function. A literal 2.0
    // lets LLVM substitute multiplication, which differs for some doubles.
    let lines = py.allow_threads(|| {
        nas_market_indicators::bollinger::calculate(&closes, period as f64, scale, mode, |v| {
            v.powf(std::hint::black_box(2.0))
        })
    });
    lines.map(|lines| extra::pack(py, lines)).transpose()
}

#[pyfunction]
fn smooth(
    py: Python<'_>,
    values: &Bound<'_, PyList>,
    period: usize,
    operation: &str,
) -> Option<Vec<Option<f64>>> {
    if period == 0 {
        return None;
    }
    let mut series = float_values(values)?;
    py.allow_threads(move || {
        match operation {
            "weighted" => ema(&mut series, period as f64, EmaFormula::Weighted),
            "delta" => ema(&mut series, period as f64, EmaFormula::Delta),
            "rma" => rma(&mut series, period),
            _ => return None,
        }
        Some(series)
    })
}

#[pyfunction]
fn bbi(
    py: Python<'_>,
    values: &Bound<'_, PyList>,
    periods: Vec<f64>,
    compensated: bool,
) -> Option<Vec<Option<f64>>> {
    if periods.is_empty()
        || periods
            .iter()
            .any(|&p| p < 1. || !p.is_finite() || p.fract() != 0.)
    {
        return None;
    }
    let closes = float_values(values)?;
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    Some(py.allow_threads(|| nas_market_indicators::averages::bbi(&closes, &periods, mode)))
}

#[pyfunction]
fn sma(
    py: Python<'_>,
    values: &Bound<'_, PyList>,
    period: usize,
    compensated: bool,
) -> Option<Vec<Option<f64>>> {
    if period == 0 {
        return None;
    }
    let series = float_values(values)?;
    let mode = if compensated {
        SumMode::Compensated
    } else {
        SumMode::Plain
    };
    let result = py.allow_threads(move || {
        let mut output = vec![None; series.len()];
        for (window, slot) in series
            .windows(period)
            .zip(output.iter_mut().skip(period - 1))
        {
            *slot = window_average(window, period as f64, mode);
        }
        output
    });
    Some(result)
}

use nas_market_indicators::comparison::Comparison;

fn comparison(operator: &str) -> PyResult<Comparison> {
    Comparison::parse(operator).ok_or_else(|| PyValueError::new_err("unknown scan comparison"))
}

fn comparison_number(value: &Bound<'_, PyAny>) -> Option<f64> {
    if let Ok(number) = value.downcast_exact::<PyFloat>() {
        return Some(number.value());
    }
    const MAX_EXACT: u64 = 1 << 53;
    let number: i64 = value.downcast_exact::<PyInt>().ok()?.extract().ok()?;
    (number.unsigned_abs() <= MAX_EXACT).then_some(number as f64)
}

fn comparison_values(series: &Bound<'_, PyList>) -> Option<Vec<Option<f64>>> {
    series
        .iter()
        .map(|value| {
            if value.is_none() {
                Some(None)
            } else {
                comparison_number(&value).map(Some)
            }
        })
        .collect()
}

#[pyfunction]
fn nine_turn(values: &Bound<'_, PyList>) -> Option<Vec<Option<i8>>> {
    Some(nas_market_indicators::nine_turn(&comparison_values(
        values,
    )?))
}

#[pyfunction]
fn aroon(values: &Bound<'_, PyList>, period: usize, high: bool) -> Option<Vec<Option<f64>>> {
    let prices = comparison_values(values)?;
    if period == 0 || period > 2000 || prices.contains(&None) {
        return None;
    }
    Some(nas_market_indicators::aroon(&prices, period, high))
}

#[pyfunction]
fn compare_series(
    py: Python<'_>,
    left: &Bound<'_, PyList>,
    right: &Bound<'_, PyList>,
    operator: &str,
) -> PyResult<Option<Vec<Option<bool>>>> {
    let operator = comparison(operator)?;
    let Some(left) = comparison_values(left) else {
        return Ok(None);
    };
    let Some(right) = comparison_values(right) else {
        return Ok(None);
    };
    if left.len() != right.len() {
        return Ok(None);
    }
    Ok(Some(py.allow_threads(move || {
        let mut previous = None;
        left.into_iter()
            .zip(right)
            .map(|(left, right)| {
                let current = left.zip(right);
                let matched = operator.evaluate(current, previous);
                previous = current;
                matched
            })
            .collect()
    })))
}

#[pymodule]
fn nasmarket_scan_native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(
        analysis_price_tests::analysis_price_ranges,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_price_tests::analysis_price_levels,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_strokes::history_anchors, module)?)?;
    module.add_function(wrap_pyfunction!(radar::radar_rest, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::daily_returns, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::flow_merge, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::flow_directory, module)?)?;
    module.add_function(wrap_pyfunction!(chan_report::chan_report, module)?)?;
    module.add_function(wrap_pyfunction!(chan_service::chan_policy, module)?)?;
    module.add_function(wrap_pyfunction!(chan_service::chan_context, module)?)?;
    module.add_function(wrap_pyfunction!(chan_service::chan_tail_closed, module)?)?;
    module.add_function(wrap_pyfunction!(chan_report::chan_retest_checks, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::volume_signal, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::relative_flow, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::chan_zones, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::chan_signals, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::signal_state, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::overlaps, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::chan_momentum, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::sample_issues, module)?)?;
    module.add_function(wrap_pyfunction!(market_v2::flow_totals, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_windows::analysis_valid_bars,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_windows::analysis_confirmed_bars,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_windows::analysis_retracement,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_windows::analysis_stroke_preview,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_windows::analysis_adaptive_strokes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_accounts,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_positions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_orders,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_fills,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_funds,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_wire::opend_pack_capacity,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_portfolio::opend_read_positions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_portfolio::opend_read_funds, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_portfolio::opend_read_orders,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_portfolio::opend_read_fills, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_portfolio::opend_read_capacity,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_portfolio::opend_selected_orders,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_pack_place, module)?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_pack_modify, module)?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_pack_lock, module)?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_set_lock, module)?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_submit_modify, module)?)?;
    module.add_function(wrap_pyfunction!(opend_submit::opend_submit_place, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_commands::opend_modify_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_commands::opend_modify_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_commands::opend_place_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_commands::opend_place_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_commands::opend_placed_order,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_orders::opend_orders_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_orders::opend_orders_page, module)?)?;
    module.add_function(wrap_pyfunction!(opend_fills::opend_fills_request, module)?)?;
    module.add_function(wrap_pyfunction!(opend_fills::opend_fills_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_capacity::opend_capacity_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_capacity::opend_capacity_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_funds::opend_funds_request, module)?)?;
    module.add_function(wrap_pyfunction!(opend_funds::opend_funds_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_accounts::opend_refresh_accounts,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_accounts::opend_select_account,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_accounts::opend_authorized, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_accounts::opend_account_selection,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_positions::opend_positions_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_positions::opend_positions_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_accounts::opend_accounts_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_accounts::opend_accounts_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(nine_turn, module)?)?;
    module.add_function(wrap_pyfunction!(aroon, module)?)?;
    module.add_function(wrap_pyfunction!(chart_grid::market_chart_grid, module)?)?;
    module.add_class::<chart_grid::GridRequest>()?;
    module.add_function(wrap_pyfunction!(chart_grid::chart_grid, module)?)?;
    module.add_function(wrap_pyfunction!(settings::setting, module)?)?;
    module.add_function(wrap_pyfunction!(scan_signals::scan_record_signals, module)?)?;
    module.add_function(wrap_pyfunction!(scan_restart::scan_init, module)?)?;
    module.add_function(wrap_pyfunction!(scan_restart::scan_restart, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_commands::opend_lock_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_commands::opend_lock_accepted,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_options::opend_options_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_options::opend_expirations, module)?)?;
    module.add_function(wrap_pyfunction!(opend_options::opend_contracts, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_options::opend_option_snapshot_volumes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(broker_options::opend_option_book, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_quote::opend_ticket_quotes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_quote::opend_security_type_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_quote::opend_security_type,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_trade_quote::opend_ticket_quote,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(broker_archive::archive_time, module)?)?;
    module.add_function(wrap_pyfunction!(quote_status::quote_status, module)?)?;
    module.add_function(wrap_pyfunction!(quote_status::quote_retry, module)?)?;
    module.add_class::<quote_status::QuoteNames>()?;
    module.add_function(wrap_pyfunction!(quote_http::quote_feature, module)?)?;
    module.add_function(wrap_pyfunction!(quote_http::quote_search, module)?)?;
    module.add_function(wrap_pyfunction!(quote_http::quote_chip_summary, module)?)?;
    module.add_function(wrap_pyfunction!(history_fetch::history_refresh, module)?)?;
    module.add_function(wrap_pyfunction!(history_fetch::history_tail, module)?)?;
    module.add_function(wrap_pyfunction!(quote_status::names_request, module)?)?;
    module.add_function(wrap_pyfunction!(quote_http::snapshot_request, module)?)?;
    module.add_function(wrap_pyfunction!(quote_http::quote_codes, module)?)?;
    module.add_function(wrap_pyfunction!(quote_http::quote_snapshot_result, module)?)?;
    module.add_class::<opend_broker::OpenDBrokerAdapter>()?;
    module.add_function(wrap_pyfunction!(scan_backfill::scan_bars_check, module)?)?;
    module.add_function(wrap_pyfunction!(scan_backfill::scan_merge, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_backfill::scan_extend_calendar,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_backfill::scan_older, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_history_evaluation::scan_evaluate_history,
        module
    )?)?;
    module.add_class::<opend_session::OpenDQuoteSession>()?;
    module.add_function(wrap_pyfunction!(
        opend_session::opend_connect_quote,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_quotes::opend_snapshot_frame,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_push::opend_push_frame, module)?)?;
    module.add_function(wrap_pyfunction!(opend_names::opend_cached_names, module)?)?;
    module.add_function(wrap_pyfunction!(opend_names::opend_names, module)?)?;
    module.add_function(wrap_pyfunction!(opend_session::opend_watchlists, module)?)?;
    broker_provider::register(module)?;
    module.add_class::<broker_rpc::BrokerRpc>()?;
    module.add_function(wrap_pyfunction!(
        strategy_monitor::strategy_monitor,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scanner_dispatch::scanner_dispatch,
        module
    )?)?;
    worker_transport::register(module)?;
    module.add_function(wrap_pyfunction!(
        worker_dispatch::analysis_dispatch,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(worker_dispatch::market_dispatch, module)?)?;
    module.add_function(wrap_pyfunction!(
        worker_dispatch::broker_read_dispatch,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        worker_dispatch::broker_write_dispatch,
        module
    )?)?;
    scan_tasks::register(module)?;
    scan_projection::register(module)?;
    module.add_function(wrap_pyfunction!(
        scan_scheduler::scan_schedule_loop,
        module
    )?)?;
    module.add_class::<scan_scheduler::ScanScheduleTick>()?;
    module.add_function(wrap_pyfunction!(scan_scheduler::scan_schedule_run, module)?)?;
    module.add_function(wrap_pyfunction!(scan_scheduler::scan_monitor_due, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_session_gate::scan_execution_session,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_session_gate::scan_monitor_session,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_scheduler::scan_monitor_markets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_session_gate::scan_execution_window,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_session_gate::scan_execution_deadline,
        module
    )?)?;
    module.add_class::<scan_session_gate::ScanSessionGate>()?;
    module.add_function(wrap_pyfunction!(
        scan_session_gate::scan_schedule_state,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_scheduler::scan_updated_monitor,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_signals::scan_finish_monitor, module)?)?;
    module.add_function(wrap_pyfunction!(chart_stream::chart_key, module)?)?;
    module.add_class::<chart_stream::ChartStream>()?;
    module.add_class::<stream_maintenance::StreamMaintenance>()?;
    module.add_function(wrap_pyfunction!(chart_stream::stream_update, module)?)?;
    module.add_function(wrap_pyfunction!(chart_stream::stream_bars, module)?)?;
    module.add_function(wrap_pyfunction!(chart_stream::stream_publish, module)?)?;
    module.add_function(wrap_pyfunction!(chart_stream::stream_notify, module)?)?;
    module.add_function(wrap_pyfunction!(scan_scope::scan_resolve, module)?)?;
    module.add_class::<scan_scope::ScanScope>()?;
    module.add_function(wrap_pyfunction!(scan_scope::scan_watchlists, module)?)?;
    module.add_function(wrap_pyfunction!(scan_evaluate::scan_evaluate, module)?)?;
    module.add_function(wrap_pyfunction!(scan_evaluate::scan_compare_point, module)?)?;
    module.add_function(wrap_pyfunction!(scan_evaluate::scan_compare_series, module)?)?;
    module.add_function(wrap_pyfunction!(scan_evaluate::scan_compare_exact, module)?)?;
    module.add_function(wrap_pyfunction!(scan_operand::scan_operand, module)?)?;
    module.add_function(wrap_pyfunction!(scan_plan::scan_catalog, module)?)?;
    module.add_function(wrap_pyfunction!(scan_plan::scan_validate_plan, module)?)?;
    module.add_function(wrap_pyfunction!(scan_plan::scan_graph_history, module)?)?;
    module.add_function(wrap_pyfunction!(scan_plan::scan_operand_history, module)?)?;
    module.add_function(wrap_pyfunction!(scan_plan::scan_rule_history, module)?)?;
    module.add_function(wrap_pyfunction!(watchlists::watchlist_import, module)?)?;
    module.add_function(wrap_pyfunction!(watchlists::watchlist_sync, module)?)?;
    module.add_function(wrap_pyfunction!(watchlists::watchlist_merge, module)?)?;
    module.add_function(wrap_pyfunction!(watchlists::watchlist_validate, module)?)?;
    module.add_function(wrap_pyfunction!(settings::get_public_setting, module)?)?;
    module.add_function(wrap_pyfunction!(settings::put_public_setting, module)?)?;
    module.add_function(wrap_pyfunction!(settings::drawing_workspace, module)?)?;
    module.add_function(wrap_pyfunction!(drawing_api::drawing_connection, module)?)?;
    module.add_class::<drawing_api::DrawingEdit>()?;
    module.add_function(wrap_pyfunction!(drawing_api::drawing_capabilities, module)?)?;
    module.add_function(wrap_pyfunction!(drawing_api::drawing_objects, module)?)?;
    module.add_function(wrap_pyfunction!(drawing_api::drawing_read, module)?)?;
    module.add_function(wrap_pyfunction!(drawing_api::drawing_save, module)?)?;
    module.add_function(wrap_pyfunction!(drawings::clean_object, module)?)?;
    module.add_function(wrap_pyfunction!(drawings::drawing_view, module)?)?;
    module.add_function(wrap_pyfunction!(drawings::merge_drawings, module)?)?;

    module.add_function(wrap_pyfunction!(strategy::strategy_closed, module)?)?;
    module.add_function(wrap_pyfunction!(strategy::strategy_signal, module)?)?;
    module.add_class::<plan_autofill::PlanFillRequests>()?;
    module.add_function(wrap_pyfunction!(plan_autofill::plan_fill_suggest, module)?)?;
    module.add_function(wrap_pyfunction!(plan_autofill::plan_fill_agent, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_coverage, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_facts, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_claim, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_finish, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_history, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_stale, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_blanks, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_fields, module)?)?;
    module.add_function(wrap_pyfunction!(plan_fill::plan_fill_settlement, module)?)?;
    module.add_function(wrap_pyfunction!(plan_calendar::plan_session, module)?)?;
    module.add_function(wrap_pyfunction!(plan_calendar::plan_slots, module)?)?;
    module.add_function(wrap_pyfunction!(plan_calendar::plan_series, module)?)?;
    module.add_function(wrap_pyfunction!(plan_calendar::plan_reference, module)?)?;
    module.add_function(wrap_pyfunction!(plan_defense::plan_defense, module)?)?;
    module.add_function(wrap_pyfunction!(plan_defense::plan_series_level, module)?)?;
    module.add_function(wrap_pyfunction!(
        plan_observation::plan_observe_bar,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        plan_observation::plan_observe_day,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(plan_observation::plan_outcome, module)?)?;
    module.add_function(wrap_pyfunction!(plan_schedule::plan_schedule, module)?)?;
    module.add_class::<plan_daily_review::DailyReview>()?;
    module.add_function(wrap_pyfunction!(
        plan_daily_review::plan_reference_sessions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        plan_daily_review::plan_merge_daily,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_enabled, module)?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_complete_days, module)?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_prior_day, module)?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_store_day, module)?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_report, module)?)?;
    module.add_function(wrap_pyfunction!(plan_journal::plan_persist_db, module)?)?;
    module.add_function(wrap_pyfunction!(plan_backfill::plan_backfill, module)?)?;
    module.add_function(wrap_pyfunction!(
        plan_backfill::plan_tracking_worker,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(plan_tracker::tracker_sweep, module)?)?;
    module.add_function(wrap_pyfunction!(plan_tracker::tracker_check, module)?)?;
    module.add_function(wrap_pyfunction!(plan_schedule::plan_pending, module)?)?;
    module.add_function(wrap_pyfunction!(
        plan_schedule::plan_reference_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        plan_schedule::plan_record_attempt,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(plan_persist::plan_persist, module)?)?;
    module.add_function(wrap_pyfunction!(plan_persist::tracker_enabled, module)?)?;
    module.add_function(wrap_pyfunction!(plan_persist::tracker_persist, module)?)?;
    module.add_function(wrap_pyfunction!(plan_schedule::plan_retry, module)?)?;
    module.add_function(wrap_pyfunction!(plan_observation::plan_summary, module)?)?;
    module.add_class::<capital::VwapBatch>()?;
    module.add_function(wrap_pyfunction!(capital::vwap_minutes, module)?)?;
    module.add_function(wrap_pyfunction!(capital::vwap_daily, module)?)?;
    module.add_function(wrap_pyfunction!(capital::capital_flow_points, module)?)?;
    module.add_function(wrap_pyfunction!(capital_service::capital_market_zone, module)?)?;
    module.add_function(wrap_pyfunction!(capital_service::capital_ingest, module)?)?;
    module.add_function(wrap_pyfunction!(capital_service::capital_symbol, module)?)?;
    module.add_function(wrap_pyfunction!(capital_service::capital_quote, module)?)?;
    module.add_function(wrap_pyfunction!(capital_service::capital_vwap, module)?)?;
    module.add_function(wrap_pyfunction!(vwap_store::vwap_thresholds, module)?)?;
    module.add_function(wrap_pyfunction!(vwap_store::vwap_checkpoint, module)?)?;
    module.add_function(wrap_pyfunction!(vwap_store::vwap_daily_points, module)?)?;
    module.add_function(wrap_pyfunction!(
        monitor_notice::monitor_start_message,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        session_compat::monitor_symbol_market,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        session_compat::monitor_scope_markets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(session_compat::monitor_minute, module)?)?;
    module.add_function(wrap_pyfunction!(session_compat::monitor_segments, module)?)?;
    module.add_function(wrap_pyfunction!(
        session_compat::monitor_os_windows,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(session_compat::monitor_os_fixed, module)?)?;
    module.add_function(wrap_pyfunction!(session_compat::monitor_os_slot, module)?)?;
    module.add_function(wrap_pyfunction!(
        webhook::notification_send_webhook,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(agent_client::agent_complete, module)?)?;
    module.add_function(wrap_pyfunction!(
        agent_settings::operator_webhook_url,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        agent_settings::agent_setting_read,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        agent_settings::agent_setting_save,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        agent_settings::agent_server_config,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        agent_settings::agent_active_config,
        module
    )?)?;
    module.add_class::<scan_cache_coverage::ScanCacheCoverage>()?;
    module.add_class::<scan_tail::ScanTail>()?;
    module.add_function(wrap_pyfunction!(scan_load::scan_load, module)?)?;
    module.add_function(wrap_pyfunction!(scan_tail::scan_check_tail, module)?)?;
    module.add_function(wrap_pyfunction!(extended_session::us_segments, module)?)?;
    module.add_function(wrap_pyfunction!(extended_session::extended_bars, module)?)?;
    module.add_function(wrap_pyfunction!(extended_session::session_values, module)?)?;
    module.add_function(wrap_pyfunction!(
        extended_session::required_extended_close,
        module
    )?)?;
    module.add("MONITOR_MAX_EXPIRY", monitor_settings::MAX_EXPIRY)?;
    module.add_function(wrap_pyfunction!(
        monitor_settings::validate_schedule,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        monitor_settings::validate_windows,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        monitor_settings::normalize_validity,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(monitor_settings::validity_status, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_settings::stop_monitor, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::monitor_windows, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::monitor_slot, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::monitor_fixed, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::session_close_for, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::session_windows, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::session_fixed, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_clock::session_slot, module)?)?;
    module.add_function(wrap_pyfunction!(
        indicator_worker::indicator_worker,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_execution_plan, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_scope_snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_scope_summary, module)?)?;
    module.add(
        "SCAN_PROGRESS_FIELDS",
        pyo3::types::PyTuple::new(module.py(), nas_market_storage::jobs::PROGRESS_FIELDS)?,
    )?;
    module.add_function(wrap_pyfunction!(scan_results::scan_job_summaries, module)?)?;
    module.add_function(wrap_pyfunction!(scan_results::scan_plan_results, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_job_summary_row, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_hydrate_job, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_push_audit, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_job_summary, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_queued_job, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_job_view, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_fingerprint, module)?)?;
    module.add_function(wrap_pyfunction!(scan_audit::scan_timing_version, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_history_rows::scan_page_oldest,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_history_rows::scan_merge_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_boundaries::scan_due_close, module)?)?;
    module.add_function(wrap_pyfunction!(scan_boundaries::scan_next_change, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_boundaries::scan_history_limits,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_batch::scan_job_settle, module)?)?;
    module.add_function(wrap_pyfunction!(scan_batch::scan_job_abort, module)?)?;
    module.add_function(wrap_pyfunction!(scan_batch::scan_job_save_row, module)?)?;
    module.add_function(wrap_pyfunction!(scan_batch::scan_job_start, module)?)?;
    module.add_class::<chart_gateway::ChartForward>()?;
    module.add_class::<chart_gateway::GatewayStream>()?;
    module.add_function(wrap_pyfunction!(
        scan_execution_scope::scan_candidate_markets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_execution_scope::scan_recover_targets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_execution_scope::scan_eligible_targets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_execution_scope::scan_freeze_targets,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_execution::scan_execute, module)?)?;
    module.add_class::<scan_execution::ScanExecution>()?;
    module.add_class::<scan_execution::work::ScanWork>()?;
    module.add_function(wrap_pyfunction!(scan_execution::needs_raw_prices, module)?)?;
    module.add_class::<scan_batch::ScanBatch>()?;
    module.add_function(wrap_pyfunction!(
        notification_profile::notification_profile_save,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_profile::notification_profile_delete,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_profile::notification_profile_test,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_profile::notification_public,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_profile::notification_list,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_enqueue,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_prepare,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_dispatch,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_init,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_poll,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_attempt,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_worker::notification_worker,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_embedded::notification_collect_db,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_embedded::notification_recover_db,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_embedded::notification_deliver_db,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notifications::notification_collect,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        monitor_views::notification_monitor_routes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        monitor_create::scan_monitor_create,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        monitor_create::scan_monitor_record,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(monitor_edits::scan_monitor_edit, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_edits::scan_monitor_flags, module)?)?;
    module.add_function(wrap_pyfunction!(
        monitor_edits::scan_monitor_delete,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(monitor_views::scan_cached_days, module)?)?;
    module.add_function(wrap_pyfunction!(monitor_views::scan_monitor_views, module)?)?;
    module.add_function(wrap_pyfunction!(
        notification_bindings::notification_legacy_route,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_bindings::notification_subscribed,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_bindings::notification_channel_configs,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_bindings::notification_queue_signal,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notification_bindings::notification_set_routes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notifications::notification_message,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notifications::notification_recover,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        notifications::notification_deliver,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_quotes::opend_quote_frame, module)?)?;
    module.add_function(wrap_pyfunction!(opend_packet::opend_pack_quote, module)?)?;
    module.add_function(wrap_pyfunction!(opend_receive::opend_receive, module)?)?;
    module.add_class::<opend_transport::OpenDTransport>()?;
    module.add_class::<opend_socket::OpenDSockets>()?;
    module.add_class::<opend_lifecycle::OpenDLifecycle>()?;
    module.add_class::<opend_callback::OpenDCallbacks>()?;
    module.add_class::<opend_handlers::OpenDHandlers>()?;
    module.add_function(wrap_pyfunction!(opend_socket::opend_context_start, module)?)?;
    module.add_function(wrap_pyfunction!(opend_handshake::opend_init_body, module)?)?;
    module.add_function(wrap_pyfunction!(opend_handshake::opend_keep_body, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_handshake::opend_handshake_reply,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        opend_handshake::opend_handshake_ready,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        market_routes::scan_market_sources,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(market_routes::scan_market_menu, module)?)?;
    module.add_function(wrap_pyfunction!(opend_query::opend_query, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_quotes::opend_snapshot_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_quotes::opend_snapshot_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_quotes::opend_snapshot_cache,
        module
    )?)?;
    module.add_class::<opend_chips::StockScreenCache>()?;
    module.add_function(wrap_pyfunction!(opend_chips::stock_screen_fill, module)?)?;
    module.add_function(wrap_pyfunction!(opend_chips::stock_screen_object, module)?)?;
    module.add_function(wrap_pyfunction!(opend_chips::stock_screen_key, module)?)?;

    module.add_function(wrap_pyfunction!(opend_chips::stock_screen_request, module)?)?;
    module.add_function(wrap_pyfunction!(opend_chips::stock_screen_page, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::opend_kline, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::opend_periods, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::period_from_push, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::subscription_key, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::push_matches, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::opend_subscribe, module)?)?;
    module.add_function(wrap_pyfunction!(opend_streams::opend_release, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_drawings::analysis_point, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::analysis_geometry,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::level_candidates,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::range_candidates,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::stroke_candidates,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_drawings::retracement, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::fibonacci_for_frame,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::analysis_patterns_for_chart,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_drawings::analysis_drawing_proposals,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_pattern_rows::chart_patterns,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        analysis_pattern_rows::chart_patterns_exact,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_patterns::price_patterns, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_ranges::range_tests, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_levels::level_tests, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_strokes::analysis_pivots, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_strokes::analysis_swing_points,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_strokes::wick_pivots, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_strokes::swing_chain, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_strokes::stroke_anchors, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_strokes::analysis_stroke_points,
        module
    )?)?;
    module.add_class::<analysis_archive::ConnectedReportArchive>()?;
    module.add_function(wrap_pyfunction!(
        analysis_archive::analysis_archive_owner,
        module
    )?)?;
    module.add_class::<analysis_archive::AnalysisArchive>()?;
    module.add_class::<analysis_archive::ReportArchive>()?;
    module.add_function(wrap_pyfunction!(analysis_jobs::analysis_submit, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_jobs::analysis_run, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_jobs::analysis_poll, module)?)?;
    module.add_class::<analysis_jobs::AnalysisRegistry>()?;
    module.add_function(wrap_pyfunction!(review::ledger_detail, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_save_plan, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_delete_plan, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_manual_fill, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_group_review, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_archive, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_reconcile, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_link_fill, module)?)?;
    module.add_function(wrap_pyfunction!(review::ledger_book, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_save_entry, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_validate_symbol,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_check_instrument,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_input::ledger_trade_fields, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_manual_fields,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_input::ledger_digest, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_snapshot_fingerprint,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_reconcile_fields,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_input::ledger_snapshot_rows,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_conditions::ledger_condition,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_conditions::ledger_condition_ids,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_conditions::ledger_levels, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_conditions::ledger_quantity,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_input::ledger_plan_fields, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_batch::ledger_import_positions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_batch::ledger_ingest_broker,
        module
    )?)?;
    module.add_class::<ledger_requests::LedgerRequests>()?;
    ledger_embedded::register(module)?;
    review_embedded::register(module)?;
    module.add_class::<review_journal::ReviewJournal>()?;
    module.add_function(wrap_pyfunction!(
        ledger_import::ledger_embedded_positions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_import::ledger_embedded_executions,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(review::ledger_schema, module)?)?;
    module.add_function(wrap_pyfunction!(review_db::review_rule_db, module)?)?;
    module.add_function(wrap_pyfunction!(review_db::review_rules_db, module)?)?;
    module.add_function(wrap_pyfunction!(review_db::review_merge_day, module)?)?;
    module.add_function(wrap_pyfunction!(review_db::review_entry_db, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_schema, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_rules, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_save_rule, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_days, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_resolve_fill,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_reference_ids,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_records::review_backlinks, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::review_update_references,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_plan_record,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_snapshot_plan,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_records::ledger_fill_data, module)?)?;
    module.add_function(wrap_pyfunction!(ledger_records::ledger_write_fill, module)?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_broker_source,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        ledger_records::ledger_candidate_pair,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(ledger_records::ledger_fill_view, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_dashboard_data, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_dashboard, module)?)?;
    module.add_function(wrap_pyfunction!(review::review_mentions, module)?)?;
    module.add_class::<trade_log::TradeLog>()?;
    module.add_class::<trade_journal::TradeJournal>()?;
    module.add_function(wrap_pyfunction!(market_breadth::breadth_sample, module)?)?;
    module.add_function(wrap_pyfunction!(analytics_task::analytics_report, module)?)?;
    module.add_function(wrap_pyfunction!(market_breadth::analytics_us, module)?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::analytics_cn, module)?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::analytics_board, module)?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::board_snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(analytics_task::analytics_task, module)?)?;
    module.add_class::<market_breadth::UsBreadth>()?;
    module.add_function(wrap_pyfunction!(market_breadth::breadth_totals, module)?)?;
    module.add_function(wrap_pyfunction!(limit_pool::analytics_feeds, module)?)?;
    module.add_function(wrap_pyfunction!(limit_pool::analytics_read_pool, module)?)?;
    module.add_function(wrap_pyfunction!(limit_pool::limit_pool_params, module)?)?;
    module.add_function(wrap_pyfunction!(limit_pool::limit_pool, module)?)?;
    module.add_function(wrap_pyfunction!(limit_ladder::limit_ladder, module)?)?;
    module.add_function(wrap_pyfunction!(limit_ladder::cohort_ladder, module)?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::limit_dates, module)?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::board_pools, module)?)?;
    module.add_function(wrap_pyfunction!(
        limit_feedback::checked_limit_pool,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(limit_feedback::limit_pool_report, module)?)?;
    module.add_class::<limit_feedback::CohortFeedback>()?;
    module.add_function(wrap_pyfunction!(radar::radar_rows, module)?)?;
    module.add_function(wrap_pyfunction!(radar::radar_breadth, module)?)?;
    radar_provider::register(module)?;
    industry_liquidity::register(module)?;
    module.add_function(wrap_pyfunction!(radar::radar_snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(radar::radar_save_labels, module)?)?;
    module.add_function(wrap_pyfunction!(radar::radar_routed, module)?)?;
    module.add_function(wrap_pyfunction!(radar::radar_cache, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_history::opend_history_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(login_socket::opend_restart_safe, module)?)?;
    module.add_function(wrap_pyfunction!(login_socket::opend_restart_check, module)?)?;
    module.add_function(wrap_pyfunction!(login_socket::opend_login_input, module)?)?;
    module.add_function(wrap_pyfunction!(
        login_socket::opend_restart_allowed,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(login_socket::opend_restart_begin, module)?)?;
    module.add_function(wrap_pyfunction!(
        login_socket::opend_restart_observed,
        module
    )?)?;
    #[cfg(unix)]
    module.add_function(wrap_pyfunction!(login_socket::opend_login_request, module)?)?;
    #[cfg(unix)]
    module.add_function(wrap_pyfunction!(
        login_socket::opend_login_exchange,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_history::opend_history_page, module)?)?;
    module.add_function(wrap_pyfunction!(opend_history::opend_frame_bars, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_history::opend_history_pages,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_history::opend_fetch_bars, module)?)?;

    module.add_function(wrap_pyfunction!(
        opend_order_flow::opend_flow_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_order_flow::opend_book_page, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_order_flow::opend_ticker_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(opend_push::opend_kline_update, module)?)?;
    module.add_function(wrap_pyfunction!(trade_clock::quote_age_seconds, module)?)?;
    module.add_function(wrap_pyfunction!(trade_clock::us_book_timestamp, module)?)?;
    module.add_function(wrap_pyfunction!(trade_clock::option_expired, module)?)?;
    module.add(
        "ACTIVE_ORDERS",
        pyo3::types::PySet::new(
            module.py(),
            nas_market_trading::order_types::ACTIVE.iter().copied(),
        )?,
    )?;
    module.add(
        "ORDER_TYPES",
        pyo3::types::PySet::new(
            module.py(),
            nas_market_trading::order_types::KINDS.iter().copied(),
        )?,
    )?;
    module.add_function(wrap_pyfunction!(order_commit::trade_commit, module)?)?;
    module.add_function(wrap_pyfunction!(order_commit::trade_reconcile, module)?)?;
    module.add_function(wrap_pyfunction!(order_normalize::trade_normalize, module)?)?;
    module.add_function(wrap_pyfunction!(order_numbers::trade_number, module)?)?;
    module.add_function(wrap_pyfunction!(order_numbers::trade_price, module)?)?;
    module.add_function(wrap_pyfunction!(order_preview::trade_preview, module)?)?;
    module.add_function(wrap_pyfunction!(order_preview::trade_capacity, module)?)?;
    module.add_class::<trading_credentials::OperatorCredentials>()?;
    module.add_function(wrap_pyfunction!(protection::protection_record, module)?)?;
    module.add_function(wrap_pyfunction!(protection::pause_protections, module)?)?;
    module.add_function(wrap_pyfunction!(protection::resume_protection, module)?)?;
    module.add_function(wrap_pyfunction!(protection::verify_prior_stops, module)?)?;
    module.add_function(wrap_pyfunction!(protection::stop_config, module)?)?;
    module.add_function(wrap_pyfunction!(protection::stop_prices, module)?)?;
    module.add_function(wrap_pyfunction!(protection::verify_child_stop, module)?)?;
    module.add_function(wrap_pyfunction!(protection::protection_tick, module)?)?;
    module.add_function(wrap_pyfunction!(strategy_order::execute_strategy, module)?)?;
    module.add_function(wrap_pyfunction!(trading_presets::trade_presets, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::market_access, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::drawing_token, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::drawing_bearer, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::entry_origin, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::entry_matches, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::entry_trade_url, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::entry_chart_url, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::public_entry_html, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::chart_forward, module)?)?;
    module.add_function(wrap_pyfunction!(trade_sessions::chart_review_day, module)?)?;
    module.add_function(wrap_pyfunction!(
        alpaca_reference::alpaca_environment,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_config, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_year, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_sessions, module)?)?;
    module.add_function(wrap_pyfunction!(
        alpaca_reference::alpaca_directory,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        alpaca_reference::alpaca_trading_days,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_history, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_quotes, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_ticker, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_assets, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_names, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_search, module)?)?;
    module.add_function(wrap_pyfunction!(
        alpaca_reference::alpaca_watchlists,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_calendar, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_reference::alpaca_days, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_http::alpaca_get, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca_http::alpaca_local_time, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca::alpaca_bucket, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca::alpaca_snapshots, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca::alpaca_pages, module)?)?;
    module.add_function(wrap_pyfunction!(alpaca::alpaca_aggregate, module)?)?;
    module.add_class::<tencent_archive::TencentHistory>()?;
    module.add_class::<tencent_archive::TencentFiles>()?;
    module.add_function(wrap_pyfunction!(scoped_api::allowed_scopes, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::api_scope, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_require, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::issue_scoped_token, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_token_read, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_token_issue, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_token_list, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_token_revoke, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::scoped_inventory, module)?)?;
    module.add_function(wrap_pyfunction!(scoped_api::api_inventory, module)?)?;
    module.add_function(wrap_pyfunction!(broker_archive::broker_records, module)?)?;
    module.add_function(wrap_pyfunction!(broker_archive::archive_fill, module)?)?;
    module.add_function(wrap_pyfunction!(broker_archive::archive_position, module)?)?;
    module.add_function(wrap_pyfunction!(
        broker_archive::archive_instrument,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(broker_archive::archive_finite, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_schema, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_request, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_status, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_enqueue, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_start, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_cursor, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_checkpoint, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_pause, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_finish, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_account, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_accounts, module)?)?;
    module.add_function(wrap_pyfunction!(archive_sync::archive_once, module)?)?;
    module.add_function(wrap_pyfunction!(
        strategy_market::strategy_market_evaluate,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        strategy_monitor::strategy_poll_failure,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        strategy_monitor::strategy_poll_signal,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        strategy_monitor::strategy_poll_receipt,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        strategy_config::validate_strategy,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(strategy::strategy_evaluate, module)?)?;
    module.add_function(wrap_pyfunction!(
        opend_order_flow::opend_state_page,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(depth::depth_project, module)?)?;
    module.add_class::<broker_access::BrokerAccess>()?;
    module.add_function(wrap_pyfunction!(broker_options::nearest_option, module)?)?;
    module.add_function(wrap_pyfunction!(broker_options::option_size, module)?)?;
    module.add_function(wrap_pyfunction!(
        market_routes::market_batch_quotes,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        market_manifest::scanner_feed_identity,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        market_manifest::chart_cache_config,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        market_manifest::watchlist_sources,
        module
    )?)?;
    module.add_class::<quote_streams::ProviderStreams>()?;
    module.add_class::<quote_streams::RoutedStreams>()?;
    module.add_function(wrap_pyfunction!(market_routes::load_provider, module)?)?;
    module.add_function(wrap_pyfunction!(market_runtime::market_start, module)?)?;
    module.add_function(wrap_pyfunction!(market_runtime::archive_worker, module)?)?;
    module.add_function(wrap_pyfunction!(market_runtime::directory_worker, module)?)?;
    module.add_function(wrap_pyfunction!(
        symbol_snapshot::directory_refresh,
        module
    )?)?;
    module.add_class::<market_feed::MarketFeed>()?;
    module.add_class::<market_feed::MarketRouter>()?;
    module.add_function(wrap_pyfunction!(market_routes::market_of, module)?)?;
    module.add_function(wrap_pyfunction!(market_routes::market_route_table, module)?)?;
    module.add_function(wrap_pyfunction!(market_routes::market_identities, module)?)?;
    module.add_function(wrap_pyfunction!(market_routes::market_providers, module)?)?;
    module.add_function(wrap_pyfunction!(market_routes::market_batches, module)?)?;
    module.add_function(wrap_pyfunction!(market_routes::market_metadata, module)?)?;
    module.add_function(wrap_pyfunction!(quote_streams::subscribe_provider, module)?)?;
    module.add_function(wrap_pyfunction!(quote_streams::release_provider, module)?)?;
    module.add_function(wrap_pyfunction!(quote_streams::routed_active, module)?)?;
    module.add_function(wrap_pyfunction!(quote_streams::routed_connected, module)?)?;
    module.add_function(wrap_pyfunction!(quote_streams::routed_subscribe, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::quote_bars, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::fetch_quote_history, module)?)?;
    module.add_function(wrap_pyfunction!(tdx_compat::evaluate_graph, module)?)?;
    module.add_class::<tdx::TdxGraph>()?;
    module.add_class::<trade_sessions::TradingSessions>()?;
    module.add_function(wrap_pyfunction!(trade_sessions::trading_owner, module)?)?;
    module.add_function(wrap_pyfunction!(
        chart_indicators::chart_indicator_bars,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        chart_indicators::chart_indicator_result,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        chart_indicators::formula_validation,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(chart_indicators::chart_formula, module)?)?;
    module.add_class::<chart_strategy::ChartStrategy>()?;
    module.add_function(wrap_pyfunction!(chart_indicators::formula_message, module)?)?;
    module.add_function(wrap_pyfunction!(
        chart_indicators::chart_formula_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(chart_strategy::chart_evaluation, module)?)?;
    module.add_class::<opening_session::OpeningSession>()?;
    module.add_function(wrap_pyfunction!(opening_range::opening_day_fields, module)?)?;
    module.add_function(wrap_pyfunction!(opening_range::opening_select, module)?)?;
    module.add_function(wrap_pyfunction!(opening_range::opening_times, module)?)?;
    module.add_function(wrap_pyfunction!(opening_range::opening_bar, module)?)?;
    module.add_function(wrap_pyfunction!(
        symbol_snapshot::directory_replace,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        symbol_snapshot::directory_sources,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(symbol_snapshot::directory_search, module)?)?;
    module.add_function(wrap_pyfunction!(
        symbol_snapshot::directory_pending,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(symbol_snapshot::directory_cycle, module)?)?;
    module.add_function(wrap_pyfunction!(indicator_input::indicator_ema, module)?)?;
    module.add_function(wrap_pyfunction!(indicator_input::indicator_sma, module)?)?;
    module.add_function(wrap_pyfunction!(indicator_input::indicator_inputs, module)?)?;
    module.add_function(wrap_pyfunction!(
        basic_indicators::indicator_calculate,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_request::history_days, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_request::history_refresh_span,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        history_request::history_needs_refresh,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_request::history_admit, module)?)?;
    module.add_function(wrap_pyfunction!(history_request::history_receipt, module)?)?;
    module.add_class::<history_page::HistoryPage>()?;
    module.add_function(wrap_pyfunction!(history_scope::scoped_history, module)?)?;
    module.add_function(wrap_pyfunction!(history_scope::history_scope, module)?)?;
    module.add_function(wrap_pyfunction!(history_scope::history_prices, module)?)?;
    module.add_function(wrap_pyfunction!(history_scope::history_metadata, module)?)?;
    module.add_function(wrap_pyfunction!(history_scope::history_freshness, module)?)?;
    module.add_class::<history_request::BarsRequest>()?;
    module.add_class::<symbol_search::SymbolDirectory>()?;
    module.add_class::<strategy_store::StrategyDatabase>()?;
    module.add_class::<strategy_registry::StrategyRegistry>()?;
    module.add_class::<strategy_commands::StrategyCommands>()?;
    module.add_class::<job_store::ScanJobSession>()?;
    module.add_function(wrap_pyfunction!(job_store::job_queue_rows, module)?)?;
    module.add_function(wrap_pyfunction!(job_store::job_control_state, module)?)?;
    module.add_function(wrap_pyfunction!(job_store::job_command, module)?)?;
    module.add_class::<scan_persistence::ScanStore>()?;
    module.add_class::<scan_run::ScanRun>()?;
    module.add_function(wrap_pyfunction!(scan_queue::scan_visible_job, module)?)?;
    module.add_function(wrap_pyfunction!(scan_queue::scan_runner, module)?)?;
    module.add_function(wrap_pyfunction!(scan_queue::scan_control, module)?)?;
    module.add_function(wrap_pyfunction!(scan_queue::scan_halt, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_read_job, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_get_record, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_list_records, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_records::scan_monitor_deleted,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_store_summary, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_put_record, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_progress, module)?)?;
    module.add_function(wrap_pyfunction!(scan_records::scan_write_progress, module)?)?;
    module.add_class::<scan_submission::ScanSubmission>()?;
    module.add_function(wrap_pyfunction!(scan_submission::job_submit, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_submission::scan_job_fingerprint,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_submission::scan_retry_request,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(job_store::save_job_checkpoint, module)?)?;
    module.add_function(wrap_pyfunction!(job_store::job_checkpoint, module)?)?;
    module.add_function(wrap_pyfunction!(job_store::save_job_progress, module)?)?;
    module.add_function(wrap_pyfunction!(
        sixpulse_numeric::sixpulse_settings,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(sixpulse_numeric::sixpulse_smooth, module)?)?;
    module.add_function(wrap_pyfunction!(sixpulse_numeric::sixpulse_ratio, module)?)?;
    module.add_function(wrap_pyfunction!(sixpulse_numeric::sixpulse_scalar, module)?)?;
    module.add_function(wrap_pyfunction!(msigm8_numeric::msigm8_histogram, module)?)?;
    module.add_function(wrap_pyfunction!(msigm8_numeric::msigm8_series, module)?)?;
    module.add_function(wrap_pyfunction!(
        sixpulse_numeric::sixpulse_signal_values,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(plan_boundary::plan_six_boundary, module)?)?;
    module.add_function(wrap_pyfunction!(sixpulse::sixpulse_boundary, module)?)?;
    indicator_dispatch::register(module)?;
    module.add_function(wrap_pyfunction!(sixpulse::sixpulse_lines, module)?)?;
    module.add_function(wrap_pyfunction!(sixpulse::sixpulse_signals, module)?)?;
    module.add_function(wrap_pyfunction!(extra::msigm8, module)?)?;
    module.add_function(wrap_pyfunction!(
        advanced_numeric::advanced_parameters,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        advanced_numeric::advanced_average,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(advanced_numeric::advanced_wma, module)?)?;
    module.add_function(wrap_pyfunction!(advanced_numeric::advanced_rsi, module)?)?;
    module.add_function(wrap_pyfunction!(advanced_numeric::advanced_atr, module)?)?;
    module.add_function(wrap_pyfunction!(
        advanced_numeric::advanced_kdj_signals,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(advanced_numeric::advanced_nine, module)?)?;
    module.add_function(wrap_pyfunction!(advanced_numeric::advanced_aroon, module)?)?;
    module.add_function(wrap_pyfunction!(
        advanced_lines::advanced_scalar_lines,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(extra::advanced_indicator, module)?)?;
    module.add_function(wrap_pyfunction!(extra_numeric::extra_period, module)?)?;
    module.add_function(wrap_pyfunction!(extra_numeric::extra_average, module)?)?;
    module.add_function(wrap_pyfunction!(extra_numeric::extra_rolling_sum, module)?)?;
    module.add_function(wrap_pyfunction!(extra_numeric::extra_extreme, module)?)?;
    module.add_function(wrap_pyfunction!(extra_numeric::extra_lines, module)?)?;
    module.add_function(wrap_pyfunction!(extra::extra_indicator, module)?)?;
    module.add_function(wrap_pyfunction!(extra::directional, module)?)?;
    module.add_function(wrap_pyfunction!(
        market_data::historical_chip_fields,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(market_data::finite_number, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::optional_number, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::normalize_bar, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::normalize_snapshots, module)?)?;
    module.add_function(wrap_pyfunction!(market_data::chip_levels, module)?)?;
    option_queries::register(module)?;
    module.add_function(wrap_pyfunction!(market_flow::ticker_rows, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_channel, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_read, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_release, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_levels, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_subscribe, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_idle, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_ticks, module)?)?;
    module.add_function(wrap_pyfunction!(depth::depth_snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(market_flow::option_volumes, module)?)?;
    module.add_class::<rule_timeline::RuleTimeline>()?;
    module.add_class::<scan_decisions::ScanRules>()?;
    module.add_function(wrap_pyfunction!(hour_bars::market_hour_bucket, module)?)?;
    module.add_function(wrap_pyfunction!(hour_bars::market_hour_bars, module)?)?;
    module.add_function(wrap_pyfunction!(hour_bars::hour_bucket, module)?)?;
    module.add_function(wrap_pyfunction!(hour_bars::aggregate_hours, module)?)?;
    module.add_function(wrap_pyfunction!(
        scan_calendar_input::market_annotate,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_calendar_input::market_close_time,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_calendar_input::market_expected_day,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        scan_calendar_input::market_latest_intraday,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(calendar::market_session_fields, module)?)?;
    module.add_function(wrap_pyfunction!(calendar::session_fields, module)?)?;
    module.add_function(wrap_pyfunction!(calendar::annotate_bars, module)?)?;
    module.add_function(wrap_pyfunction!(history::bind_sqlite, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_lifecycle::initialize_history,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_lifecycle::sync_state, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_lifecycle::save_sync_state,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        history_lifecycle::remember_window,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_lifecycle::covering_start, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_lifecycle::history_page_days,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_lifecycle::prune_history, module)?)?;
    module.add_function(wrap_pyfunction!(history_lifecycle::history_status, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_read::adapted_history_rows,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(
        history_access::prune_market_history,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_access::market_cache_info, module)?)?;
    module.add_function(wrap_pyfunction!(history_access::history_row, module)?)?;
    module.add_function(wrap_pyfunction!(history_access::recent_history, module)?)?;
    module.add_function(wrap_pyfunction!(history_access::history_loopback, module)?)?;
    module.add_function(wrap_pyfunction!(history_read::cached_bars, module)?)?;
    module.add_function(wrap_pyfunction!(history::read_history, module)?)?;
    module.add_function(wrap_pyfunction!(
        history_projection::decode_history,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(history_write::persist_bars, module)?)?;
    module.add_function(wrap_pyfunction!(history_write::write_history, module)?)?;
    module.add_function(wrap_pyfunction!(smooth, module)?)?;
    module.add_function(wrap_pyfunction!(macd, module)?)?;
    analysis_orchestration::register(module)?;
    module.add_function(wrap_pyfunction!(analysis_sample::analysis_periods, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_sample::analysis_bars, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_sample::analysis_recent, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_sample::analysis_indicator_snapshot,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_sample::analysis_sample, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_report::analysis_options, module)?)?;
    module.add_function(wrap_pyfunction!(
        analysis_report::analysis_fibonacci,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(analysis_report::analysis_enqueue, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_report::analysis_report, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_report::analysis_watch, module)?)?;
    module.add_function(wrap_pyfunction!(analysis_sample::analysis_labels, module)?)?;
    macd_lines::register(module)?;
    module.add_function(wrap_pyfunction!(macd_events::macd_wave_events, module)?)?;
    module.add_function(wrap_pyfunction!(rsi, module)?)?;
    module.add_function(wrap_pyfunction!(bollinger, module)?)?;
    module.add_function(wrap_pyfunction!(bbi, module)?)?;
    module.add_function(wrap_pyfunction!(extra::vwap, module)?)?;
    module.add_function(wrap_pyfunction!(sma, module)?)?;
    module.add_function(wrap_pyfunction!(compare_series, module)?)
}
