//! Industry daily archive and Eastmoney flow business rules. Provider calls and
//! SQLite connection factories stay with the host so routing and transaction
//! ownership are unchanged (including in-memory and legacy SQLite databases).
use crate::{
    market_v2::{daily_returns, flow_merge, flow_totals, relative_flow},
    python_db::{with_connection, with_manager},
    radar::radar_rest,
};
use pyo3::{
    exceptions::{PyKeyError, PyOSError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySet, PyString},
};

type Obj<'py> = Bound<'py, PyAny>;
const DDL: &str = "CREATE TABLE IF NOT EXISTS industry_daily(\n market TEXT, day TEXT, source TEXT, captured INTEGER, payload TEXT,\n PRIMARY KEY(market,day))";
const BAR_DDL: &str = "CREATE TABLE IF NOT EXISTS industry_bars_daily(\n market TEXT, day TEXT, source TEXT, captured INTEGER, payload TEXT,\n PRIMARY KEY(market,day))";
const FLOW_DDL: &str =
    "CREATE TABLE IF NOT EXISTS radar_flow_history(source TEXT PRIMARY KEY, payload TEXT NOT NULL)";

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($name:ident),*)=>{$(module.add_function(wrap_pyfunction!($name,module)?)?;)*}}
    add!(
        industry_snapshot,
        industry_collect,
        industry_archive_bars,
        industry_history,
        industry_report,
        industry_flow_rows,
        industry_world_quotes,
        industry_flow_today,
        industry_load_flows,
        industry_flow_report,
        industry_refresh_saved,
        industry_flow_checkpoint,
        industry_save_flows,
        industry_eastmoney,
        industry_world_age
    );
    module.add_class::<IndustrySchedule>()?;
    module.add("INDUSTRY_DDL", DDL)?;
    module.add("INDUSTRY_BAR_DDL", BAR_DDL)?;
    module.add("INDUSTRY_FLOW_DDL", FLOW_DDL)?;
    let markets = PyDict::new(module.py());
    for market in ["CN", "US"] {
        markets.set_item(market, market_info(market)?)?;
    }
    module.add("INDUSTRY_MARKETS", markets)?;
    Ok(())
}

fn invalid(message: &str) -> PyErr {
    PyValueError::new_err(message.to_owned())
}
fn market_info(market: &str) -> PyResult<(&'static str, &'static str, &'static str)> {
    match market {
        "CN" => Ok(("Asia/Shanghai", "SH.600000", "15:15")),
        "US" => Ok(("America/New_York", "US.AAPL", "16:15")),
        _ => Err(invalid("未知市场")),
    }
}
fn get<'py>(obj: &Obj<'py>, key: &str) -> PyResult<Obj<'py>> {
    // Exact provider/JSON dictionaries use a direct C-API lookup; custom
    // adapter objects keep their original `get` method behavior.
    if let Ok(dict) = obj.downcast_exact::<PyDict>() {
        Ok(dict
            .get_item(key)?
            .unwrap_or_else(|| obj.py().None().into_bound(obj.py())))
    } else {
        obj.call_method1("get", (key,))
    }
}
fn number(obj: &Obj<'_>) -> PyResult<Option<f64>> {
    if obj.is_instance_of::<PyInt>() || obj.is_instance_of::<PyFloat>() {
        Ok(Some(obj.extract()?))
    } else {
        Ok(None)
    }
}
fn integer(obj: &Obj<'_>) -> PyResult<i64> {
    obj.py().get_type::<PyInt>().call1((obj,))?.extract()
}
fn clock(host: &Obj<'_>) -> PyResult<f64> {
    host.getattr("time")?.call_method0("time")?.extract()
}
fn timestamp(now: &Obj<'_>) -> PyResult<f64> {
    now.call_method0("timestamp")?.extract()
}
fn day(now: &Obj<'_>) -> PyResult<String> {
    now.call_method0("date")?
        .call_method0("isoformat")?
        .extract()
}
fn hour(now: &Obj<'_>) -> PyResult<String> {
    now.call_method1("strftime", ("%H:%M",))?.extract()
}
fn json_load<'py>(raw: &Obj<'py>) -> PyResult<Obj<'py>> {
    raw.py().import("json")?.call_method1("loads", (raw,))
}
fn json_dump(obj: &Obj<'_>, unicode: bool, allow_nan: bool) -> PyResult<String> {
    let py = obj.py();
    let opts = PyDict::new(py);
    opts.set_item("ensure_ascii", !unicode)?;
    opts.set_item("allow_nan", allow_nan)?;
    py.import("json")?
        .call_method("dumps", (obj,), Some(&opts))?
        .extract()
}
fn py_false_default<'py>(raw: Obj<'py>, default: Obj<'py>) -> PyResult<Obj<'py>> {
    if raw.is_truthy()? {
        Ok(raw)
    } else {
        Ok(default)
    }
}
fn none_or_number(o: &Obj<'_>) -> PyResult<Option<f64>> {
    if o.is_none() {
        Ok(None)
    } else {
        Ok(Some(o.extract()?))
    }
}
fn timezones<'py>(py: Python<'py>, zone: &str) -> PyResult<Obj<'py>> {
    py.import("zoneinfo")?.getattr("ZoneInfo")?.call1((zone,))
}
fn datetime_now<'py>(py: Python<'py>, zone: &str) -> PyResult<Obj<'py>> {
    py.import("datetime")?
        .getattr("datetime")?
        .call_method1("now", (timezones(py, zone)?,))
}
fn row<'py>(
    py: Python<'py>,
    symbol: &Obj<'py>,
    name: &Obj<'py>,
    value: &Obj<'py>,
    rise: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("symbol", symbol)?;
    result.set_item("name", name)?;
    result.set_item("turnover", value)?;
    result.set_item("rise", rise)?;
    Ok(result)
}
fn shares(rows: &Bound<'_, PyDict>) -> PyResult<bool> {
    let mut values = Vec::with_capacity(rows.len());
    for (_, r) in rows.iter() {
        values.push(none_or_number(&r.get_item("turnover")?)?);
    }
    let (sum, _) = flow_totals(values.clone());
    if sum == 0. {
        return Ok(false);
    }
    for ((_, r), value) in rows.iter().zip(values) {
        r.set_item("share", value.map(|n| n / sum))?;
    }
    Ok(true)
}

