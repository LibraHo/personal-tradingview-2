//! Alpaca reference data. Keep Python's Unicode case folding, ISO parsing, UUID
//! normalization and slicing so search and calendar results accept the V1 inputs.
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySlice, PyString, PyTuple},
};

fn valid_code(code: &Bound<'_, PyAny>, pattern: &Bound<'_, PyAny>) -> PyResult<bool> {
    if let Ok(s) = code.downcast::<PyString>() {
        // An exchange ticker is ASCII; non-UTF8 Python strings cannot match.
        let Ok(s) = s.to_cow() else { return Ok(false) };
        let bytes = s.as_bytes();
        return Ok(!bytes.is_empty()
            && bytes.len() <= 12
            && bytes[0].is_ascii_uppercase()
            && bytes[1..]
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'.'));
    }
    Ok(pattern.call_method1("fullmatch", (code,))?.is_truthy()?)
}

#[pyfunction]
pub fn alpaca_ticker<'py>(
    symbol: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let parts = symbol.call_method1("partition", (".",))?;
    let code = parts.get_item(2)?;
    if !parts.get_item(0)?.eq("US")? || !valid_code(&code, pattern)? {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "Alpaca 仅提供美股行情，证券代码应为 US.AAPL 等格式",
        ));
    }
    Ok(code)
}

#[pyfunction]
pub fn alpaca_assets<'py>(
    rows: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = rows.py();
    let directory = PyDict::new(py);
    let prefix = PyString::new(py, "US.");
    for row in rows.try_iter()? {
        let row = row?;
        let code = row.get_item("symbol")?;
        if valid_code(&code, pattern)? && row.call_method1("get", ("name",))?.is_truthy()? {
            directory.set_item(prefix.as_any().add(code)?, row.get_item("name")?)?;
        }
    }
    Ok(directory)
}

#[pyfunction]
pub fn alpaca_names<'py>(
    directory: &Bound<'py, PyAny>,
    symbols: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(directory.py());
    for symbol in symbols.try_iter()? {
        let symbol = symbol?;
        if directory.contains(&symbol)? {
            result.set_item(&symbol, directory.get_item(&symbol)?)?;
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn alpaca_search<'py>(
    provider: &Bound<'py, PyAny>,
    query: &Bound<'py, PyAny>,
    limit: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    if !market.eq("US")? {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "Alpaca 证券目录仅覆盖美股",
        ));
    }
    let py = provider.py();
    let needle = query
        .call_method0("casefold")?
        .call_method1("removeprefix", ("us.",))?;
    let assets = provider.call_method0("_directory")?;
    let mut found = Vec::new();
    for entry in assets.call_method0("items")?.try_iter()? {
        let entry = entry?;
        let symbol = entry.get_item(0)?.extract::<String>()?;
        let name = entry.get_item(1)?;
        let suffix = symbol
            .char_indices()
            .nth(3)
            .map(|(pos, _)| &symbol[pos..])
            .unwrap_or("");
        let code = PyString::new(py, suffix).call_method0("casefold")?;
        if code.contains(&needle)? || name.call_method0("casefold")?.contains(&needle)? {
            let exact = code.eq(&needle)?;
            let prefix = code.call_method1("startswith", (&needle,))?.is_truthy()?;
            found.push(((!exact, !prefix, symbol), name));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let stop = py
        .import("builtins")?
        .getattr("slice")?
        .call1((py.None(), limit))?;
    let slice = stop.downcast::<PySlice>()?.indices(found.len() as isize)?;
    let rows = PyList::empty(py);
    for ((_, _, symbol), name) in found.into_iter().take(slice.stop as usize) {
        let item = PyDict::new(py);
        item.set_item("symbol", symbol)?;
        item.set_item("name", name)?;
        item.set_item("kind", "us_equity")?;
        rows.append(item)?;
    }
    let result = PyDict::new(py);
    result.set_item("results", rows)?;
    result.set_item("source", provider.getattr("source_id")?)?;
    result.set_item("stale", false)?;
    Ok(result)
}

#[pyfunction]
pub fn alpaca_watchlists<'py>(
    provider: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
    uuid: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = provider.py();
    let base = provider.getattr("reference_url")?;
    let lists = provider.call_method1("_get", (&base, "/v2/watchlists"))?;
    let prefix = PyString::new(py, "US.");
    let groups = PyList::empty(py);
    for item in lists.try_iter()? {
        let item = item?;
        let id = uuid.call1((item.get_item("id")?,))?.str()?;
        let path = format!("/v2/watchlists/{id}");
        let list = provider.call_method1("_get", (&base, path))?;
        let symbols = PyList::empty(py);
        for asset in list.get_item("assets")?.try_iter()? {
            let asset = asset?;
            if asset.get_item("class")?.eq("us_equity")? {
                let code = asset.get_item("symbol")?;
                if valid_code(&code, pattern)? {
                    symbols.append(prefix.as_any().add(code)?)?;
                }
            }
        }
        let group = PyDict::new(py);
        group.set_item("id", id)?;
        group.set_item("name", item.get_item("name")?)?;
        group.set_item("kind", "CUSTOM")?;
        group.set_item("symbols", symbols)?;
        groups.append(group)?;
    }
    Ok(groups)
}

