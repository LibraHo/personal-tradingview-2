//! Source selection, deadlines and cache policy for OpenD capital flow and classified VWAP.
use crate::{
    capital::capital_flow_points, market_data::finite_number, vwap_store::vwap_thresholds,
};
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn capital_symbol<'py>(symbol: &Obj<'py>) -> PyResult<Obj<'py>> {
    let name = symbol.call_method0("upper")?;
    let code = name.downcast::<PyString>()?.to_cow()?;
    let valid = match code.split_once('.') {
        Some(("US", s)) => {
            s.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                && (1..=12).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.')
        }
        Some(("SH" | "SZ", s)) => s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()),
        _ => false,
    };
    if !valid {
        return Err(PyValueError::new_err("资金指标支持 A 股及美股股票／ETF"));
    }
    Ok(name)
}

fn locked<T>(owner: &Obj<'_>, operation: impl FnOnce() -> PyResult<T>) -> PyResult<T> {
    let lock = owner.getattr("lock")?;
    let py = owner.py();
    lock.call_method0("__enter__")?;
    let result = operation();
    match &result {
        Ok(_) => {
            lock.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
        }
        Err(e) => {
            lock.call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
        }
    }
    result
}

fn trim(v: &Obj<'_>, cap: usize) -> PyResult<String> {
    Ok(v.str()?.to_cow()?.chars().take(cap).collect())
}

fn insert(cache: &Obj<'_>, key: &Obj<'_>, value: &Obj<'_>) -> PyResult<()> {
    if cache.len()? >= 16 {
        if let Some(first) = cache.try_iter()?.next() {
            cache.call_method1("pop", (first?,))?;
        }
    }
    cache.set_item(key, value)
}

#[pyfunction]
pub fn capital_quote<'py>(
    service: &Obj<'py>,
    symbol: &Obj<'py>,
    cycle: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = service.py();
    let symbol = service.call_method1("validate_symbol", (symbol,))?;
    if !cycle.eq("intraday")? && !cycle.eq("day")? {
        return Err(PyValueError::new_err("资金周期须为 intraday 或 day"));
    }
    let app = py.import("app.capital_flow")?;
    let clock = app.getattr("time")?;
    let key = PyTuple::new(py, [&symbol, cycle])?;
    locked(service, || {
        let cache = service.getattr("cache")?;
        let old = cache.call_method1("get", (&key,))?;
        let now = clock.call_method0("monotonic")?;
        if old.is_truthy()? && now.sub(old.get_item(0)?)?.lt(30)? {
            return old.get_item(1);
        }
        let fetch = || -> PyResult<Obj<'py>> {
            let bridge = service.getattr("bridge")?;
            let read = py.import("app.market_flow")?.getattr("quote_result")?;
            let (rows, price) = locked(&bridge, || {
                bridge.call_method0("rate_limit")?;
                let ctx = bridge.call_method0("ensure")?;
                let args = PyDict::new(py);
                args.set_item(
                    "period_type",
                    if cycle.eq("intraday")? {
                        "INTRADAY"
                    } else {
                        "DAY"
                    },
                )?;
                let rows =
                    read.call1((ctx.call_method("get_capital_flow", (&symbol,), Some(&args))?,))?;
                bridge.setattr("last_activity", clock.call_method0("monotonic")?)?;
                let snapshot = || -> PyResult<Option<f64>> {
                    bridge.call_method0("rate_limit")?;
                    let codes = PyList::new(py, [&symbol])?;
                    let quotes =
                        read.call1((ctx.call_method1("get_market_snapshot", (codes,))?,))?;
                    if quotes.is_truthy()? {
                        finite_number(&quotes.get_item(0)?.call_method1("get", ("last_price",))?)
                    } else {
                        Ok(None)
                    }
                };
                let price = match snapshot() {
                    Err(e) if e.is_instance_of::<PyException>(py) => None,
                    other => other?,
                };
                Ok((rows, price))
            })?;
            let zone = app.call_method1("market_zone", (&symbol,))?;
            let points = capital_flow_points(&rows, &zone)?;
            let data = PyDict::new(py);
            data.set_item("symbol", &symbol)?;
            data.set_item("cycle", cycle)?;
            data.set_item("points", &points)?;
            data.set_item("source", "moomoo OpenD")?;
            data.set_item(
                "currency",
                if symbol.call_method1("startswith", ("US.",))?.is_truthy()? {
                    "USD"
                } else {
                    "CNY"
                },
            )?;
            data.set_item("stale", false)?;
            data.set_item(
                "trade_date",
                if points.is_empty() {
                    py.None().into_bound(py)
                } else {
                    points.get_item(points.len() - 1)?.get_item("trade_date")?
                },
            )?;
            data.set_item("read_at", clock.call_method0("time")?)?;
            data.set_item("current_price", price)?;
            insert(
                &cache,
                &key,
                PyTuple::new(py, [&now, data.as_any()])?.as_any(),
            )?;
            Ok(data.into_any())
        };
        match fetch() {
            Err(e) if e.is_instance_of::<PyException>(py) && old.is_truthy()? => {
                let data = py.get_type::<PyDict>().call1((old.get_item(1)?,))?;
                data.set_item("stale", true)?;
                data.set_item("error", trim(e.value(py), 220)?)?;
                cache.set_item(&key, PyTuple::new(py, [&now, data.as_any()])?)?;
                Ok(data)
            }
            result => result,
        }
    })
}