#[pyfunction]
fn industry_snapshot<'py>(
    radar: &Obj<'py>,
    market: &str,
    now: &Obj<'py>,
) -> PyResult<(Obj<'py>, Bound<'py, PyDict>)> {
    let py = radar.py();
    let mut page = PyString::new(py, "").into_any();
    let mut source: Option<Obj<'py>> = None;
    let mut total: Option<Obj<'py>> = None;
    let seen = PySet::empty(py)?;
    let rows = PyDict::new(py);
    while seen.len() < 50 && !seen.contains(&page)? {
        seen.add(&page)?;
        let data = radar.call_method1("heatmap", (market, "industry", &page))?;
        let updated = get(&data, "updated")?;
        let stamp = timestamp(now)?;
        let mut outdated = !updated.is_none() && (stamp - updated.extract::<f64>()?).abs() > 600.;
        if outdated && get(&data, "provider")?.eq("opend")? {
            outdated = !radar_rest(stamp, updated.extract()?, market == "US", None);
        }
        if get(&data, "stale")?.is_truthy()? || outdated {
            return Err(invalid("行业数据过期"));
        }
        let provider = get(&data, "provider")?;
        let provider = if provider.is_truthy()? {
            provider
        } else {
            py_false_default(
                get(&data, "source")?,
                PyString::new(py, "unknown").into_any(),
            )?
        };
        if let Some(previous) = source.as_ref() {
            if !previous.eq(&provider)? {
                return Err(invalid("行业数据源发生变化"));
            }
        }
        source = Some(provider);
        let count = get(&data, "total")?;
        if count.is_truthy()? {
            let n = py.get_type::<PyInt>().call1((count,))?;
            if let Some(old) = total.as_ref() {
                if !old.eq(&n)? {
                    return Err(invalid("分页期间行业总数改变"));
                }
            }
            total = Some(n);
        }
        for record in data.get_item("rows")?.try_iter()? {
            let r = record?;
            let symbol = get(&r, "symbol")?;
            if !symbol.is_truthy()? || rows.contains(&symbol)? {
                return Err(invalid("行业代码缺失或重复"));
            }
            let amount = get(&r, "turnover")?;
            let valid = number(&amount)?.is_some_and(|v| v.is_finite() && v >= 0.);
            let name = py_false_default(get(&r, "name")?, symbol.clone())?;
            let result = row(
                py,
                &symbol,
                &name,
                &if valid {
                    amount
                } else {
                    py.None().into_bound(py)
                },
                &get(&r, "change")?,
            )?;
            rows.set_item(symbol, result)?;
        }
        let next = get(&data, "next_page")?;
        if !next.is_truthy()? {
            if let Some(n) = total.as_ref() {
                if n.is_truthy()? && !n.eq(rows.len())? {
                    return Err(invalid("行业分页不完整"));
                }
            }
            if !shares(&rows)? {
                return Err(invalid("无有效行业成交额"));
            }
            return Ok((source.expect("at least one page"), rows));
        }
        page = next;
    }
    Err(invalid("行业分页异常"))
}

