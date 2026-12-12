use crate::opend_history::normalized_bar;
use nas_market_opend::{kline, push};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};

#[pyclass(frozen)]
pub(super) struct KlineUpdate(push::Update);

#[pymethods]
impl KlineUpdate {
    #[getter]
    fn metadata(&self) -> (i32, &str, i32) {
        (self.0.security.market, &self.0.security.code, self.0.period)
    }

    fn __len__(&self) -> usize {
        self.0.rows.len()
    }

    /// Preserve the SDK callback's public DataFrame column order and integer volume dtype.
    fn columns<'py>(
        &self,
        py: Python<'py>,
        symbol: &str,
        kind: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let rows = &self.0.rows;
        let columns = PyDict::new(py);
        let count = rows.len();
        columns.set_item("code", vec![symbol; count])?;
        columns.set_item("name", vec![self.0.name.as_deref().unwrap_or("N/A"); count])?;
        columns.set_item("time_key", PyList::new(py, rows.iter().map(|r| &r.time))?)?;
        macro_rules! column {
            ($key:literal, $value:expr) => {
                columns.set_item($key, PyList::new(py, rows.iter().map($value))?)?;
            };
        }
        column!("open", |r| r.open.unwrap_or_default());
        column!("close", |r| r.close.unwrap_or_default());
        column!("high", |r| r.high.unwrap_or_default());
        column!("low", |r| r.low.unwrap_or_default());
        let volume = PyList::empty(py);
        for bar in rows {
            if let Some(v) = bar.fractional_volume {
                volume.append(v)?;
            } else {
                volume.append(bar.volume.unwrap_or_default())?;
            }
        }
        columns.set_item("volume", volume)?;
        column!("turnover", |r| r.turnover.unwrap_or_default());
        columns.set_item("k_type", vec![kind; count])?;
        column!("last_close", |r| r.last_close);
        column!("pe_ratio", |r| r.pe);
        column!("turnover_rate", |r| r.turnover_rate);
        Ok(columns)
    }

    fn deliver(
        &self,
        py: Python<'_>,
        symbol: &str,
        kind: &str,
        bridge: &Bound<'_, PyAny>,
        parse: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        if self.0.rows.is_empty() || !kline::PERIODS.iter().any(|&(_, channel)| channel == kind) {
            return Ok(());
        }
        deliver(
            bridge,
            symbol,
            kind,
            || Ok(self.0.adjustment == 1),
            || self.bars(py, symbol.starts_with("US."), parse),
        )
    }

    fn bars<'py>(
        &self,
        py: Python<'py>,
        us: bool,
        parse: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let rows = PyList::empty(py);
        for bar in &self.0.rows {
            // Push includes blank records and uses protobuf defaults on each
            // individual row. History uses a different missing-field rule.
            let prices = [bar.open, bar.high, bar.low, bar.close].map(Option::unwrap_or_default);
            let volume = bar
                .fractional_volume
                .unwrap_or_else(|| bar.volume.unwrap_or_default() as f64);
            rows.append(normalized_bar(
                py,
                us,
                parse,
                &bar.time,
                prices,
                Some(volume),
                Some(bar.turnover.unwrap_or_default()),
            )?)?;
        }
        Ok(rows)
    }
}

