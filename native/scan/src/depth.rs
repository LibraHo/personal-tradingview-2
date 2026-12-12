//! OpenD order-book normalization and per-feed quota. The SDK owns the actual subscription.
use crate::market_data::number;
use pyo3::{
    exceptions::{PyIndexError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyList, PySlice},
};
use std::collections::HashMap;

#[pyfunction]
pub fn depth_levels<'py>(
    py: Python<'py>,
    book: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let result = PyList::empty(py);
    for (key, side) in [("Bid", "buy"), ("Ask", "sell")] {
        let side_rows = book
            .call_method1("get", (key, PyList::empty(py)))?
            .get_item(py.get_type::<PySlice>().call1((py.None(), 60))?)?;
        let mut indices = HashMap::new();
        let mut grouped: Vec<(f64, f64)> = Vec::new();
        for raw in side_rows.try_iter()? {
            let row = raw?;
            let values = (|| -> PyResult<(f64, f64)> {
                Ok((number(&row.get_item(0)?)?, number(&row.get_item(1)?)?))
            })();
            let (price, qty) = match values {
                Ok((p, q)) if p.is_finite() && q.is_finite() && p > 0. && q > 0. => (p, q),
                Ok(_) => continue,
                Err(e)
                    if e.is_instance_of::<PyTypeError>(py)
                        || e.is_instance_of::<PyValueError>(py)
                        || e.is_instance_of::<PyIndexError>(py) =>
                {
                    continue
                }
                Err(e) => return Err(e),
            };
            let i = *indices.entry(price.to_bits()).or_insert_with(|| {
                grouped.push((price, 0.));
                grouped.len() - 1
            });
            grouped[i].1 += qty;
        }
        for (price, qty) in grouped {
            let row = PyDict::new(py);
            row.set_item("side", side)?;
            row.set_item("price", price)?;
            row.set_item("qty", qty)?;
            row.set_item(
                "amount",
                PyFloat::new(py, price * qty).call_method1("__round__", (2,))?,
            )?;
            result.append(row)?;
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn depth_subscribe(
    py: Python<'_>,
    subscriptions: &Bound<'_, PyAny>,
    symbol: &Bound<'_, PyAny>,
    now: f64,
    subscribe: &Bound<'_, PyAny>,
) -> PyResult<()> {
    subscribe_if_needed(py, subscriptions, symbol, now, || {
        subscribe.call0().map(drop)
    })
}

type Obj<'py> = Bound<'py, PyAny>;

fn subscribe_if_needed(
    py: Python<'_>,
    subscriptions: &Obj<'_>,
    symbol: &Obj<'_>,
    now: f64,
    subscribe: impl FnOnce() -> PyResult<()>,
) -> PyResult<()> {
    if !subscriptions.contains(symbol)? {
        if subscriptions.len()? >= 4 {
            return Err(PyValueError::new_err(
                "最多同时订阅四只股票，关闭其他面板后约一分钟释放额度",
            ));
        }
        subscribe()?;
        subscriptions.set_item(symbol, PyList::new(py, [now, now])?)?;
    }
    subscriptions.get_item(symbol)?.set_item(1, now)
}

#[pyfunction]
pub fn depth_idle(subscriptions: &Bound<'_, PyAny>, now: f64) -> PyResult<Vec<Py<PyAny>>> {
    let mut idle = Vec::new();
    for entry in subscriptions.call_method0("items")?.try_iter()? {
        let entry = entry?;
        let [start, used]: [f64; 2] = entry.get_item(1)?.extract()?;
        if now - start >= 65. && now - used >= 65. {
            idle.push(entry.get_item(0)?.unbind());
        }
    }
    Ok(idle)
}

#[pyfunction]
pub fn depth_ticks<'py>(
    cache: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    cached_ticks(cache, symbol, now, || fetch.call0())
}

fn cached_ticks<'py>(
    cache: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: impl FnOnce() -> PyResult<Obj<'py>>,
) -> PyResult<Obj<'py>> {
    if let Some(entry) = cache.get_item(symbol)? {
        let stamp = entry.get_item(0)?.extract::<f64>()?;
        if !(now - stamp >= 0.8) {
            return entry.get_item(1);
        }
    }
    let result = fetch()?;
    cache.set_item(symbol, (now, &result))?;
    Ok(result)
}

#[pyfunction]
pub fn depth_snapshot<'py>(
    cache: &Bound<'py, PyDict>,
    states: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: &Bound<'py, PyAny>,
    fetch_state: &Bound<'py, PyAny>,
    project: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    cached_book(
        cache,
        states,
        symbol,
        now,
        || fetch.call0(),
        || fetch_state.call0(),
        |book, state| project.call1((book, state)),
    )
}