#[pyfunction]
fn industry_collect(service: &Obj<'_>, market: &str, now: &Obj<'_>) -> PyResult<bool> {
    let (_, symbol, at) = market_info(market)?;
    let today = day(now)?;
    if hour(now)?.as_str() < at {
        return Ok(false);
    }
    let db = service.getattr("db")?;
    let found = with_connection(&db, |conn| {
        conn.call_method1("execute", (DDL,))?;
        conn.call_method1(
            "execute",
            (
                "SELECT 1 FROM industry_daily WHERE market=? AND day=?",
                (market, &today),
            ),
        )?
        .call_method0("fetchone")?
        .is_truthy()
    })?;
    if found {
        return Ok(true);
    }
    let days = service
        .getattr("calendar")?
        .call_method1("days", (symbol,))?;
    if !days.is_truthy()? {
        return Err(invalid("交易日历为空"));
    }
    if !days.contains(&today)? {
        return Ok(true);
    }
    let (source, rows) = industry_snapshot(&service.getattr("radar")?, market, now)?;
    with_connection(&db, |conn| {
        conn.call_method1(
            "execute",
            (
                "INSERT OR IGNORE INTO industry_daily VALUES(?,?,?,?,?)",
                (
                    market,
                    &today,
                    source,
                    timestamp(now)? as i64,
                    json_dump(rows.as_any(), true, true)?,
                ),
            ),
        )?;
        Ok(())
    })?;
    Ok(true)
}

#[pyfunction]
fn industry_archive_bars(factory: &Obj<'_>, clock_fn: &Obj<'_>) -> PyResult<()> {
    let py = factory.py();
    with_connection(factory, |db| {
        db.call_method1("execute", (DDL,))?;
        db.call_method1("execute", (BAR_DDL,))?;
        let seed=db.call_method1("execute",("SELECT day,payload FROM industry_daily WHERE market='CN' AND source='opend' ORDER BY day DESC LIMIT 1",))?.call_method0("fetchone")?;
        if !seed.is_truthy()?
            || !db
                .call_method1(
                    "execute",
                    ("SELECT 1 FROM sqlite_master WHERE name='bars'",),
                )?
                .call_method0("fetchone")?
                .is_truthy()?
        {
            return Ok(());
        }
        let date: String = seed.get_item(0)?.extract()?;
        let universe = json_load(&seed.get_item(1)?)?.downcast_into::<PyDict>()?;
        let grouped = PyDict::new(py);
        let scope = format!("opend/qfq/{date}");
        for (symbol, member) in universe.iter() {
            let records=db.call_method1("execute",("SELECT date(time,'unixepoch','+8 hours'), turnover,close FROM bars WHERE scope=? AND symbol=? AND period='1d' AND mode='regular' AND origin='opend' ORDER BY time DESC LIMIT 35",(&scope,&symbol)))?.call_method0("fetchall")?;
            let records: Vec<_> = records.try_iter()?.collect::<PyResult<_>>()?;
            let close = records
                .iter()
                .map(|r| none_or_number(&r.get_item(2)?))
                .collect::<PyResult<Vec<_>>>()?;
            for (record, rise) in records.into_iter().zip(daily_returns(close)) {
                let key = record.get_item(0)?;
                let amount = record.get_item(1)?;
                if !key.is_truthy()?
                    || key.extract::<String>()? > date
                    || !none_or_number(&amount)?.is_some_and(|n| n.is_finite() && n >= 0.)
                {
                    continue;
                }
                let r = grouped.call_method1("setdefault", (&key, PyDict::new(py)))?;
                let rise = rise.into_pyobject(py)?.into_any();
                r.set_item(
                    &symbol,
                    row(py, &symbol, &member.get_item("name")?, &amount, &rise)?,
                )?;
            }
        }
        for (key, value) in grouped.iter() {
            let rows = value.downcast_into::<PyDict>()?;
            if rows.len() != universe.len() || !shares(&rows)? {
                continue;
            }
            let existing = db
                .call_method1(
                    "execute",
                    (
                        "SELECT payload FROM industry_bars_daily WHERE market='CN' AND day=?",
                        (&key,),
                    ),
                )?
                .call_method0("fetchone")?;
            if existing.is_truthy()? {
                let old = json_load(&existing.get_item(0)?)?.downcast_into::<PyDict>()?;
                let mut changed = false;
                for (code, record) in old.iter() {
                    if get(&record, "rise")?.is_none() {
                        if let Some(new) = rows.get_item(code)? {
                            let rise = get(&new, "rise")?;
                            if !rise.is_none() {
                                record.set_item("rise", rise)?;
                                changed = true;
                            }
                        }
                    }
                }
                if changed {
                    db.call_method1(
                        "execute",
                        (
                            "UPDATE industry_bars_daily SET payload=? WHERE market='CN' AND day=?",
                            (json_dump(old.as_any(), true, true)?, &key),
                        ),
                    )?;
                }
                continue;
            }
            db.call_method1(
                "execute",
                (
                    "INSERT OR IGNORE INTO industry_bars_daily VALUES(?,?,?,?,?)",
                    (
                        "CN",
                        key,
                        "OpenD 行业日线",
                        clock_fn.call0()?.extract::<f64>()? as i64,
                        json_dump(rows.as_any(), true, true)?,
                    ),
                ),
            )?;
        }
        Ok(())
    })
}

