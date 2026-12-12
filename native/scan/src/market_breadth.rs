//! Read the same confirmed daily rows as the chart provider. Aggregates that
//! depend on the runtime's numeric tower use its sum/ordering primitives.
use pyo3::{
    exceptions::{PyIndexError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::VecDeque;

#[pyfunction]
pub fn breadth_sample<'py>(
    py: Python<'py>,
    symbol: &Bound<'py, PyAny>,
    history: &Bound<'py, PyAny>,
    proxy: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyDict>> {
    let mut bars = VecDeque::new();
    let window = if proxy.is_some() { 2 } else { 253 };
    for row in history.try_iter()? {
        let row = row?;
        if row.get_item("confirmed")?.is_truthy()? {
            if bars.len() == window {
                bars.pop_front();
            }
            bars.push_back(row);
        }
    }
    if proxy.is_none() && bars.len() < 51 {
        return Err(PyValueError::new_err("MA50 与涨跌需要至少51根完整日线"));
    }
    let missing = || PyIndexError::new_err("list index out of range");
    let last = bars.back().ok_or_else(missing)?;
    let close = last.get_item("close")?;
    let prev = bars
        .get(bars.len().wrapping_sub(2))
        .ok_or_else(missing)?
        .get_item("close")?;
    let result = PyDict::new(py);
    result.set_item("symbol", symbol)?;
    if let Some(name) = proxy {
        result.set_item("name", name)?;
    } else {
        result.set_item("time", last.get_item("time")?)?;
    }
    result.set_item("change", close.div(prev)?.sub(1)?.mul(100)?)?;
    if proxy.is_some() {
        result.set_item("time", last.get_item("time")?)?;
        result.set_item("instrument", "ETF proxy")?;
        return Ok(result);
    }
    let sum = py.import("builtins")?.getattr("sum")?;
    for (field, period) in [("ma20", 20), ("ma50", 50)] {
        let prices = PyList::empty(py);
        for row in bars.iter().skip(bars.len() - period) {
            prices.append(row.get_item("close")?)?;
        }
        result.set_item(field, close.gt(sum.call1((prices,))?.div(period)?)?)?;
    }
    if bars.len() == 253 {
        let prices = PyList::empty(py);
        for row in bars.iter().take(252) {
            prices.append(row.get_item("close")?)?;
        }
        let builtins = py.import("builtins")?;
        result.set_item(
            "new_high",
            close.gt(builtins.call_method1("max", (&prices,))?)?,
        )?;
        result.set_item(
            "new_low",
            close.lt(builtins.call_method1("min", (&prices,))?)?,
        )?;
    } else {
        result.set_item("new_high", py.None())?;
        result.set_item("new_low", py.None())?;
    }
    Ok(result)
}

fn ratio(value: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| value as f64 / total as f64)
}

#[pyfunction]
pub fn breadth_totals<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyList>,
    proxies: &Bound<'py, PyList>,
    expected: usize,
) -> PyResult<Bound<'py, PyDict>> {
    let (mut up, mut down, mut flat, mut ma20, mut ma50, mut long, mut high, mut low) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    for row in rows {
        let change = row.get_item("change")?;
        up += usize::from(change.gt(0)?);
        down += usize::from(change.lt(0)?);
        flat += usize::from(change.eq(0)?);
        ma20 += usize::from(row.get_item("ma20")?.is_truthy()?);
        ma50 += usize::from(row.get_item("ma50")?.is_truthy()?);
        let h = row.get_item("new_high")?;
        if !h.is_none() {
            long += 1;
            high += usize::from(h.is_truthy()?);
            low += usize::from(row.get_item("new_low")?.is_truthy()?);
        }
    }
    let n = rows.len();
    let result = PyDict::new(py);
    for (k, v) in [
        ("expected", expected),
        ("denominator", n),
        ("up", up),
        ("down", down),
        ("flat", flat),
        ("high_low_denominator", long),
        ("new_high", high),
        ("new_low", low),
    ] {
        result.set_item(k, v)?;
    }
    for (k, v) in [
        ("coverage", ratio(n, expected)),
        ("up_ratio", ratio(up, n)),
        ("above_ma20_ratio", ratio(ma20, n)),
        ("above_ma50_ratio", ratio(ma50, n)),
    ] {
        result.set_item(k, v)?;
    }
    let mut advancing = 0_usize;
    let mut observed = 0_usize;
    for row in proxies.iter().take(11) {
        if row.contains("change")? {
            observed += 1;
            advancing += usize::from(row.get_item("change")?.gt(0)?);
        }
    }
    let diffusion = PyDict::new(py);
    diffusion.set_item("up", advancing)?;
    diffusion.set_item("denominator", observed)?;
    diffusion.set_item("definition", "11行业ETF中当日上涨的ETF比例，不代表个股宽度")?;
    result.set_item("industry_diffusion", diffusion)?;
    Ok(result)
}

