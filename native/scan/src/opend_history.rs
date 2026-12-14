use chrono::{Datelike, NaiveDateTime, Timelike};
use nas_market_opend::{history, snapshot::Security};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(market,code,adjustment,period,start,end,count,fields,next,extended,session,firm))]
pub fn opend_history_request<'py>(
    py: Python<'py>,
    market: i32,
    code: String,
    adjustment: i32,
    period: i32,
    start: String,
    end: String,
    count: i32,
    fields: i64,
    next: Option<Vec<u8>>,
    extended: bool,
    session: i32,
    firm: Option<i32>,
) -> Bound<'py, PyBytes> {
    let query = history::Query::new(
        Security { market, code },
        adjustment,
        period,
        start,
        end,
        count,
        fields,
        next,
        extended,
        session,
        firm,
    );
    PyBytes::new(py, &history::request(query))
}

#[pyclass(frozen)]
pub(super) struct HistoryPage(history::Page);

#[pymethods]
impl HistoryPage {
    fn __len__(&self) -> usize {
        self.0.rows.len()
    }
    #[getter]
    fn next_key<'py>(&self, py: Python<'py>) -> Option<Bound<'py, PyBytes>> {
        self.0.next.as_ref().map(|key| PyBytes::new(py, key))
    }
    fn bars<'py>(
        &self,
        py: Python<'py>,
        us: bool,
        parse: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let bars = PyList::empty(py);
        for bar in &self.0.rows {
            let row = normalized_bar(
                py,
                us,
                parse,
                &bar.time,
                bar.prices,
                bar.volume,
                bar.turnover,
            )?;
            bars.append(row)?;
        }
        Ok(bars)
    }
}

fn local_stamp(text: &str, us: bool, parse: &Bound<'_, PyAny>) -> PyResult<i64> {
    let zone = if us {
        chrono_tz::America::New_York
    } else {
        chrono_tz::Asia::Shanghai
    };
    // Keep strptime's error diagnostics and accepted alternative spellings
    // on the exceptional path. The common OpenD timestamp has fixed width.
    let canonical = text.len() == 19
        && text.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ',
            13 | 16 => c == b':',
            _ => c.is_ascii_digit(),
        });
    let stamp = if canonical {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
            .ok()
            .filter(|d| d.year() > 0 && d.nanosecond() == 0)
            .and_then(|d| crate::calendar::wall_timestamp(zone, d))
    } else {
        None
    };
    match stamp {
        Some(v) => Ok(v),
        None => parse.call1((text, us))?.extract(),
    }
}

pub(crate) fn normalized_bar<'py>(
    py: Python<'py>,
    us: bool,
    parse: &Bound<'py, PyAny>,
    text: &str,
    prices: [f64; 4],
    volume: Option<f64>,
    turnover: Option<f64>,
) -> PyResult<Bound<'py, PyDict>> {
    let stamp = local_stamp(text, us, parse)?;
    if !prices.iter().all(|p| p.is_finite()) {
        return Err(PyValueError::new_err("行情源返回了无效 OHLC 价格"));
    }
    if !(1..10_000_000_000i64).contains(&stamp) {
        return Err(PyValueError::new_err("K 线时间须为 UTC Unix 秒"));
    }
    let row = PyDict::new(py);
    for (field, v) in ["open", "high", "low", "close"].into_iter().zip(prices) {
        row.set_item(field, v)?;
    }
    row.set_item("time", stamp)?;
    row.set_item("fields", PyDict::new(py))?;
    for (k, v) in [("volume", volume), ("turnover", turnover)] {
        row.set_item(k, v.filter(|n| n.is_finite() && *n >= 0.))?;
    }
    Ok(row)
}

#[pyfunction]
pub fn opend_history_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Py<HistoryPage>>)> {
    match history::decode(data).map_err(|e| PyValueError::new_err(e.to_string()))? {
        Ok(page) => Ok((0, String::new(), Some(Py::new(py, HistoryPage(page))?))),
        Err(msg) => Ok((-1, msg, None)),
    }
}

/// A replaced SDK context may return DataFrames with extra vendor fields (including
/// non-string scalars). Preserve those records through the same bar normalizer.
#[pyfunction]
pub fn opend_frame_bars<'py>(
    frame: &Bound<'py, PyAny>,
    symbol: &str,
    parse: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = frame.py();
    let result = PyList::empty(py);
    let none = py.None().into_bound(py);
    for record in frame.call_method1("to_dict", ("records",))?.try_iter()? {
        let record = record?;
        let stamp = local_stamp(
            &record.get_item("time_key")?.str()?.to_string(),
            symbol.starts_with("US."),
            parse,
        )?;
        let bar = PyDict::new(py);
        bar.call_method1("update", (&record,))?;
        bar.set_item("time", stamp)?;
        result.append(crate::market_data::normalize_bar(
            py, &bar, &none, &none, None,
        )?)?;
    }
    Ok(result)
}