#[pyfunction(signature=(connect_db,market,daily=false))]
fn industry_history<'py>(
    connect_db: &Obj<'py>,
    market: &str,
    daily: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let factory = connect_db;
    let py = factory.py();
    let (_, _, at) = market_info(market)?;
    let table = if daily {
        "industry_bars_daily"
    } else {
        "industry_daily"
    };
    let records = with_connection(factory, |db| {
        db.call_method1("execute", (if daily { BAR_DDL } else { DDL },))?;
        db.call_method1("execute",(format!("SELECT day,source,captured,payload FROM {table} WHERE market=? ORDER BY day DESC LIMIT 35"),(market,)))?.call_method0("fetchall")
    })?;
    let mut series = Vec::new();
    for record in records.try_iter()? {
        let r = record?;
        series.push((
            r.get_item(0)?,
            r.get_item(1)?,
            r.get_item(2)?,
            json_load(&r.get_item(3)?)?.downcast_into::<PyDict>()?,
        ));
    }
    let days = PyList::empty(py);
    for (i, (date, src, stamp, rows)) in series.iter().take(30).enumerate() {
        for (key, r) in rows.iter() {
            let mut values = Vec::new();
            for (_, provider, _, past) in series.iter().skip(i + 1).take(5) {
                values.push(if provider.eq(src)? {
                    match past.get_item(&key)? {
                        Some(item) => none_or_number(&get(&item, "turnover")?)?,
                        None => None,
                    }
                } else {
                    None
                });
            }
            let amount = none_or_number(&r.get_item("turnover")?)?;
            let (change, relative) = relative_flow(values, amount);
            r.set_item("change", change)?;
            r.set_item("relative", relative)?;
        }
        let entry = PyDict::new(py);
        entry.set_item("day", date)?;
        entry.set_item("source", src)?;
        entry.set_item("captured", stamp)?;
        entry.set_item("rows", rows.values())?;
        days.append(entry)?;
    }
    let out = PyDict::new(py);
    out.set_item("market", market)?;
    out.set_item("time", at)?;
    out.set_item("days", days)?;
    Ok(out)
}

#[pyfunction(signature=(radar,connect_db,market,page="",now=None))]
fn industry_report<'py>(
    radar: &Obj<'py>,
    connect_db: &Obj<'py>,
    market: &str,
    page: &str,
    now: Option<&Obj<'py>>,
) -> PyResult<Bound<'py, PyDict>> {
    let factory = connect_db;
    let py = radar.py();
    let (zone, symbol, at) = market_info(market)?;
    if page.is_empty() {
        return industry_history(factory, market, false);
    }
    if page == "bars" && market == "CN" {
        return industry_history(factory, market, true);
    }
    let now = match now {
        Some(n) => n.clone(),
        None => datetime_now(py, zone)?,
    };
    let today = day(&now)?;
    let time = hour(&now)?;
    let out = PyDict::new(py);
    out.set_item("market", market)?;
    match page {
        "schedule" => {
            let mut days = Vec::new();
            for d in radar.call_method1("trading_days", (symbol,))?.try_iter()? {
                let d: String = d?.extract()?;
                if d > today || (d == today && time.as_str() < at) {
                    days.push(d);
                }
            }
            days.sort();
            days.truncate(5);
            out.set_item("upcoming", days)?;
            out.set_item("time", at)?;
        }
        "latest" => {
            let (source, rows) = industry_snapshot(radar, market, &now)?;
            let mut latest: Option<String> = None;
            for d in radar.call_method1("trading_days", (symbol,))?.try_iter()? {
                let d: String = d?.extract()?;
                if (d < today || (d == today && time.as_str() >= "09:30"))
                    && latest.as_ref().is_none_or(|v| d > *v)
                {
                    latest = Some(d);
                }
            }
            out.set_item("day", latest)?;
            out.set_item("source", source)?;
            out.set_item("captured", timestamp(&now)? as i64)?;
            out.set_item("rows", rows.values())?;
        }
        _ => return Err(invalid("未知统计类型")),
    }
    Ok(out)
}

