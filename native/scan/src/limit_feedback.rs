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