#[pyfunction]
pub fn alpaca_calendar<'py>(
    rows: &Bound<'py, PyAny>,
    year: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = rows.py();
    let dt = py.import("datetime")?;
    let date = dt.getattr("date")?;
    let time = dt.getattr("time")?;
    let sessions = PyDict::new(py);
    for row in rows.try_iter()? {
        let row = row?;
        let day = date.call_method1("fromisoformat", (row.get_item("date")?,))?;
        let open = time.call_method1("fromisoformat", (row.get_item("open")?,))?;
        let close = time.call_method1("fromisoformat", (row.get_item("close")?,))?;
        sessions.set_item(day, (open, close))?;
    }
    if sessions.is_empty() {
        return Err(pyo3::exceptions::PyValueError::new_err(format!(
            "Alpaca 交易日历未覆盖 {year} 年"
        )));
    }
    Ok(sessions)
}

#[pyfunction]
pub fn alpaca_days<'py>(
    sessions: &Bound<'py, PyAny>,
    start: &Bound<'py, PyAny>,
    end: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = sessions.py();
    let wall = py.import("datetime")?.getattr("time")?;
    let open = wall.call1((9, 30))?;
    let regular = PyTuple::new(py, [open.clone(), wall.call1((16,))?])?;
    let short = PyTuple::new(py, [open, wall.call1((13,))?])?;
    let result = PyDict::new(py);
    for row in sessions.call_method0("items")?.try_iter()? {
        let row = row?;
        let day = row.get_item(0)?;
        let hours = row.get_item(1)?;
        if start.le(&day)? && day.le(end)? {
            let label = if hours.eq(&regular)? {
                "WHOLE"
            } else if hours.eq(&short)? {
                "MORNING"
            } else {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "Alpaca 交易日历 {day} 的时段无法映射至扫描器"
                )));
            };
            result.set_item(day.call_method0("isoformat")?, label)?;
        }
    }
    Ok(result)
}

#[pyfunction]
#[pyo3(signature=(provider,symbol,period,mode,days,end_date,adjustment,clock,zone,pattern))]
pub fn alpaca_history<'py>(
    provider: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    mode: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    end_date: &Bound<'py, PyAny>,
    adjustment: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    zone: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = provider.py();
    let code = alpaca_ticker(symbol, pattern)?.extract::<String>()?;
    // These two public selectors had dictionary/set membership semantics.
    adjustment.hash()?;
    let basis = if adjustment.eq("none")? {
        Some("none")
    } else if adjustment.eq("qfq")? {
        Some("qfq")
    } else {
        None
    };
    let error = || pyo3::exceptions::PyValueError::new_err("Alpaca 不支持此周期或价格复权口径");
    let basis = basis.ok_or_else(error)?;
    period.hash()?;
    let period = period
        .downcast::<PyString>()
        .ok()
        .and_then(|s| s.extract::<String>().ok())
        .ok_or_else(error)?;
    let minutes = match period.as_str() {
        "1m" => 1,
        "5m" => 5,
        "15m" => 15,
        "30m" | "60m" | "120m" | "240m" | "1d" | "1w" | "1mo" => 30,
        _ => return Err(error()),
    };
    let long = matches!(period.as_str(), "1d" | "1w" | "1mo");
    let mode = if mode.eq("regular")? {
        "regular"
    } else if !long && mode.eq("extended")? {
        "extended"
    } else if !long && mode.eq("all")? {
        "all"
    } else {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "日周月线使用常规时段，分钟线支持常规、延长和全时段",
        ));
    };
    if mode == "all" && !provider.getattr("overnight")?.is_truthy()? {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "Alpaca 全时段需要 BOATS 夜盘权限和 ALPACA_OVERNIGHT=true；可选择常规或延长时段",
        ));
    }
    let dt = py.import("datetime")?;
    let delta = dt.getattr("timedelta")?;
    let wall = dt.getattr("time")?;
    let now = clock.call_method1("now", (zone,))?;
    let day = if end_date.is_truthy()? {
        end_date.clone()
    } else {
        now.call_method0("date")?
    };
    let mut start_day = day.sub(delta.call1((days,))?)?;
    if period == "1w" {
        start_day = start_day.sub(delta.call1((start_day.call_method0("weekday")?,))?)?
    } else if period == "1mo" {
        let kw = PyDict::new(py);
        kw.set_item("day", 1)?;
        start_day = start_day.call_method("replace", (), Some(&kw))?
    }
    let start = clock.call_method1("combine", (&start_day, wall.getattr("min")?, zone))?;
    let close = clock.call_method1("combine", (day, wall.call1((23, 59, 59))?, zone))?;
    let end = if now.lt(&close)? { now } else { close };
    if end.lt(&start)? {
        return Ok(PyList::empty(py));
    }
    let until = end
        .call_method0("date")?
        .add(delta.call1((u8::from(mode == "all"),))?)?;
    let sessions = provider.call_method1("_sessions", (start_day, until))?;
    crate::alpaca::alpaca_aggregate(
        provider, &code, &period, mode, &start, &end, minutes, basis, &sessions, zone,
    )
}

