//! Trading-date cutoffs and same-day quote coverage for the previous-session cohorts.
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PySet},
};

#[pyfunction]
pub fn limit_dates(
    days: &Bound<'_, PyAny>,
    today: &str,
    hour: u32,
    minute: u32,
    board: bool,
) -> PyResult<Vec<String>> {
    // The historical statistics become available at 09:00, the live board at 09:25.
    let eligible_today = (hour, minute) >= (9, if board { 25 } else { 0 });
    let mut dates = Vec::new();
    for day in days.try_iter()? {
        let d = day?.extract::<String>()?;
        if d.as_str() < today || (d == today && eligible_today) {
            dates.push(d);
        }
    }
    dates.sort_unstable_by(|a, b| b.cmp(a));
    if board && dates.is_empty() {
        return Err(PyValueError::new_err("暂无沪深交易日历"));
    }
    if !board && dates.len() < 2 {
        return Err(PyValueError::new_err("交易日历需要覆盖最近两个沪深交易日"));
    }
    dates.truncate(if board { 5 } else { 2 });
    Ok(dates)
}

#[pyfunction]
pub fn board_pools<'py>(
    py: Python<'py>,
    day: &str,
    sealed: &Bound<'py, PyList>,
    opened: &Bound<'py, PyList>,
) -> PyResult<Bound<'py, PyDict>> {
    let symbols = PySet::empty(py)?;
    for row in sealed {
        symbols.add(row.get_item("symbol")?)?;
    }
    let broken = PyList::empty(py);
    for row in opened {
        if !symbols.contains(row.get_item("symbol")?)? {
            broken.append(row)?;
        }
    }
    let out = PyDict::new(py);
    out.set_item("trade_date", day)?;
    out.set_item("sealed", sealed)?;
    out.set_item("broken", broken)?;
    Ok(out)
}

#[pyclass]
pub struct CohortFeedback {
    prior: String,
    today: String,
    cohort: Py<PyList>,
    values: Py<PyList>,
    missing: Py<PyList>,
    quotes: Py<PyList>,
}

#[pymethods]
impl CohortFeedback {
    #[new]
    fn new(py: Python<'_>, prior: String, today: String, cohort: Py<PyList>) -> Self {
        Self {
            prior,
            today,
            cohort,
            values: PyList::empty(py).unbind(),
            missing: PyList::empty(py).unbind(),
            quotes: PyList::empty(py).unbind(),
        }
    }
    fn codes<'py>(&self, py: Python<'py>, start: usize) -> PyResult<Bound<'py, PyList>> {
        let codes = PyList::empty(py);
        for row in self
            .cohort
            .bind(py)
            .get_slice(start, start.saturating_add(100))
        {
            codes.append(row.get_item("symbol")?)?;
        }
        Ok(codes)
    }
    fn record(
        &self,
        py: Python<'_>,
        codes: &Bound<'_, PyList>,
        quotes: &Bound<'_, PyAny>,
        stale: bool,
    ) -> PyResult<()> {
        let by = PyDict::new(py);
        for row in quotes.try_iter()? {
            let row = row?;
            by.set_item(row.get_item("symbol")?, row)?;
        }
        for symbol in codes {
            if !stale {
                if let Some(row) = by.get_item(&symbol)? {
                    let change = row.call_method1("get", ("change_percent",))?;
                    if !change.is_none()
                        && row
                            .call_method1("get", ("update_time", ""))?
                            .str()?
                            .to_string_lossy()
                            .starts_with(&self.today)
                    {
                        self.values.bind(py).append(change)?;
                        self.quotes.bind(py).append(row)?;
                        continue;
                    }
                }
            }
            self.missing.bind(py).append(symbol)?;
        }
        Ok(())
    }
    fn result<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let values = self.values.bind(py);
        let count = values.len();
        let expected = self.cohort.bind(py).len();
        let result = PyDict::new(py);
        result.set_item("cohort_date", &self.prior)?;
        result.set_item("trade_date", &self.today)?;
        result.set_item("expected", expected)?;
        result.set_item("denominator", count)?;
        result.set_item(
            "coverage",
            (expected > 0).then(|| count as f64 / expected as f64),
        )?;
        if count > 0 {
            let sum = py.import("builtins")?.getattr("sum")?.call1((values,))?;
            result.set_item("average_change", sum.div(count)?)?;
            let mut up = 0;
            for value in values {
                up += usize::from(value.gt(0)?);
            }
            result.set_item("up_ratio", up as f64 / count as f64)?;
        } else {
            result.set_item("average_change", py.None())?;
            result.set_item("up_ratio", py.None())?;
        }
        result.set_item("missing", self.missing.bind(py))?;
        result.set_item("quotes", self.quotes.bind(py))?;
        result.set_item("definition","昨日数据源涨停池/强势池固定成分，今日快照涨跌幅等权平均；只纳入行情日期为今日的有效标的")?;
        Ok(result)
    }
}

