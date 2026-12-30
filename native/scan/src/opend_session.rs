//! Quote connection readiness, request quotas and per-market permission cooldowns.
use crate::{
    hour_bars::{market_hour_bars, market_hour_bucket},
    python_db::with_manager,
};
use nas_market_opend::kline::hourly_source;
use pyo3::{
    exceptions::{PyException, PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PySet, PySlice, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn opend_connect_quote<'py>(
    factory: &Obj<'py>,
    timeout: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = factory.py();
    let seconds = if timeout.is_none() {
        let default = py
            .import("os")?
            .call_method1("getenv", ("OPEND_CONNECT_TIMEOUT_SECONDS", "8"))?;
        let b = py.import("builtins")?;
        let configured = b.call_method1("float", (default,))?;
        b.call_method1("max", (1, b.call_method1("min", (configured, 30))?))?
    } else {
        timeout.clone()
    };
    let context = factory.call0()?;
    let deadline = clock.call_method0("monotonic")?.add(seconds)?;
    let wait = || -> PyResult<()> {
        while !context.call_method0("get_sync_conn_id")?.is_truthy()? {
            if clock.call_method0("monotonic")?.ge(&deadline)? {
                return Err(PyRuntimeError::new_err(
                    "OpenD 连接超时，请检查 OpenD 是否已登录；登录后可重试，无需重启看盘服务",
                ));
            }
            clock.call_method1("sleep", (0.1,))?;
        }
        Ok(())
    };
    if let Err(error) = wait() {
        if error.is_instance_of::<PyException>(py) {
            if let Err(close) = context.call_method0("close") {
                if !close.is_instance_of::<PyException>(py) {
                    return Err(close);
                }
            }
        }
        return Err(error);
    }
    Ok(context)
}

fn market(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("app.opend_market")
}
fn clock(py: Python<'_>) -> PyResult<Obj<'_>> {
    market(py)?.getattr("time")
}
fn permission_error(message: &Obj<'_>) -> PyResult<PyErr> {
    Ok(PyErr::from_value(
        market(message.py())?.call_method1("QuotePermissionError", (message,))?,
    ))
}

fn us_hour(key: &Obj<'_>, period: &Obj<'_>) -> PyResult<bool> {
    Ok(hourly_source(
        &key.get_item(0)?.extract::<String>()?,
        &period.extract::<String>()?,
    ))
}

fn sdk(py: Python<'_>) -> PyResult<Obj<'_>> {
    py.import("importlib")?
        .call_method1("import_module", ("moomoo",))
}

pub(crate) fn reset_on_failure<T>(
    bridge: &Obj<'_>,
    operation: impl FnOnce() -> PyResult<T>,
) -> PyResult<T> {
    let py = bridge.py();
    match operation() {
        Err(err) if err.is_instance_of::<PyException>(py) => {
            // A quota rejection says nothing about transport health. Closing
            // this shared session would also drop unrelated live subscriptions.
            if !err.is_instance(py, &market(py)?.getattr("QuotePermissionError")?)
                && crate::scan_batch::scan_throttle_delay(&err.to_string()).is_none()
            {
                bridge.call_method1("reset", (err.value(py),))?;
            }
            Err(err)
        }
        result => result,
    }
}

#[pyclass(subclass)]
pub struct OpenDQuoteSession;

#[pymethods]
impl OpenDQuoteSession {
    #[new]
    #[pyo3(signature=(*_args, **_kwargs))]
    fn new(_args: &Bound<'_, PyTuple>, _kwargs: Option<&Bound<'_, PyDict>>) -> Self {
        Self
    }
    #[pyo3(signature=(symbol,period))]
    fn cache_revision(
        slf: &Bound<'_, Self>,
        symbol: &str,
        period: Option<&str>,
    ) -> PyResult<String> {
        if hourly_source(symbol, period.unwrap_or_default()) {
            Ok(format!("hours2-{}", slf.getattr("bar_label")?.str()?))
        } else {
            Ok(String::new())
        }
    }
    fn time_label<'py>(slf: &Bound<'py, Self>, symbol: &str, period: &str) -> PyResult<Obj<'py>> {
        if hourly_source(symbol, period) {
            Ok("start".into_pyobject(slf.py())?.into_any())
        } else {
            slf.getattr("bar_label")
        }
    }
    fn _receive_update<'py>(
        slf: &Bound<'py, Self>,
        message: &Obj<'py>,
    ) -> PyResult<(i32, Obj<'py>)> {
        let parse = market(slf.py())?
            .getattr("opend_history")?
            .getattr("_parse_time")?;
        crate::opend_push::receive(slf.as_any(), message, &parse)
    }
    fn chip_summary<'py>(
        slf: &Bound<'py, Self>,
        market: &Obj<'py>,
        offset: &Obj<'py>,
        limit: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        slf.getattr("chip_pages")?
            .call_method1("get", (market, offset, limit, slf.getattr("_fetch_chips")?))
    }
    fn _fetch_chips<'py>(
        slf: &Bound<'py, Self>,
        exchange: &Obj<'py>,
        offset: &Obj<'py>,
        limit: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        with_manager(&slf.getattr("lock")?, |_| {
            slf.call_method0("rate_limit")?;
            let ctx = slf.call_method0("ensure")?;
            let page =
                market(slf.py())?.call_method1("request_page", (ctx, exchange, offset, limit))?;
            slf.setattr("last_activity", clock(slf.py())?.call_method0("monotonic")?)?;
            Ok(page)
        })
    }
    fn cached_names<'py>(
        slf: &Bound<'py, Self>,
        symbols: &Obj<'py>,
    ) -> PyResult<(Bound<'py, PyDict>, Bound<'py, PyList>)> {
        crate::opend_names::opend_cached_names(slf.as_any(), symbols, &clock(slf.py())?)
    }
    fn names<'py>(slf: &Bound<'py, Self>, symbols: &Obj<'py>) -> PyResult<Obj<'py>> {
        crate::opend_names::opend_names(slf.as_any(), symbols, &clock(slf.py())?)
    }
    fn subscribe<'py>(slf: &Bound<'py, Self>, key: &Obj<'py>) -> PyResult<()> {
        let py = slf.py();
        let sdk = sdk(py)?;
        with_manager(&slf.getattr("lock")?, |_| {
            crate::opend_streams::subscribe_channel(
                slf.as_any(),
                &sdk,
                key,
                market(py)?.getattr("MAX_STREAMS")?.extract()?,
                &clock(py)?.getattr("monotonic")?,
            )
        })
    }
    fn unsubscribe_unused(slf: &Bound<'_, Self>) -> PyResult<()> {
        if !slf.getattr("active")?.is_truthy()? {
            return Ok(());
        }
        let py = slf.py();
        let sdk = sdk(py)?;
        with_manager(&slf.getattr("lock")?, |_| {
            crate::opend_streams::release_channels(
                slf.as_any(),
                &sdk,
                &clock(py)?.getattr("monotonic")?,
            )
        })
    }
    #[pyo3(signature=(symbol, expiry, chain=false))]
    fn option_profile<'py>(
        slf: &Bound<'py, Self>,
        symbol: &Obj<'py>,
        expiry: &Obj<'py>,
        chain: bool,
    ) -> PyResult<Bound<'py, PyDict>> {
        with_manager(&slf.getattr("lock")?, |_| {
            let ctx = slf.call_method0("ensure")?;
            crate::option_queries::panel(
                &ctx,
                symbol,
                expiry,
                &slf.getattr("rate_limit")?,
                market(slf.py())?.as_any(),
                chain,
            )
        })
    }
    fn snapshots<'py>(slf: &Bound<'py, Self>, symbols: &Obj<'py>) -> PyResult<(Obj<'py>, bool)> {
        crate::opend_quotes::snapshots(
            slf.as_any(),
            symbols,
            &sdk(slf.py())?,
            market(slf.py())?.as_any(),
        )
    }
    fn fetch_bars<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        days: &Obj<'py>,
        end_date: &Obj<'py>,
        adjustment: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let sdk = sdk(py)?;
        with_manager(&slf.getattr("lock")?, |_| {
            slf.call_method1("check_permission", (key.get_item(0)?,))?;
            reset_on_failure(slf.as_any(), || {
                crate::opend_history::opend_fetch_bars(
                    market(py)?.as_any(),
                    slf.as_any(),
                    key,
                    days,
                    end_date,
                    adjustment,
                    &sdk,
                )
            })
        })
    }
    fn watchlists<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyList>> {
        let all = sdk(slf.py())?
            .getattr("UserSecurityGroupType")?
            .getattr("ALL")?;
        with_manager(&slf.getattr("lock")?, |_| {
            opend_watchlists(slf.as_any(), &all)
        })
    }
    fn close_if_idle(slf: &Bound<'_, Self>) -> PyResult<()> {
        with_manager(&slf.getattr("lock")?, |_| {
            let ctx = slf.getattr("ctx")?;
            if !ctx.is_none()
                && !slf.getattr("active")?.is_truthy()?
                && clock(slf.py())?
                    .call_method0("monotonic")?
                    .sub(slf.getattr("last_activity")?)?
                    .gt(15)?
            {
                ctx.call_method0("close")?;
                slf.setattr("ctx", slf.py().None())?;
            }
            Ok(())
        })
    }
    fn remember_hours<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        bars: &Obj<'py>,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = slf.py();
        with_manager(&slf.getattr("hours_lock")?, |_| {
            let series = slf
                .getattr("native_hours")?
                .call_method1("setdefault", (key, PyDict::new(py)))?
                .downcast_into::<PyDict>()?;
            let tail = py.get_type::<PySlice>().call1((-12, py.None()))?;
            for bar in bars.get_item(tail)?.try_iter()? {
                let bar = bar?;
                series.set_item(bar.get_item("time")?, bar)?;
            }
            let times = series.keys();
            times.sort()?;
            for time in times.iter().take(times.len().saturating_sub(12)) {
                series.del_item(time)?;
            }
            Ok(series.values())
        })
    }
    fn live_rows<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        bars: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let period = key.get_item(1)?;
        if !us_hour(key, &period)? {
            return Ok(bars.clone());
        }
        let native = slf.call_method1("remember_hours", (key, bars))?;
        let touched = PySet::empty(py)?;
        for bar in bars.try_iter()? {
            let stamp = bar?.get_item("time")?;
            touched.add(market_hour_bucket(
                py,
                &stamp,
                &period,
                &slf.getattr("bar_label")?,
            )?)?;
        }
        let result = PyList::empty(py);
        for bar in market_hour_bars(py, &native, &period, &slf.getattr("bar_label")?)? {
            if touched.contains(bar.get_item("time")?)? {
                result.append(bar)?;
            }
        }
        Ok(result.into_any())
    }
    fn subscribe_bars<'py>(
        slf: &Bound<'py, Self>,
        key: &Obj<'py>,
        adjustment: &Obj<'py>,
        emit: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = slf.py();
        if !slf.getattr("live_adjustments")?.contains(adjustment)? {
            return Err(PyValueError::new_err("OpenD 实时 K 线需要前复权"));
        }
        with_manager(&slf.getattr("lock")?, |_| {
            slf.getattr("sinks")?.set_item(key, emit)?;
            let subscribe = || -> PyResult<()> {
                if us_hour(key, &key.get_item(1)?)? {
                    slf.call_method1("fetch_bars", (key, 2, py.None(), adjustment))?;
                }
                slf.call_method1("subscribe", (key,))?;
                Ok(())
            };
            if let Err(err) = subscribe() {
                if err.is_instance_of::<PyException>(py) {
                    slf.getattr("sinks")?
                        .call_method1("pop", (key, py.None()))?;
                }
                return Err(err);
            }
            Ok(())
        })?;
        py.import("functools")?
            .call_method1("partial", (slf.getattr("_cancel_bars")?, key))
    }
    fn _cancel_bars(slf: &Bound<'_, Self>, key: &Obj<'_>) -> PyResult<()> {
        let none = slf.py().None();
        with_manager(&slf.getattr("lock")?, |_| {
            slf.getattr("sinks")?.call_method1("pop", (key, &none))?;
            with_manager(&slf.getattr("hours_lock")?, |_| {
                slf.getattr("native_hours")?
                    .call_method1("pop", (key, &none))?;
                Ok(())
            })?;
            slf.call_method0("unsubscribe_unused")?;
            Ok(())
        })
    }
    fn retry(slf: &Bound<'_, Self>, symbol: &Obj<'_>) -> PyResult<()> {
        with_manager(&slf.getattr("lock")?, |_| {
            let market = slf.call_method1("permission_market", (symbol,))?;
            slf.getattr("permission_errors")?
                .call_method1("pop", (market, slf.py().None()))?;
            Ok(())
        })
    }
    fn cleanup(slf: &Bound<'_, Self>) -> PyResult<()> {
        slf.getattr("depth_feed")?.call_method0("cleanup")?;
        slf.getattr("ticker_feed")?.call_method0("cleanup")?;
        slf.call_method0("close_if_idle")?;
        Ok(())
    }
    fn close(slf: &Bound<'_, Self>) -> PyResult<()> {
        slf.getattr("depth_feed")?.call_method0("close")?;
        slf.getattr("ticker_feed")?.call_method0("close")?;
        with_manager(&slf.getattr("lock")?, |_| {
            let ctx = slf.getattr("ctx")?;
            if ctx.is_truthy()? {
                ctx.call_method0("close")?;
                slf.setattr("ctx", slf.py().None())?;
            }
            for key in ["active", "live_sessions", "sinks"] {
                slf.getattr(key)?.call_method0("clear")?;
            }
            with_manager(&slf.getattr("hours_lock")?, |_| {
                slf.getattr("native_hours")?.call_method0("clear")?;
                Ok(())
            })
        })
    }
    #[staticmethod]
    fn permission_market(symbol: &str) -> &str {
        if symbol.starts_with("SH.") || symbol.starts_with("SZ.") {
            "CN"
        } else {
            symbol.split('.').next().unwrap_or("")
        }
    }
    fn check_permission(slf: &Bound<'_, Self>, symbol: &Obj<'_>) -> PyResult<()> {
        let name = slf.call_method1("permission_market", (symbol,))?;
        let cache = slf.getattr("permission_errors")?;
        let error = cache.call_method1("get", (&name,))?;
        if error.is_truthy()?
            && error
                .get_item("until")?
                .gt(clock(slf.py())?.call_method0("time")?)?
        {
            return Err(permission_error(&error.get_item("message")?)?);
        }
        cache.call_method1("pop", (name, slf.py().None()))?;
        Ok(())
    }
    fn raise_quote_error(slf: &Bound<'_, Self>, symbol: &Obj<'_>, error: &Obj<'_>) -> PyResult<()> {
        let py = slf.py();
        let message = error.str()?.to_string();
        let lower = message.to_lowercase();
        if !message.contains("无权限")
            && !lower.contains("permission")
            && !lower.contains("no quote right")
        {
            return Err(PyRuntimeError::new_err(message));
        }
        let name = slf.call_method1("permission_market", (symbol,))?;
        let hint = if name.eq("CN")? {
            "OpenD 当前没有 A 股行情权限，已保留 NAS 缓存；请检查 OpenD 行情授权及登录网络地区。"
        } else {
            "OpenD 当前没有该市场的行情权限，已保留 NAS 缓存。"
        };
        let details = PyDict::new(py);
        details.set_item("until", clock(py)?.call_method0("time")?.add(300)?)?;
        details.set_item("message", hint)?;
        details.set_item("detail", message)?;
        slf.getattr("permission_errors")?.set_item(name, &details)?;
        Err(permission_error(&details.get_item("message")?.unwrap())?)
    }
    fn rate_limit(slf: &Bound<'_, Self>) -> PyResult<()> {
        paced(slf.as_any(), &clock(slf.py())?, 0.52, false)
    }
    fn reset(slf: &Bound<'_, Self>, message: &Obj<'_>) -> PyResult<()> {
        slf.setattr("last_error", message.str()?)?;
        let ctx = slf.getattr("ctx")?;
        if ctx.is_truthy()? {
            if let Err(error) = ctx.call_method0("close") {
                if !error.is_instance_of::<PyException>(slf.py()) {
                    return Err(error);
                }
            }
        }
        slf.setattr("ctx", slf.py().None())?;
        for key in ["active", "live_sessions", "basis_errors"] {
            slf.getattr(key)?.call_method0("clear")?;
        }
        Ok(())
    }
    fn is_subscribed(slf: &Bound<'_, Self>, key: &Obj<'_>) -> PyResult<bool> {
        slf.getattr("active")?.contains(key)
    }
    fn stream_healthy(slf: &Bound<'_, Self>, key: &Obj<'_>) -> PyResult<bool> {
        Ok(slf.getattr("active")?.contains(key)? && !slf.getattr("basis_errors")?.contains(key)?)
    }
}