fn cached_book<'py>(
    cache: &Bound<'py, PyDict>,
    states: &Bound<'py, PyDict>,
    symbol: &str,
    now: f64,
    fetch: impl FnOnce() -> PyResult<Obj<'py>>,
    fetch_state: impl FnOnce() -> PyResult<Obj<'py>>,
    project: impl FnOnce(Obj<'py>, Obj<'py>) -> PyResult<Obj<'py>>,
) -> PyResult<Obj<'py>> {
    if let Some(entry) = cache.get_item(symbol)? {
        if now - entry.get_item(0)?.extract::<f64>()? < 2.0 {
            return entry.get_item(1);
        }
    }
    let load = || {
        let book = fetch()?;
        let (stamp, mut state) = if let Some(entry) = states.get_item(symbol)? {
            (entry.get_item(0)?.extract::<f64>()?, entry.get_item(1)?)
        } else {
            (
                0.,
                pyo3::types::PyString::new(cache.py(), "UNKNOWN").into_any(),
            )
        };
        if now - stamp > 10.0 {
            state = fetch_state()?;
            states.set_item(symbol, (now, &state))?;
        }
        let result = project(book, state)?;
        cache.set_item(symbol, (now, &result))?;
        Ok(result)
    };
    let result: PyResult<_> = load();
    if result
        .as_ref()
        .is_err_and(|e| e.is_instance_of::<pyo3::exceptions::PyException>(cache.py()))
    {
        if cache.contains(symbol)? {
            cache.del_item(symbol)?;
        }
    }
    result
}

#[pyfunction]
pub fn depth_project<'py>(
    py: Python<'py>,
    symbol: &Bound<'py, PyAny>,
    book: &Bound<'py, PyAny>,
    state: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    timestamp: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("symbol", symbol)?;
    result.set_item("levels", depth_levels(py, book)?)?;
    result.set_item("market_state", state)?;
    state.hash()?;
    let active = matches!(
        state.extract::<String>().ok().as_deref(),
        Some("MORNING" | "AFTERNOON" | "PRE_MARKET_BEGIN" | "AFTER_HOURS_BEGIN" | "OVERNIGHT")
    );
    result.set_item("active", active)?;
    result.set_item("read_at", clock.call0()?)?;
    for (side, key) in [("Bid", "bid_count"), ("Ask", "ask_count")] {
        result.set_item(
            key,
            book.call_method1("get", (side, PyList::empty(py)))?.len()?,
        )?;
    }
    for (field, key) in [
        ("svr_recv_time_bid", "bid_at"),
        ("svr_recv_time_ask", "ask_at"),
    ] {
        result.set_item(
            key,
            timestamp.call1((book.call_method1("get", (field,))?,))?,
        )?;
    }
    for (field, key) in [
        ("svr_recv_time_bid", "source_time_bid"),
        ("svr_recv_time_ask", "source_time_ask"),
    ] {
        let value = book.call_method1("get", (field,))?;
        result.set_item(
            key,
            if value.is_truthy()? {
                value
            } else {
                py.None().into_bound(py)
            },
        )?;
    }
    Ok(result)
}

fn channels<'py>(feed: &Obj<'py>, sdk: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let kind = feed.getattr("subtype")?.extract::<String>()?;
    PyList::new(feed.py(), [sdk.getattr("SubType")?.getattr(kind)?])
}

fn check_reply<'py>(result: Obj<'py>, ok: &Obj<'py>, prefix: &str) -> PyResult<Obj<'py>> {
    let (ret, data): (Obj, Obj) = result.extract()?;
    if ret.ne(ok)? {
        let message = data
            .str()?
            .to_string()
            .chars()
            .take(220)
            .collect::<String>();
        return Err(PyValueError::new_err(format!("{prefix}{message}")));
    }
    Ok(data)
}

#[pyfunction]
pub fn depth_channel<'py>(
    feed: &Obj<'py>,
    ctx: &Obj<'py>,
    symbol: &Obj<'py>,
    now: f64,
    sdk: &Obj<'py>,
) -> PyResult<()> {
    let py = feed.py();
    subscribe_if_needed(py, &feed.getattr("subscriptions")?, symbol, now, || {
        let ticker = feed.getattr("subtype")?.eq("TICKER")?;
        let opts = PyDict::new(py);
        opts.set_item("subscribe_push", false)?;
        if !ticker || symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
            let session = sdk
                .getattr("Session")?
                .getattr(if ticker { "RTH" } else { "ALL" })?;
            opts.set_item("session", session)?;
        }
        let result = ctx.call_method(
            "subscribe",
            (PyList::new(py, [symbol])?, channels(feed, sdk)?),
            Some(&opts),
        )?;
        check_reply(result, &sdk.getattr("RET_OK")?, "行情订阅失败：")?;
        Ok(())
    })
}