/// Providers sometimes return a successful request with yesterday's pool or a
/// stale cache. Surface that failure before the ladder consumes the rows.
#[pyfunction]
pub fn checked_limit_pool<'py>(
    result: &Bound<'py, PyAny>,
    day: &Bound<'py, PyAny>,
    source: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = result.py();
    if result.call_method1("get", ("stale",))?.is_truthy()? {
        let error = result.call_method1("get", ("error",))?;
        return Err(if error.is_truthy()? {
            PyValueError::new_err((error.unbind(),))
        } else {
            PyValueError::new_err("涨跌停池未更新")
        });
    }
    if result.call_method1("get", ("trade_date", day))?.ne(day)? {
        return Err(PyValueError::new_err("涨跌停池返回了其他交易日"));
    }
    if !result
        .call_method1("get", ("rows",))?
        .is_instance_of::<PyList>()
    {
        return Err(PyValueError::new_err((source
            .add(" 涨跌停池缺少股票名单")?
            .unbind(),)));
    }
    let out = PyDict::new(py);
    // Preserve mapping key order, including when the provider already set source.
    for key in result.call_method0("keys")?.try_iter()? {
        let key = key?;
        out.set_item(&key, result.get_item(&key)?)?;
    }
    let upstream = result.call_method1("get", ("source",))?;
    out.set_item(
        "source",
        if upstream.is_truthy()? {
            &upstream
        } else {
            source
        },
    )?;
    Ok(out)
}

#[pyfunction]
pub fn limit_pool_report<'py>(
    current: &Bound<'py, PyAny>,
    previous: &Bound<'py, PyAny>,
    pools: &Bound<'py, PyDict>,
    source: &Bound<'py, PyAny>,
    snapshot_source: &Bound<'py, PyAny>,
    ladder: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = current.py();
    let out = PyDict::new(py);
    out.set_item("market", "CN")?;
    out.set_item("trade_date", current)?;
    out.set_item("previous_trade_date", previous)?;
    out.set_item("pools", pools)?;
    out.set_item(
        "source",
        source
            .add("涨跌停池 + ")?
            .add(snapshot_source)?
            .add(" 快照")?,
    )?;
    out.set_item("scope", "沪深证券，按上游涨停、炸板、跌停和强势池统计")?;
    out.set_item("coverage_note", "覆盖率为返回去重沪深标的/数据源公布池总数；不能代表全市场覆盖率。停牌或未返回快照从反馈分母中排除。")?;
    let get_pool = |key| pools.as_any().get_item(key);
    let available = |pool: &Bound<'py, PyAny>| -> PyResult<bool> {
        Ok(!pool.call_method1("get", ("rows",))?.is_none()
            && !pool.call_method1("get", ("stale",))?.is_truthy()?)
    };
    let up = get_pool("up")?;
    if available(&up)? {
        let broken = get_pool("broken")?;
        if available(&broken)? {
            let prior = get_pool("previous")?;
            let rows = prior.call_method1("get", ("rows",))?;
            let rows = if rows.is_truthy()? {
                rows
            } else {
                PyList::empty(py).into_any()
            };
            let values = ladder.call1((up.get_item("rows")?, rows, broken.get_item("rows")?))?;
            out.call_method1("update", (values,))?;
            if !available(&prior)? {
                out.set_item("promotion", PyList::empty(py))?;
                out.set_item("promotion_error", "昨日涨停池缺失或过期，不能计算晋级")?;
            }
        }
    }
    out.set_item("feedback", PyDict::new(py))?;
    Ok(out)
}