fn paced(ctx: &Obj<'_>, clock: &Obj<'_>, interval: f64, always_sleep: bool) -> PyResult<()> {
    let now: f64 = clock.call_method0("monotonic")?.extract()?;
    let last: f64 = ctx.getattr("last_request")?.extract()?;
    let delay = interval - (now - last);
    if always_sleep || delay > 0.0 {
        clock.call_method1("sleep", (delay.max(0.0),))?;
    }
    ctx.setattr("last_request", clock.call_method0("monotonic")?)
}

/// The caller holds the quote context's reentrant lock for the full group sequence.
#[pyfunction]
pub fn opend_watchlists<'py>(
    bridge: &Obj<'py>,
    all_groups: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let py = bridge.py();
    let clock = clock(py)?;
    let ctx = bridge.call_method0("ensure")?;
    bridge.call_method0("rate_limit")?;
    let (ret, data): (Obj, Obj) = ctx
        .call_method1("get_user_security_group", (all_groups,))?
        .extract()?;
    if ret.ne(0)? {
        return Err(PyRuntimeError::new_err(data.str()?.to_string()));
    }
    let groups = PyList::empty(py);
    for row in data.call_method1("to_dict", ("records",))?.try_iter()? {
        let row = row?;
        let name = row.get_item("group_name")?.str()?;
        let kind = row.get_item("group_type")?.str()?;
        if !kind.eq("CUSTOM") && !name.eq("Favorites") {
            continue;
        }
        paced(bridge, &clock, 3.2, true)?;
        let (ret, stocks): (Obj, Obj) =
            ctx.call_method1("get_user_security", (&name,))?.extract()?;
        if ret.ne(0)? {
            return Err(PyRuntimeError::new_err(format!(
                "{}: {}",
                name,
                stocks.str()?
            )));
        }
        let codes = PyDict::new(py);
        for item in stocks.call_method1("to_dict", ("records",))?.try_iter()? {
            codes.set_item(item?.get_item("code")?.str()?, py.None())?;
        }
        let group = PyDict::new(py);
        group.set_item("name", name)?;
        group.set_item("kind", kind)?;
        group.set_item("symbols", codes.keys())?;
        groups.append(group)?;
    }
    bridge.setattr("last_activity", clock.call_method0("monotonic")?)?;
    Ok(groups)
}