/// One breadth run visits the deduplicated watchlist, then the sector and
/// weighting proxies. A proxy failure stays in its original slot.
#[pyclass]
pub struct UsBreadth {
    #[pyo3(get)]
    requests: Py<PyList>,
    expected: usize,
    rows: Py<PyList>,
    failures: Py<PyList>,
    proxies: Py<PyList>,
}

#[pymethods]
impl UsBreadth {
    #[new]
    fn new(
        watch: &Bound<'_, PyAny>,
        sectors: &Bound<'_, PyAny>,
        state: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let py = watch.py();
        let symbols = pyo3::types::PySet::empty(py)?;
        for group in watch.get_item("groups")?.try_iter()? {
            for symbol in group?
                .call_method1("get", ("symbols", PyList::empty(py)))?
                .try_iter()?
            {
                let symbol = symbol?;
                if symbol.call_method1("startswith", ("US.",))?.is_truthy()?
                    && !symbol.contains(".LIST")?
                    && !symbol.contains(".BK")?
                {
                    symbols.add(symbol)?;
                }
            }
        }
        let expected = symbols.len();
        state.set_item("total", expected + 13)?;
        let requests = PyList::empty(py);
        for symbol in py
            .import("builtins")?
            .call_method1("sorted", (&symbols,))?
            .try_iter()?
        {
            requests.append((symbol?, py.None()))?;
        }
        for proxy in sectors.try_iter()? {
            let proxy = proxy?;
            let symbol = pyo3::types::PyString::new(py, "US.")
                .as_any()
                .add(proxy.get_item(0)?)?;
            requests.append((symbol, proxy.get_item(1)?))?;
        }
        requests.append(("US.SPY", "市值加权"))?;
        requests.append(("US.RSP", "等权"))?;
        Ok(Self {
            requests: requests.unbind(),
            expected,
            rows: PyList::empty(py).unbind(),
            failures: PyList::empty(py).unbind(),
            proxies: PyList::empty(py).unbind(),
        })
    }

    #[pyo3(signature=(symbol, name, history))]
    fn observe(
        &self,
        symbol: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
        history: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = symbol.py();
        let sample = breadth_sample(py, symbol, history, name)?;
        if name.is_some() {
            &self.proxies
        } else {
            &self.rows
        }
        .bind(py)
        .append(sample)
    }

    #[pyo3(signature=(symbol, name, error))]
    fn failed(
        &self,
        symbol: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
        error: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = symbol.py();
        let row = PyDict::new(py);
        row.set_item("symbol", symbol)?;
        if let Some(name) = name {
            row.set_item("name", name)?;
        }
        let detail = py
            .import("builtins")?
            .call_method1("getattr", (error, "detail", error))?;
        row.set_item("error", detail.str()?)?;
        if name.is_some() {
            &self.proxies
        } else {
            &self.failures
        }
        .bind(py)
        .append(row)
    }