#[pyfunction]
pub fn alpaca_quotes<'py>(
    provider: &Bound<'py, PyAny>,
    symbols: &Bound<'py, PyAny>,
    pattern: &Bound<'py, PyAny>,
    local_time: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyList>, bool)> {
    let py = provider.py();
    if !symbols.is_truthy()? {
        return Ok((PyList::empty(py), false));
    }
    let codes = PyDict::new(py);
    for symbol in symbols.try_iter()? {
        let symbol = symbol?;
        codes.set_item(alpaca_ticker(&symbol, pattern)?, symbol)?;
    }
    let params = PyDict::new(py);
    params.set_item(
        "symbols",
        PyString::new(py, ",").call_method1("join", (&codes,))?,
    )?;
    params.set_item("feed", provider.getattr("feed")?)?;
    let data = provider.call_method1(
        "_get",
        (
            provider.getattr("data_url")?,
            "/v2/stocks/snapshots",
            params,
        ),
    )?;
    Ok((
        crate::alpaca::alpaca_snapshots(&data, &codes, local_time)?,
        false,
    ))
}

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn alpaca_environment(paper: &str, night: &str) -> PyResult<(bool, bool)> {
    let paper = paper.to_ascii_lowercase();
    let night = night.to_ascii_lowercase();
    if !matches!(paper.as_str(), "paper" | "live") || !matches!(night.as_str(), "true" | "false") {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "ALPACA_ACCOUNT_ENV 须为 paper/live；ALPACA_OVERNIGHT 须为 true/false",
        ));
    }
    Ok((paper == "paper", night == "true"))
}

#[pyfunction]
pub fn alpaca_config(
    key: &Obj<'_>,
    secret: &Obj<'_>,
    feed: &Obj<'_>,
    overnight: &Obj<'_>,
    paper: &Obj<'_>,
) -> PyResult<(String, &'static str, &'static str)> {
    if !key.is_truthy()? || !secret.is_truthy()? {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "Alpaca 行情需要配置 APCA_API_KEY_ID 和 APCA_API_SECRET_KEY",
        ));
    }
    feed.hash()?;
    if !feed.eq("iex")? && !feed.eq("sip")? {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "ALPACA_DATA_FEED 须为 iex 或 sip",
        ));
    }
    let suffix = if overnight.is_truthy()? { "_boats" } else { "" };
    let reference = if paper.is_truthy()? {
        "https://paper-api.alpaca.markets"
    } else {
        "https://api.alpaca.markets"
    };
    Ok((
        format!("alpaca_{feed}{suffix}"),
        "https://data.alpaca.markets",
        reference,
    ))
}

fn reference<'py>(
    provider: &Obj<'py>,
    path: &str,
    params: &Bound<'py, PyDict>,
) -> PyResult<Obj<'py>> {
    provider.call_method1("_get", (provider.getattr("reference_url")?, path, params))
}

#[pyfunction]
pub fn alpaca_year<'py>(provider: &Obj<'py>, year: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let params = PyDict::new(provider.py());
    params.set_item("start", format!("{year}-01-01"))?;
    params.set_item("end", format!("{year}-12-31"))?;
    let rows = reference(provider, "/v2/calendar", &params)?;
    alpaca_calendar(&rows, year)
}

#[pyfunction]
pub fn alpaca_sessions<'py>(
    provider: &Obj<'py>,
    start: &Obj<'py>,
    end: &Obj<'py>,
    today: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let sessions = PyDict::new(provider.py());
    let first = start.getattr("year")?.extract::<i32>()?;
    let last = end.getattr("year")?.extract::<i32>()?;
    // A single New York date anchors all annual cache keys in the request.
    for year in first..=last {
        let rows = provider.call_method1("_calendar_year", (year, today))?;
        sessions.call_method1("update", (rows,))?;
    }
    Ok(sessions)
}

#[pyfunction]
pub fn alpaca_trading_days<'py>(
    provider: &Obj<'py>,
    symbol: &Obj<'py>,
    today: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let delta = provider.py().import("datetime")?.getattr("timedelta")?;
    let start = today.sub(delta.call1((100,))?)?;
    let end = today.add(delta.call1((40,))?)?;
    provider.call_method1("trading_days_between", (symbol, start, end))
}

#[pyfunction]
pub fn alpaca_directory<'py>(
    provider: &Obj<'py>,
    today: &Obj<'py>,
    pattern: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    crate::python_db::with_manager(&provider.getattr("_assets_lock")?, |_| {
        if provider.getattr("_assets_day")?.ne(today)? {
            let params = PyDict::new(provider.py());
            params.set_item("asset_class", "us_equity")?;
            params.set_item("status", "active")?;
            let rows = reference(provider, "/v2/assets", &params)?;
            // Leave the cache untouched on upstream or decoding errors.
            let directory = alpaca_assets(&rows, pattern)?;
            provider.setattr("_assets", directory)?;
            provider.setattr("_assets_day", today)?;
        }
        provider.getattr("_assets")
    })
}