const WORLD_CODES: [&str; 11] = [
    "HSI", "HSCEI", "N225", "KS11", "SENSEX", "FTSE", "GDAXI", "FCHI", "DJIA", "SPX", "NDX",
];
fn entries<'py>(response: &Obj<'py>) -> PyResult<Obj<'py>> {
    let diff = response.get_item("diff")?;
    if diff.is_instance_of::<PyDict>() {
        diff.call_method0("values")
    } else {
        Ok(diff)
    }
}
fn fetch<'py>(host: &Obj<'py>, path: &str) -> PyResult<Obj<'py>> {
    host.call_method1("_eastmoney", (path,))
}
fn sleep(host: &Obj<'_>, seconds: u32) -> PyResult<()> {
    host.getattr("time")?.call_method1("sleep", (seconds,))?;
    Ok(())
}
fn warn(host: &Obj<'_>, message: &str, error: Option<&PyErr>) -> PyResult<()> {
    // Keep diagnostics at the original module logger. A caught exception can
    // be supplied directly (Python logging accepts an exception tuple).
    let py = host.py();
    let logger = host
        .getattr("logging")?
        .call_method1("getLogger", (host.getattr("__name__")?,))?;
    let opts = PyDict::new(py);
    if let Some(e) = error {
        opts.set_item("exc_info", (e.get_type(py), e.value(py), e.traceback(py)))?;
    }
    logger.call_method("warning", (message,), Some(&opts))?;
    Ok(())
}

#[pyfunction]
fn industry_eastmoney<'py>(host: &Obj<'py>, path: &str) -> PyResult<Obj<'py>> {
    sleep(host, 0)?;
    match host.call_method1("_eastmoney_fetch", (path,)) {
        Err(e) if e.is_instance_of::<PyOSError>(host.py()) => {
            sleep(host, 6)?;
            host.call_method1("_eastmoney_fetch", (path,))
        }
        other => other,
    }
}

#[pyfunction]
fn industry_world_age(now: &Obj<'_>) -> PyResult<i64> {
    let weekday: i64 = now.call_method0("weekday")?.extract()?;
    if weekday < 5 {
        return Ok(120);
    }
    let h: i64 = now.getattr("hour")?.extract()?;
    let m: i64 = now.getattr("minute")?.extract()?;
    Ok(120.max((weekday - 4) * 86400 + (h - 16) * 3600 + m * 60))
}

#[pyfunction]
fn industry_world_quotes<'py>(host: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = host.py();
    let codes = WORLD_CODES;
    let path = format!(
        "push2.eastmoney.com/api/qt/ulist.np/get?secids={}&fields=f12,f14,f2,f3,f124&fltt=2",
        codes
            .iter()
            .map(|c| format!("100.{c}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let rows = PyList::empty(py);
    for record in entries(&fetch(host, &path)?)?.try_iter()? {
        let r = record?;
        let code = get(&r, "f12")?;
        let Ok(symbol) = code.extract::<String>() else {
            continue;
        };
        if !codes.contains(&symbol.as_str()) || number(&get(&r, "f2")?)?.is_none() {
            continue;
        }
        let item = PyDict::new(py);
        item.set_item("symbol", r.get_item("f12")?)?;
        item.set_item("name", r.get_item("f14")?)?;
        item.set_item("price", r.get_item("f2")?)?;
        let ch = get(&r, "f3")?;
        item.set_item(
            "change_percent",
            if number(&ch)?.is_some() {
                ch
            } else {
                py.None().into_bound(py)
            },
        )?;
        item.set_item("timestamp", get(&r, "f124")?)?;
        item.set_item("provider", "东方财富")?;
        rows.append(item)?;
    }
    if rows.is_empty() {
        return Err(invalid("全球指数暂无报价"));
    }
    let out = PyDict::new(py);
    out.set_item("quotes", rows)?;
    out.set_item("source", "eastmoney")?;
    Ok(out)
}

#[pyfunction]
fn industry_flow_rows<'py>(code: &str, data: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = data.py();
    if !data.get_item("code")?.eq(code)? {
        return Err(invalid("板块代码不一致"));
    }
    let result = PyDict::new(py);
    let lines = data.get_item("klines")?;
    let date = py.import("datetime")?.getattr("date")?;
    for line in lines.try_iter()?.skip(lines.len()?.saturating_sub(20)) {
        let line: String = line?.extract()?;
        let mut parts = line.split(',');
        let (Some(day), Some(value)) = (parts.next(), parts.next()) else {
            return Err(invalid(
                "not enough values to unpack (expected at least 2, got 1)",
            ));
        };
        if value == "-" || value.is_empty() {
            continue;
        }
        // Use the same accepted ISO date/number forms as the original Python
        // persisted archive, including compact ISO dates and finite-only values.
        let amount: f64 = py.get_type::<PyFloat>().call1((value,))?.extract()?;
        if amount.is_finite() {
            result.set_item(
                date.call_method1("fromisoformat", (day,))?
                    .call_method0("isoformat")?,
                amount,
            )?;
        }
    }
    Ok(result)
}

fn state<'py>(host: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    host.getattr("_flow_state")?
        .downcast_into::<PyDict>()
        .map_err(Into::into)
}
fn field<'py>(state: &Bound<'py, PyDict>, key: &str) -> PyResult<Obj<'py>> {
    state
        .get_item(key)?
        .ok_or_else(|| PyKeyError::new_err(key.to_owned()))
}
fn locked<'py, T>(host: &Obj<'py>, operation: impl FnOnce() -> PyResult<T>) -> PyResult<T> {
    with_manager(&host.getattr("_flow_lock")?, |_| operation())
}
fn update(state: &Bound<'_, PyDict>, fields: &[(&str, i64)]) -> PyResult<()> {
    for (k, v) in fields {
        state.set_item(k, v)?;
    }
    Ok(())
}
fn add_point<'py>(
    by_day: &Bound<'py, PyDict>,
    day: &Obj<'py>,
    code: &Obj<'py>,
    name: &Obj<'py>,
    amount: &Obj<'py>,
) -> PyResult<()> {
    let py = by_day.py();
    let item = PyDict::new(py);
    item.set_item("symbol", code)?;
    item.set_item("name", name)?;
    item.set_item("flow", amount)?;
    by_day
        .call_method1("setdefault", (day, PyList::empty(py)))?
        .call_method1("append", (item,))?;
    Ok(())
}