    fn finish<'py>(
        &self,
        service: &Bound<'py, PyAny>,
        select_feed: &Bound<'py, PyAny>,
        datetime: &Bound<'py, PyAny>,
        zone: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = service.py();
        let rows = self.rows.bind(py);
        let proxies = self.proxies.bind(py);
        let totals = breadth_totals(py, rows, proxies, self.expected)?;
        let feed = py.import("builtins")?.call_method1(
            "getattr",
            (service.getattr("main")?, "market_data", py.None()),
        )?;
        let history = select_feed.call1((feed, "US", "history"))?;
        let out = PyDict::new(py);
        out.set_item("market", "US")?;
        out.set_item(
            "source",
            if history.is_truthy()? {
                history.getattr("provider")?.getattr("source_id")?
            } else {
                py.None().into_bound(py)
            },
        )?;
        out.set_item(
            "scope",
            "NAS 美股关注列表去重样本（可能含 ETF），不是全市场或标普500成分股",
        )?;
        // Keep the on-the-wire field order of archived V1 reports.
        for key in ["expected", "denominator", "coverage"] {
            out.set_item(key, totals.as_any().get_item(key)?)?;
        }
        out.set_item("rows", rows)?;
        out.set_item("failures", self.failures.bind(py))?;
        for key in [
            "above_ma20_ratio",
            "above_ma50_ratio",
            "high_low_denominator",
            "new_high",
            "new_low",
            "up",
            "down",
            "flat",
            "up_ratio",
        ] {
            out.set_item(key, totals.as_any().get_item(key)?)?;
        }
        out.set_item("proxies", proxies)?;
        let date = if rows.is_empty() {
            py.None().into_bound(py)
        } else {
            datetime
                .call_method1(
                    "fromtimestamp",
                    (
                        rows.get_item(0)?.get_item("time")?,
                        zone.call1(("America/New_York",))?,
                    ),
                )?
                .call_method0("date")?
                .call_method0("isoformat")?
        };
        out.set_item("trade_date", date)?;
        out.set_item("definition", "最近完成交易日；MA20/MA50含当日收盘；新高/新低为当日收盘严格超过/低于前252根日线收盘极值；不足253根从该指标分母排除。均采用与图表一致的价格口径。")?;
        out.set_item(
            "industry_diffusion",
            totals.as_any().get_item("industry_diffusion")?,
        )?;
        Ok(out)
    }
}

/// Keep the watchlist and all sector proxies on one snapshot of the symbol
/// list. A provider or sample failure affects only the corresponding row.
#[pyfunction]
pub fn analytics_us(
    service: Py<PyAny>,
    state: Py<PyAny>,
    sectors: Py<PyAny>,
    host: Py<PyAny>,
) -> crate::scan_io::ScanRequest {
    crate::scan_io::ScanRequest::new(move |io| async move {
        let (run, requests) = Python::with_gil(|py| -> PyResult<_> {
            let watch = service.bind(py).call_method0("watchlists")?;
            let run = UsBreadth::new(&watch, sectors.bind(py), state.bind(py))?;
            let requests = run
                .requests
                .bind(py)
                .extract::<Vec<(Py<PyAny>, Option<Py<PyAny>>)>>()?;
            Ok((run, requests))
        })?;
        for (symbol, name) in requests {
            let request = Python::with_gil(|py| service.call_method1(py, "load", (&symbol, "1d")));
            let history = match request {
                Ok(work) => io.wait(work).await,
                Err(e) => Err(e),
            };
            Python::with_gil(|py| -> PyResult<()> {
                let label = name.as_ref().map(|n| n.bind(py));
                let code = symbol.bind(py);
                if let Err(err) = history.and_then(|bars| run.observe(code, label, bars.bind(py))) {
                    if !err.is_instance_of::<pyo3::exceptions::PyException>(py) {
                        return Err(err);
                    }
                    run.failed(code, label, err.value(py))?;
                }
                let state = state.bind(py);
                state.set_item("done", state.get_item("done")?.add(1)?)
            })?;
        }
        Python::with_gil(|py| {
            let host = host.bind(py);
            Ok(run
                .finish(
                    service.bind(py),
                    &host.getattr("select_feed")?,
                    &host.getattr("datetime")?,
                    &host.getattr("ZoneInfo")?,
                )?
                .into_any()
                .unbind())
        })
    })
}