use crate::scan_io::{Io, ScanRequest};
use pyo3::exceptions::{PyException, PyOSError, PyRuntimeError};

type Obj<'py> = Bound<'py, PyAny>;

fn shanghai<'py>(host: &Obj<'py>) -> PyResult<Obj<'py>> {
    let zone = host.getattr("ZoneInfo")?.call1(("Asia/Shanghai",))?;
    host.getattr("datetime")?.call_method1("now", (zone,))
}

fn trading_dates(days: &Obj<'_>, now: &Obj<'_>, board: bool) -> PyResult<Vec<String>> {
    let day = now.call_method0("date")?.str()?.to_string();
    limit_dates(
        days,
        &day,
        now.getattr("hour")?.extract()?,
        now.getattr("minute")?.extract()?,
        board,
    )
}

#[pyfunction]
pub fn board_snapshot<'py>(analytics: &Obj<'py>, day: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let read = |name: &str| {
        analytics
            .call_method1("read_pool", (name, day))?
            .get_item("rows")
    };
    let sealed = read("up")?;
    let broken = read("broken")?;
    board_pools(
        day.py(),
        &day.extract::<String>()?,
        sealed.downcast()?,
        broken.downcast()?,
    )
}

#[pyfunction]
pub fn analytics_board<'py>(
    analytics: &Obj<'py>,
    host: &Obj<'py>,
    day: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = host.py();
    let service = analytics.getattr("service")?;
    let now = shanghai(host)?;
    let days = service
        .getattr("calendar")?
        .call_method1("days", ("SH.600000",))?;
    let dates = trading_dates(&days, &now, true)?;
    let selected = if day.is_truthy()? {
        day.extract::<String>().unwrap_or_default()
    } else {
        dates[0].clone()
    };
    if !dates.contains(&selected) {
        return Err(PyValueError::new_err("请选择最近五个交易日"));
    }
    let source = analytics.getattr("pool_source")?.extract::<String>()?;
    let fetch = py.import("functools")?.call_method1(
        "partial",
        (host.getattr("board_snapshot")?, analytics, &selected),
    )?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("lock", analytics.getattr("board_lock")?)?;
    let snapshot = service.getattr("radar")?.call_method(
        "cached",
        (format!("limit-board:v3:{source}:{selected}"), 120, fetch),
        Some(&kwargs),
    )?;
    let result = PyDict::new(py);
    result.call_method1("update", (snapshot,))?;
    result.set_item("dates", dates)?;
    result.set_item("source", format!("{source}沪深涨停池、炸板池"))?;
    Ok(result)
}

async fn feedback(
    io: &Io,
    feed: &Py<PyAny>,
    pool: Py<PyAny>,
    prior: &str,
    today: &str,
) -> PyResult<Py<PyDict>> {
    let rows = Python::with_gil(|py| pool.call_method1(py, "get", ("rows",)))?;
    if Python::with_gil(|py| rows.is_none(py)) {
        return Python::with_gil(|py| {
            let failure = PyDict::new(py);
            failure.set_item("error", pool.bind(py).get_item("error")?)?;
            Ok(failure.unbind())
        });
    }
    let (samples, size) = Python::with_gil(|py| -> PyResult<_> {
        let cohort = rows.bind(py).downcast::<PyList>()?;
        Ok((
            CohortFeedback::new(py, prior.into(), today.into(), cohort.clone().unbind()),
            cohort.len(),
        ))
    })?;
    for start in (0..size).step_by(100) {
        let (codes, work) = Python::with_gil(|py| -> PyResult<_> {
            let codes = samples.codes(py, start)?;
            let work = py
                .import("asyncio")?
                .call_method1("to_thread", (feed.getattr(py, "snapshots")?, &codes))?;
            Ok((codes.unbind(), work.unbind()))
        })?;
        match io.wait(work).await {
            Ok(reply) => Python::with_gil(|py| {
                let pair = reply.bind(py);
                samples.record(
                    py,
                    codes.bind(py),
                    &pair.get_item(0)?,
                    pair.get_item(1)?.extract()?,
                )
            })?,
            Err(err) => {
                return Python::with_gil(|py| {
                    if !(err.is_instance_of::<PyValueError>(py)
                        || err.is_instance_of::<PyRuntimeError>(py)
                        || err.is_instance_of::<PyOSError>(py))
                    {
                        return Err(err);
                    }
                    let failure = PyDict::new(py);
                    failure.set_item("error", err.value(py).str()?)?;
                    failure.set_item(
                        "source",
                        feed.getattr(py, "provider")?.getattr(py, "source_id")?,
                    )?;
                    Ok(failure.unbind())
                })
            }
        }
    }
    Python::with_gil(|py| samples.result(py).map(Bound::unbind))
}