#[pyfunction]
fn industry_save_flows(host: &Obj<'_>, factory: &Obj<'_>) -> PyResult<()> {
    let s = state(host)?;
    with_connection(factory, |db| {
        db.call_method1("execute", (FLOW_DDL,))?;
        let payload = PyDict::new(host.py());
        for k in ["days", "updated", "total", "loaded", "error", "retry"] {
            payload.set_item(k, field(&s, k)?)?;
        }
        db.call_method1(
            "execute",
            (
                "INSERT OR REPLACE INTO radar_flow_history VALUES(?,?)",
                ("eastmoney", json_dump(payload.as_any(), true, false)?),
            ),
        )?;
        Ok(())
    })
}

#[pyfunction]
fn industry_refresh_saved(service: &Obj<'_>) -> PyResult<()> {
    let saved = with_connection(&service.getattr("db")?, |db| {
        db.call_method1("execute", (FLOW_DDL,))?;
        db.call_method1(
            "execute",
            ("SELECT 1 FROM radar_flow_history WHERE source='eastmoney'",),
        )?
        .call_method0("fetchone")?
        .is_truthy()
    })?;
    if saved {
        match service
            .getattr("radar")?
            .call_method1("heatmap", ("CN", "liquidity", "flows-status"))
        {
            Err(e) if e.is_instance_of::<PyValueError>(service.py()) => {}
            other => {
                other?;
            }
        }
    }
    Ok(())
}

#[pyfunction]
fn industry_flow_checkpoint(
    host: &Obj<'_>,
    factory: &Obj<'_>,
    by_day: &Bound<'_, PyDict>,
) -> PyResult<()> {
    if by_day.is_empty() {
        return Ok(());
    }
    let py = host.py();
    let s = state(host)?;
    let stamp = clock(host)? as i64;
    let incoming = PyList::empty(py);
    for (day, rows) in by_day.iter() {
        let item = PyDict::new(py);
        item.set_item("day", day)?;
        item.set_item("rows", rows)?;
        incoming.append(item)?;
    }
    let merged = flow_merge(
        &json_dump(&field(&s, "days")?, false, true)?,
        &json_dump(incoming.as_any(), false, false)?,
        stamp,
    )?;
    let merged = json_load(&pyo3::types::PyString::new(py, &merged).into_any())?;
    if merged.is_truthy()? {
        s.set_item("days", merged)?;
        s.set_item("updated", stamp)?;
        industry_save_flows(host, factory)?;
        by_day.clear();
    }
    Ok(())
}