fn deliver<'py>(
    bridge: &Bound<'py, PyAny>,
    symbol: &str,
    kind: &str,
    adjusted: impl FnOnce() -> PyResult<bool>,
    read_bars: impl FnOnce() -> PyResult<Bound<'py, PyList>>,
) -> PyResult<()> {
    let py = bridge.py();
    let active = bridge.getattr("active")?;
    let keys = PyList::empty(py);
    for key in active.downcast::<PyDict>()?.keys() {
        let (security, period, _session): (String, String, String) = key.extract()?;
        if security == symbol && crate::opend_streams::opend_kline(symbol, &period)? == kind {
            keys.append(key)?;
        }
    }
    let errors = bridge.getattr("basis_errors")?;
    if !adjusted()? {
        errors.call_method1("update", (&keys,))?;
        let message = "推送复权口径不一致，已暂停推送并改用历史刷新";
        bridge.setattr("last_error", message)?;
        for key in keys {
            let callback = bridge.getattr("on_error")?;
            if callback.is_truthy()? {
                callback.call1((key, bridge.getattr("last_error")?))?;
            }
        }
        return Ok(());
    }
    errors.call_method1("difference_update", (&keys,))?;
    let bars = read_bars()?;
    for key in keys {
        let sink = bridge.getattr("sinks")?.call_method1("get", (&key,))?;
        if !sink.is_none() {
            sink.call1((bridge.call_method1("live_rows", (key, &bars))?,))?;
        }
    }
    Ok(())
}

// Alternative SDK contexts can supply the already-decoded grouped DataFrame.
#[pyfunction]
pub fn opend_push_frame<'py>(
    bridge: &Bound<'py, PyAny>,
    message: &Bound<'py, PyAny>,
    data: &Bound<'py, PyAny>,
    parse: &Bound<'py, PyAny>,
) -> PyResult<()> {
    for group in data
        .call_method1("groupby", (vec!["code", "k_type"],))?
        .try_iter()?
    {
        let ((symbol, kind), frame): ((String, Bound<PyAny>), Bound<PyAny>) = group?.extract()?;
        let Some(period) = crate::opend_streams::period_from_push(&kind)? else {
            continue;
        };
        let channel = crate::opend_streams::opend_kline("", period)?;
        deliver(
            bridge,
            &symbol,
            channel,
            || message.getattr("s2c")?.getattr("rehabType")?.eq(1),
            || crate::opend_history::opend_frame_bars(&frame, &symbol, parse),
        )?;
    }
    Ok(())
}

#[pyfunction]
pub fn opend_kline_update(
    py: Python<'_>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Py<KlineUpdate>>)> {
    match push::decode(data).map_err(|e| PyValueError::new_err(e.to_string()))? {
        Ok(update) => Ok((0, String::new(), Some(Py::new(py, KlineUpdate(update))?))),
        Err(msg) => Ok((-1, msg, None)),
    }
}

/// Keep the exact DataFrame return expected by the SDK, but distribute the
/// decoded bars directly so no adapter reads the frame back into Rust.
pub(super) fn receive<'py>(
    bridge: &Bound<'py, PyAny>,
    message: &Bound<'py, PyAny>,
    parse: &Bound<'py, PyAny>,
) -> PyResult<(i32, Bound<'py, PyAny>)> {
    let py = bridge.py();
    let wire = message.call_method0("SerializePartialToString")?;
    let update =
        match push::decode(wire.extract()?).map_err(|e| PyValueError::new_err(e.to_string()))? {
            Err(msg) => return Ok((-1, msg.into_pyobject(py)?.into_any())),
            Ok(update) => KlineUpdate(update),
        };
    let (market, code, period) = update.metadata();
    let (valid, kind): (bool, Bound<PyAny>) = py
        .import("moomoo.common.constant")?
        .getattr("KLType")?
        .call_method1("to_string", (period,))?
        .extract()?;
    if !valid {
        return Ok((-1, "kline push error kltype".into_pyobject(py)?.into_any()));
    }
    let kind: String = kind.extract()?;
    let symbol: String = py
        .import("moomoo.common.utils")?
        .call_method1("merge_qot_mkt_stock_str", (market, code))?
        .extract()?;
    let columns = update.columns(py, &symbol, &kind)?;
    let frame = py.import("pandas")?.getattr("DataFrame")?;
    let result = if update.0.rows.is_empty() {
        let opts = PyDict::new(py);
        opts.set_item("columns", columns.keys())?;
        frame.call((), Some(&opts))?
    } else {
        frame.call1((columns,))?
    };
    update.deliver(py, &symbol, &kind, bridge, parse)?;
    Ok((0, result))
}