// A successful exchange calendar response is required before interpreting a US closing print.
fn close_minute<'py>(service: &Obj<'py>, bridge: &Obj<'py>, day: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = service.py();
    locked(service, || {
        let cache = service.getattr("calendar_cache")?;
        if cache.contains(day)? {
            return cache.get_item(day);
        }
        let (ret, raw) = locked(bridge, || {
            bridge.call_method0("rate_limit")?;
            let args = PyDict::new(py);
            args.set_item("market", "US")?;
            args.set_item("start", day)?;
            args.set_item("end", day)?;
            let result = bridge.call_method0("ensure")?.call_method(
                "request_trading_days",
                (),
                Some(&args),
            )?;
            let pair = crate::market_data::pair(&result)?;
            bridge.setattr(
                "last_activity",
                py.import("app.capital_flow")?
                    .getattr("time")?
                    .call_method0("monotonic")?,
            )?;
            Ok(pair)
        })?;
        if ret.ne(0)? {
            return Err(PyValueError::new_err(format!(
                "交易日历读取失败：{}",
                trim(&raw, 180)?
            )));
        }
        let rows = if raw.hasattr("to_dict")? {
            raw.call_method1("to_dict", ("records",))?
        } else {
            raw
        };
        let rows = rows
            .downcast::<PyList>()
            .map_err(|_| PyValueError::new_err("交易日历返回格式无法识别"))?;
        for row in rows.iter() {
            if row
                .call_method1("get", ("time",))?
                .str()?
                .as_any()
                .eq(day)?
            {
                let kind = row.call_method1("get", ("trade_date_type",))?.str()?;
                let end: i32 = if kind.as_any().eq("WHOLE")? {
                    960
                } else if kind.as_any().eq("MORNING")? {
                    780
                } else {
                    break;
                };
                let end = end.into_pyobject(py)?.into_any();
                insert(&cache, day, &end)?;
                return Ok(end);
            }
        }
        Err(PyValueError::new_err(
            "无法确认该美股交易日的交易时段，暂不计算分类 VWAP",
        ))
    })
}

#[pyfunction]
pub fn capital_vwap<'py>(
    service: &Obj<'py>,
    symbol: &Obj<'py>,
    thresholds: &Bound<'py, PyTuple>,
    direction: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = service.py();
    let symbol = service.call_method1("validate_symbol", (symbol,))?;
    let code: String = symbol.extract()?;
    let limits = if thresholds.iter().all(|v| v.is_none()) {
        vwap_thresholds(&code, &py.None().into_bound(py))?
    } else {
        vwap_thresholds(&code, thresholds)?
    };
    if !direction.eq("all")? && !direction.eq("buy")? && !direction.eq("sell")? {
        return Err(PyValueError::new_err("成交方向须为 all、buy 或 sell"));
    }
    let bridge = service.getattr("bridge")?;
    let ticks = bridge
        .getattr("ticker_feed")?
        .call_method1("read_ticks", (&symbol,))?;
    let close = if code.starts_with("US.") && ticks.is_truthy()? {
        let mut day: Option<Obj<'py>> = None;
        for row in ticks.try_iter()? {
            let time = row?.get_item("time")?.str()?;
            let d = time.get_item(pyo3::types::PySlice::new(py, 0, 10, 1))?;
            if day
                .as_ref()
                .map(|old| d.gt(old))
                .transpose()?
                .unwrap_or(true)
            {
                day = Some(d);
            }
        }
        let day = day.ok_or_else(|| PyValueError::new_err("max() arg is an empty sequence"))?;
        close_minute(service, &bridge, &day)?
    } else {
        py.None().into_bound(py)
    };
    let result = service
        .getattr("store")?
        .call_method1("ingest", (&symbol, &ticks, limits, direction, close))?;
    let mut last: Option<(Obj<'py>, Obj<'py>)> = None;
    for row in ticks.try_iter()? {
        let row = row?;
        let time = row.get_item("time")?.str()?.into_any();
        let seq = py.get_type::<PyInt>().call1((row.get_item("sequence")?,))?;
        let key = PyTuple::new(py, [time, seq])?.into_any();
        if last
            .as_ref()
            .map(|(old, _)| key.gt(old))
            .transpose()?
            .unwrap_or(true)
        {
            last = Some((key, row));
        }
    }
    if let Some((_, row)) = last.filter(|(_, r)| !r.is_none()) {
        result.set_item("current_price", finite_number(&row.get_item("price")?)?)?;
        result.set_item("price_asof", row.get_item("time")?.str()?)?;
    } else {
        result.set_item("current_price", py.None())?;
        result.set_item("price_asof", py.None())?;
    }
    Ok(result)
}