#[pyfunction]
fn industry_flow_today(
    host: &Obj<'_>,
    factory: &Obj<'_>,
    universe: &Bound<'_, PyDict>,
) -> PyResult<()> {
    let py = host.py();
    let codes: Vec<String> = host.call_method0("_flow_codes")?.extract()?;
    let s = state(host)?;
    locked(host, || {
        s.set_item("total", codes.len())?;
        s.set_item("phase", "读取当日净额")?;
        Ok(())
    })?;
    let datetime = py.import("datetime")?.getattr("datetime")?;
    let zone = timezones(py, "Asia/Shanghai")?;
    for (batch_idx, batch) in codes.chunks(50).enumerate() {
        let path = format!(
            "push2.eastmoney.com/api/qt/ulist.np/get?secids={}&fields=f12,f14,f62,f124&fltt=2",
            batch
                .iter()
                .map(|c| format!("90.{c}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let by_day = PyDict::new(py);
        for item in entries(&fetch(host, &path)?)?.try_iter()? {
            let item = item?;
            let code = get(&item, "f12")?;
            let amount = get(&item, "f62")?;
            let ts = get(&item, "f124")?;
            let Ok(symbol) = code.extract::<String>() else {
                continue;
            };
            if !batch.contains(&symbol) || !number(&ts)?.is_some_and(|v| !(v <= 0.)) {
                continue;
            }
            let name = py_false_default(get(&item, "f14")?, code.clone())?;
            universe.set_item(&code, &name)?;
            if number(&amount)?.is_some_and(f64::is_finite) {
                let date = day(&datetime.call_method1("fromtimestamp", (&ts, &zone))?)?;
                add_point(
                    &by_day,
                    &pyo3::types::PyString::new(py, &date).into_any(),
                    &code,
                    &name,
                    &amount,
                )?;
            }
        }
        locked(host, || {
            s.set_item("attempted", batch_idx * 50 + batch.len())?;
            s.set_item("loaded", universe.len())?;
            industry_flow_checkpoint(host, factory, &by_day)
        })?;
    }
    Ok(())
}

fn count(s: &Bound<'_, PyDict>, k: &str) -> PyResult<usize> {
    field(s, k)?.extract()
}
fn retry(s: &Bound<'_, PyDict>) -> PyResult<f64> {
    field(s, "retry")?.extract()
}

fn load_history(
    host: &Obj<'_>,
    factory: &Obj<'_>,
    universe: &Bound<'_, PyDict>,
    by_day: &Bound<'_, PyDict>,
) -> PyResult<()> {
    let py = host.py();
    let s = state(host)?;
    if let Err(e) = industry_flow_today(host, factory, universe) {
        if e.is_instance_of::<PyOSError>(py)
            || e.is_instance_of::<PyKeyError>(py)
            || e.is_instance_of::<PyValueError>(py)
            || e.is_instance_of::<PyTypeError>(py)
        {
            warn(host, "当日行业资金采集不完整", None)?;
        } else {
            return Err(e);
        }
    }
    if universe.is_empty() {
        for page in 1..=5 {
            let result=fetch(host,&format!("push2.eastmoney.com/api/qt/clist/get?pn={page}&pz=100&fs=m:90+t:2+s:4&fields=f12,f14&fid=f12&po=1"))?;
            for item in entries(&result)?.try_iter()? {
                let item = item?;
                let code = item.get_item("f12")?;
                let text: String = code.extract()?;
                if text
                    .strip_prefix("BK")
                    .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                {
                    universe.set_item(code, item.get_item("f14")?)?;
                }
            }
            if universe.len() as i64 == integer(&result.get_item("total")?)? {
                break;
            }
        }
    }
    if universe.is_empty() {
        return Ok(());
    }
    let done = locked(host, || {
        if field(&s, "days")?.len()? >= 20 && count(&s, "loaded")? == universe.len() {
            s.set_item("retry", clock(host)? + 1800.)?;
            return Ok(true);
        }
        update(
            &s,
            &[
                ("total", universe.len() as i64),
                ("loaded", 0),
                ("attempted", 0),
            ],
        )?;
        s.set_item("phase", "补取历史")?;
        Ok(false)
    })?;
    if done {
        return Ok(());
    }
    let mut failures = 0;
    for (step, (code, name)) in universe.iter().enumerate() {
        locked(host, || s.set_item("attempted", step + 1))?;
        sleep(host, 2)?;
        let result = (|| -> PyResult<()> {
            let text: String = code.extract()?;
            let data=fetch(host,&format!("push2his.eastmoney.com/api/qt/stock/fflow/daykline/get?secid=90.{text}&klt=101&lmt=20&fields1=f1,f2,f3&fields2=f51,f52,f53,f54,f55,f56"))?;
            let points = industry_flow_rows(&text, &data)?;
            if points.is_empty() {
                return Err(invalid("资金历史为空"));
            }
            for (day, value) in points.iter() {
                add_point(by_day, &day, &code, &name, &value)?;
            }
            locked(host, || {
                let loaded = count(&s, "loaded")? + 1;
                s.set_item("loaded", loaded)?;
                if loaded % 10 == 0 {
                    industry_flow_checkpoint(host, factory, by_day)?;
                }
                Ok(())
            })
        })();
        if let Err(e) = result {
            if !e.is_instance_of::<pyo3::exceptions::PyException>(py) {
                return Err(e);
            }
            failures += 1;
            if failures >= 2 {
                break;
            }
        } else {
            failures = 0;
        }
    }
    let stamp = clock(host)? as i64;
    locked(host, || {
        industry_flow_checkpoint(host, factory, by_day)?;
        if count(&s, "loaded")? == universe.len() {
            s.set_item("retry", stamp + 1800)?;
        }
        Ok(())
    })
}

#[pyfunction]
fn industry_load_flows(host: &Obj<'_>, factory: &Obj<'_>) -> PyResult<()> {
    let py = host.py();
    let universe = PyDict::new(py);
    let by_day = PyDict::new(py);
    let s = state(host)?;
    let result = load_history(host, factory, &universe, &by_day);
    // As in the V2 worker, even an exception restores busy=false and retains
    // the previous cache. BaseException still propagates after the finally.
    let mut pending = None;
    if let Err(e) = result {
        if e.is_instance_of::<pyo3::exceptions::PyException>(py) {
            if let Err(log) = warn(host, "行业资金历史暂不可用", Some(&e)) {
                pending = Some(log);
            }
        } else {
            pending = Some(e);
        }
    }
    locked(host, || {
        let have = field(&s, "days")?.is_truthy()?;
        if universe.is_empty() || count(&s, "loaded")? != universe.len() || !have {
            s.set_item(
                "error",
                if have {
                    "历史接口暂未返回完整数据，已保留实际采集的交易日。"
                } else {
                    "行业资金读取失败，暂无缓存。"
                },
            )?;
        }
        s.set_item("busy", false)?;
        s.set_item("retry", retry(&s)?.max(clock(host)? + 300.))?;
        if have {
            industry_save_flows(host, factory)?;
        }
        Ok(())
    })?;
    if let Some(e) = pending {
        Err(e)
    } else {
        Ok(())
    }
}

#[pyfunction(signature=(host,factory,refresh=false))]
fn industry_flow_report<'py>(
    host: &Obj<'py>,
    factory: &Obj<'py>,
    refresh: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = host.py();
    let s = state(host)?;
    locked(host, || {
        if !get(s.as_any(), "restored")?.is_truthy()? {
            let saved = with_connection(factory, |db| {
                db.call_method1("execute", (FLOW_DDL,))?;
                db.call_method1(
                    "execute",
                    ("SELECT payload FROM radar_flow_history WHERE source='eastmoney'",),
                )?
                .call_method0("fetchone")
            })?;
            if saved.is_truthy()? {
                s.call_method1("update", (json_load(&saved.get_item(0)?)?,))?;
            }
            s.set_item("restored", true)?;
        }
        let now = clock(host)?;
        let stamp: f64 = field(&s, "updated")?.extract()?;
        let due = stamp != 0. && now - stamp >= 1800. && !radar_rest(now, stamp, false, None);
        if (refresh || due) && !field(&s, "busy")?.is_truthy()? && now >= retry(&s)? {
            s.set_item("busy", true)?;
            update(&s, &[("attempted", 0), ("loaded", 0), ("total", 0)])?;
            s.set_item("phase", "读取行业目录")?;
            s.set_item("error", "")?;
            let opts = PyDict::new(py);
            opts.set_item("target", host.getattr("_load_flows")?)?;
            opts.set_item("args", (factory,))?;
            opts.set_item("daemon", true)?;
            opts.set_item("name", "industry-flows")?;
            host.getattr("threading")?
                .getattr("Thread")?
                .call((), Some(&opts))?
                .call_method0("start")?;
        }
        let out = PyDict::new(py);
        for (key, val) in s.iter() {
            if !key.eq("retry")? && !key.eq("restored")? {
                out.set_item(key, val)?;
            }
        }
        out.set_item("retry_after", ((retry(&s)? - now) as i64).max(0))?;
        Ok(out)
    })
}

#[pyclass]
#[derive(Default)]
struct IndustrySchedule {
    finished: std::collections::HashMap<String, String>,
    retry: std::collections::HashMap<String, f64>,
    next_cache: f64,
}
#[pymethods]
impl IndustrySchedule {
    #[new]
    fn new() -> Self {
        Self::default()
    }
    fn due(&self, market: &str, now: &Obj<'_>) -> PyResult<bool> {
        let (_, _, at) = market_info(market)?;
        Ok(hour(now)?.as_str() >= at
            && self.finished.get(market) != Some(&day(now)?)
            && timestamp(now)? >= self.retry.get(market).copied().unwrap_or(0.))
    }
    fn finish(&mut self, market: &str, now: &Obj<'_>) -> PyResult<()> {
        self.finished.insert(market.to_owned(), day(now)?);
        Ok(())
    }
    fn fail(&mut self, market: &str, now: &Obj<'_>) -> PyResult<()> {
        self.retry.insert(market.to_owned(), timestamp(now)? + 300.);
        Ok(())
    }
    fn cache_due(&self, now: f64) -> bool {
        now >= self.next_cache
    }
    fn cache_finished(&mut self, now: f64) {
        self.next_cache = now + 1800.;
    }
}