/// The SDK processor deals with one packet at a time. Wait for the complete
/// logical page before parsing local dates, as the SDK propagates packet errors first.
#[pyfunction]
pub fn opend_history_pages<'py>(
    ctx: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    kwargs: &Bound<'py, PyDict>,
    max_count: &Bound<'py, PyAny>,
    initial: &Bound<'py, PyAny>,
    parse: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    use pyo3::IntoPyObjectExt;
    let py = ctx.py();
    let mut remaining = max_count.clone();
    let mut next = py.None().into_bound(py);
    let mut cursor = initial.clone();
    let pages = PyList::empty(py);
    loop {
        let message = kwargs.copy()?;
        let limit = if remaining.lt(1000)? {
            remaining.clone()
        } else {
            1000.into_bound_py_any(py)?
        };
        message.set_item("max_num", limit)?;
        message.set_item("conn_id", ctx.call_method0("get_sync_conn_id")?)?;
        message.set_item("next_req_key", &cursor)?;
        message.set_item("security_firm", ctx.call_method0("get_security_firm")?)?;
        let reply = query.call((), Some(&message))?;
        let status = reply.get_item(0)?;
        if status.is_truthy()? {
            return Ok((status, reply.get_item(1)?, next));
        }
        let page = reply.get_item(2)?;
        pages.append(&page)?;
        remaining = remaining.sub(page.len()?)?;
        next = page.getattr("next_key")?;
        if remaining.le(0)? || next.is_none() {
            break;
        }
        cursor = next.clone();
    }
    let bars = PyList::empty(py);
    let us = kwargs
        .as_any()
        .get_item("code")?
        .call_method1("startswith", ("US.",))?;
    for page in pages {
        bars.call_method1("extend", (page.call_method1("bars", (&us, parse))?,))?;
    }
    Ok((0.into_bound_py_any(py)?, bars.into_any(), next))
}

#[pyfunction]
pub fn opend_fetch_bars<'py>(
    module: &Bound<'py, PyAny>,
    bridge: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    end_date: &Bound<'py, PyAny>,
    adjustment: &Bound<'py, PyAny>,
    sdk: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = module.py();
    let symbol = key.get_item(0)?;
    let period = key.get_item(1)?;
    let ctx = bridge.call_method0("ensure")?;
    let us = symbol.call_method1("startswith", ("US.",))?.is_truthy()?;
    let end = if end_date.is_truthy()? {
        end_date.clone()
    } else {
        let zone = module.getattr(if us { "ET" } else { "CN_TZ" })?;
        module
            .getattr("datetime")?
            .call_method1("now", (zone,))?
            .call_method0("date")?
    };
    let interval = PyDict::new(py);
    interval.set_item("days", days)?;
    let start = end.sub(module.getattr("timedelta")?.call((), Some(&interval))?)?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("code", &symbol)?;
    kwargs.set_item("start", start.str()?)?;
    kwargs.set_item("end", end.str()?)?;
    let security = symbol.extract::<String>()?;
    let span = period.extract::<String>()?;
    let kind = crate::opend_streams::opend_kline(&security, &span)?;
    kwargs.set_item("ktype", sdk.getattr("KLType")?.getattr(kind)?)?;
    let basis = adjustment
        .call_method0("upper")?
        .downcast_into::<pyo3::types::PyString>()?;
    kwargs.set_item("autype", sdk.getattr("AuType")?.getattr(basis)?)?;
    kwargs.set_item("max_count", 1000)?;
    kwargs.set_item("session", crate::opend_streams::session(sdk, key)?)?;
    let history = module.getattr("opend_history")?;
    let native = history.call_method1("supported", (&ctx,))?.is_truthy()?;
    let mut cursor = py.None().into_bound(py);
    let mut bars = PyList::empty(py).into_any();
    // One retry budget for this entire read, never for orders or permissions.
    // Stay on the last committed page boundary and pass through rate_limit again.
    let mut retried = false;
    loop {
        bridge.call_method0("rate_limit")?;
        kwargs.set_item("page_req_key", &cursor)?;
        let reply = if native {
            history.getattr("read")?.call((&ctx,), Some(&kwargs))?
        } else {
            ctx.getattr("request_history_kline")?
                .call((), Some(&kwargs))?
        };
        let rows = reply.get_item(1)?;
        if reply.get_item(0)?.ne(sdk.getattr("RET_OK")?)? {
            if rows.extract::<String>().is_ok_and(|s| s.trim() == "PacketErr.Timeout") {
                if !retried {
                    retried = true;
                    continue;
                }
                return Err(pyo3::exceptions::PyRuntimeError::new_err(
                    "OpenD 历史 K 线请求超时，重试后仍未返回。请稍后刷新。"
                ));
            }
            bridge.call_method1("raise_quote_error", (&symbol, &rows))?;
        }
        let rows = if native {
            rows
        } else {
            module.call_method1("frame_to_bars", (rows, &symbol))?
        };
        bars.call_method1("extend", (rows,))?;
        cursor = reply.get_item(2)?;
        if cursor.is_none() {
            break;
        }
    }
    if nas_market_opend::kline::hourly_source(&security, &span) {
        if bridge.getattr("sinks")?.contains(key)? && end_date.is_none() && adjustment.eq("qfq")? {
            bridge.call_method1("remember_hours", (key, &bars))?;
        }
        bars =
            crate::hour_bars::market_hour_bars(py, &bars, &period, &bridge.getattr("bar_label")?)?
                .into_any();
    }
    bridge.setattr(
        "last_activity",
        module.getattr("time")?.call_method0("monotonic")?,
    )?;
    Ok(bars)
}