fn market_state<'py>(
    flow: &Obj<'py>,
    ctx: &Obj<'py>,
    symbol: &str,
    ok: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    if flow
        .call_method1("supported", (ctx, symbol, "get_market_state"))?
        .is_truthy()?
    {
        let (ret, state): (Obj, Obj) = flow.call_method1("state", (ctx, symbol))?.extract()?;
        if ret.eq(ok)? && !state.is_none() {
            return Ok(state);
        }
    } else {
        let (ret, frame): (Obj, Obj) = ctx
            .call_method1("get_market_state", (vec![symbol],))?
            .extract()?;
        if ret.eq(ok)? && frame.len()? > 0 {
            return Ok(frame
                .getattr("iloc")?
                .get_item(0)?
                .get_item("market_state")?
                .str()?
                .into_any());
        }
    }
    Ok("UNKNOWN".into_pyobject(ctx.py())?.into_any())
}

#[pyfunction]
pub fn depth_read<'py>(
    feed: &Obj<'py>,
    symbol: &str,
    ticks: bool,
    sdk: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = feed.py();
    let module = py.import("app.depth")?;
    crate::python_db::with_manager(&feed.getattr("lock")?, |_| {
        let clock = module.getattr("time")?;
        let now = clock.call_method0("monotonic")?.extract::<f64>()?;
        let ctx = feed.call_method0("ensure")?;
        feed.call_method1("subscribe", (&ctx, symbol, now, sdk))?;
        let cache = feed.getattr("cache")?.downcast_into::<PyDict>()?;
        if ticks {
            return cached_ticks(&cache, symbol, now, || {
                module.call_method1("ticker_rows", (&ctx, symbol))
            });
        }
        let flow = module.getattr("opend_order_flow")?;
        let ok = sdk.getattr("RET_OK")?;
        cached_book(
            &cache,
            feed.getattr("states")?.downcast()?,
            symbol,
            now,
            || {
                check_reply(
                    flow.call_method1("book", (&ctx, symbol))?,
                    &ok,
                    "盘口读取失败：",
                )
            },
            || market_state(&flow, &ctx, symbol, &ok),
            |book, state| {
                Ok(depth_project(
                    py,
                    symbol.into_pyobject(py)?.as_any(),
                    &book,
                    &state,
                    &clock.getattr("time")?,
                    &module.getattr("us_book_timestamp")?,
                )?
                .into_any())
            },
        )
    })
}

#[pyfunction]
pub fn depth_release(feed: &Obj<'_>, close: bool) -> PyResult<()> {
    let py = feed.py();
    crate::python_db::with_manager(&feed.getattr("lock")?, |_| {
        let ctx = feed.getattr("ctx")?;
        let fields = ["subscriptions", "cache", "states"];
        if close {
            if !ctx.is_none() {
                ctx.call_method0("close")?;
            }
            feed.setattr("ctx", py.None())?;
            for field in fields {
                feed.getattr(field)?.call_method0("clear")?;
            }
            return Ok(());
        }
        if ctx.is_none() {
            return Ok(());
        }
        let sdk = py
            .import("importlib")?
            .call_method1("import_module", ("moomoo",))?;
        let now = py
            .import("app.depth")?
            .getattr("time")?
            .call_method0("monotonic")?
            .extract()?;
        let subscriptions = feed.getattr("subscriptions")?;
        for symbol in depth_idle(&subscriptions, now)? {
            let (ret, _): (Obj, Obj) = ctx
                .call_method1(
                    "unsubscribe",
                    (PyList::new(py, [&symbol])?, channels(feed, &sdk)?),
                )?
                .extract()?;
            // Keep quota and the last observation for a failed unsubscribe.
            if ret.eq(sdk.getattr("RET_OK")?)? {
                for field in fields {
                    feed.getattr(field)?
                        .call_method1("pop", (&symbol, py.None()))?;
                }
            }
        }
        if !subscriptions.is_truthy()? {
            ctx.call_method0("close")?;
            feed.setattr("ctx", py.None())?;
        }
        Ok(())
    })
}