#[pyfunction]
pub fn analytics_cn(analytics: Py<PyAny>, state: Py<PyAny>, host: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let (service, calendar) = Python::with_gil(|py| -> PyResult<_> {
            let service = analytics.getattr(py, "service")?;
            let days = service.getattr(py, "calendar")?.getattr(py, "days")?;
            let work = py
                .import("asyncio")?
                .call_method1("to_thread", (days, "SH.600000"))?;
            Ok((service, work.unbind()))
        })?;
        let days = io.wait(calendar).await?;
        let (dates, pools, source) = Python::with_gil(|py| -> PyResult<_> {
            let dates = trading_dates(days.bind(py), &shanghai(host.bind(py))?, false)?;
            state.bind(py).set_item("total", 5)?;
            Ok((
                dates,
                PyDict::new(py).unbind(),
                analytics
                    .getattr(py, "pool_source")?
                    .extract::<String>(py)?,
            ))
        })?;
        let (current, previous) = (&dates[0], &dates[1]);
        for (kind, day) in [
            ("up", current),
            ("broken", current),
            ("down", current),
            ("previous", previous),
            ("strong", previous),
        ] {
            let work = Python::with_gil(|py| {
                let fetch = py
                    .import("functools")?
                    .call_method1("partial", (analytics.getattr(py, "read_pool")?, kind, day))?;
                let cached = service.getattr(py, "radar")?.getattr(py, "cached")?;
                let key = format!("pool:{source}:{kind}:{day}");
                py.import("asyncio")?
                    .call_method1("to_thread", (cached, key, 120, fetch))
                    .map(Bound::unbind)
            });
            let outcome = match work {
                Ok(work) => io.wait(work).await,
                Err(e) => Err(e),
            };
            Python::with_gil(|py| -> PyResult<()> {
                let pool = match outcome {
                    Ok(value) => value,
                    Err(e) if e.is_instance_of::<PyException>(py) => {
                        let failed = PyDict::new(py);
                        failed.set_item("error", e.value(py).str()?)?;
                        failed.set_item("rows", py.None())?;
                        failed.into_any().unbind()
                    }
                    Err(e) => return Err(e),
                };
                pools.bind(py).set_item(kind, pool)?;
                let state = state.bind(py);
                state.set_item("done", state.get_item("done")?.add(1)?)
            })?;
        }
        let (report, feed) = Python::with_gil(|py| -> PyResult<_> {
            let feed = analytics.getattr(py, "snapshot_feed")?;
            let report = limit_pool_report(
                current.into_pyobject(py)?.as_any(),
                previous.into_pyobject(py)?.as_any(),
                pools.bind(py),
                &analytics.bind(py).getattr("pool_source")?,
                &feed.bind(py).getattr("provider")?.getattr("source_id")?,
                &host.bind(py).getattr("ladder")?,
            )?;
            Ok((report.unbind(), feed))
        })?;
        for key in ["previous", "strong"] {
            let pool =
                Python::with_gil(|py| pools.bind(py).as_any().get_item(key).map(Bound::unbind))?;
            let value = feedback(&io, &feed, pool, previous, current).await?;
            Python::with_gil(|py| {
                report
                    .bind(py)
                    .as_any()
                    .get_item("feedback")?
                    .set_item(key, value)
            })?;
        }
        Ok(report.into_any())
    })
}
