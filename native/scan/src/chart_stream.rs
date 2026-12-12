//! Chart WebSocket session. The ASGI host awaits each I/O action; Rust owns its lifecycle.
use crate::order_preview::get;
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PySet, PyTuple},
};

#[derive(Clone, Copy)]
enum Phase {
    Start,
    Accepted,
    HistoryOnly,
    Subscribed,
    StatusSent,
    Waiting,
    SendingBar,
    Heartbeat,
    PermissionError,
    Closing,
    Failed,
}

#[pyclass]
pub struct ChartStream {
    app: Py<PyAny>,
    socket: Py<PyAny>,
    header: String,
    phase: Phase,
    key: Option<Py<PyAny>>,
    meta: Option<Py<PyAny>>,
    queue: Option<Py<PyAny>>,
}

impl ChartStream {
    fn close<'py>(&mut self, py: Python<'py>, code: u16) -> PyResult<Bound<'py, PyAny>> {
        self.phase = Phase::Closing;
        let args = PyDict::new(py);
        args.set_item("code", code)?;
        self.socket.bind(py).call_method("close", (), Some(&args))
    }
    fn status<'py>(&mut self, py: Python<'py>, connected: bool) -> PyResult<Bound<'py, PyAny>> {
        let msg = PyDict::new(py);
        msg.set_item("type", "status")?;
        msg.set_item("connected", connected)?;
        msg.call_method1("update", (self.meta.as_ref().unwrap().bind(py),))?;
        self.phase = if connected {
            Phase::StatusSent
        } else {
            Phase::HistoryOnly
        };
        self.socket.bind(py).call_method1("send_json", (msg,))
    }
    fn step<'py>(
        &mut self,
        py: Python<'py>,
        value: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let app = self.app.bind(py);
        let ws = self.socket.bind(py);
        match self.phase {
            Phase::Start => {
                if !self.header.is_empty()
                    && !get(&ws.getattr("headers")?, &self.header)?.is_truthy()?
                {
                    return self.close(py, 1008);
                }
                let query = ws.getattr("query_params")?;
                let key = app.call_method1(
                    "validate",
                    (
                        query.call_method1("get", ("symbol", ""))?,
                        query.call_method1("get", ("period", ""))?,
                        query.call_method1("get", ("mode", "all"))?,
                    ),
                );
                match key {
                    Ok(key) => self.key = Some(key.unbind()),
                    Err(e) if e.is_instance_of::<PyValueError>(py) => return self.close(py, 1008),
                    Err(e) => return Err(e),
                }
                self.phase = Phase::Accepted;
                ws.call_method0("accept")
            }
            Phase::Accepted => {
                let key = self.key.as_ref().unwrap().bind(py);
                let meta = app
                    .getattr("market_data")?
                    .call_method1("metadata", (key.get_item(0)?, key.get_item(1)?))?;
                let live = meta.get_item("live_supported")?.is_truthy()?;
                self.meta = Some(meta.unbind());
                if !live {
                    return self.status(py, false);
                }
                let runtime = app.getattr("asyncio")?;
                let kwargs = PyDict::new(py);
                kwargs.set_item("maxsize", 10)?;
                let queue = runtime.call_method("Queue", (), Some(&kwargs))?;
                app.getattr("listeners")?
                    .call_method1("setdefault", (key, PySet::empty(py)?))?
                    .call_method1("add", (&queue,))?;
                self.queue = Some(queue.unbind());
                self.phase = Phase::Subscribed;
                runtime.call_method1(
                    "to_thread",
                    (app.getattr("streams")?.getattr("subscribe")?, key),
                )
            }
            Phase::HistoryOnly => self.close(py, 1000),
            Phase::Subscribed => self.status(py, true),
            Phase::StatusSent | Phase::SendingBar | Phase::Heartbeat => {
                self.phase = Phase::Waiting;
                let kwargs = PyDict::new(py);
                kwargs.set_item("timeout", 25)?;
                app.getattr("asyncio")?.call_method(
                    "wait_for",
                    (self.queue.as_ref().unwrap().bind(py).call_method0("get")?,),
                    Some(&kwargs),
                )
            }
            Phase::Waiting => {
                self.phase = Phase::SendingBar;
                ws.call_method1("send_json", (value,))
            }
            Phase::PermissionError => self.close(py, 1008),
            Phase::Closing | Phase::Failed => Ok(py.None().into_bound(py)),
        }
    }
    fn failed<'py>(&mut self, py: Python<'py>, error: PyErr) -> PyResult<Bound<'py, PyAny>> {
        if self.queue.is_none()
            || matches!(
                self.phase,
                Phase::PermissionError | Phase::Closing | Phase::Failed
            )
        {
            return Err(error);
        }
        let app = self.app.bind(py);
        let exc = error.value(py);
        let ws = self.socket.bind(py);
        if matches!(self.phase, Phase::Waiting | Phase::SendingBar)
            && exc.is_instance(&app.getattr("asyncio")?.getattr("TimeoutError")?)?
        {
            self.phase = Phase::Heartbeat;
            // A provider can disconnect or fail while building the heartbeat.
            let heartbeat = (|| {
                let msg = PyDict::new(py);
                msg.set_item("type", "heartbeat")?;
                msg.set_item(
                    "connected",
                    app.call_method1("stream_connected", (self.key.as_ref().unwrap().bind(py),))?,
                )?;
                ws.call_method1("send_json", (msg,))
            })();
            return match heartbeat {
                Ok(action) => Ok(action),
                Err(e) => self.failed(py, e),
            };
        }
        if exc.is_instance(&app.getattr("WebSocketDisconnect")?)? {
            return Ok(py.None().into_bound(py));
        }
        if !error.is_instance_of::<PyException>(py) {
            return Err(error);
        }
        let message = PyDict::new(py);
        message.set_item("type", "error")?;
        if exc.is_instance(&app.getattr("QuotePermissionError")?)? {
            message.set_item("code", "permission_denied")?;
            message.set_item("message", exc.str()?)?;
            message.set_item("retry_after", 300)?;
            self.phase = Phase::PermissionError;
        } else {
            message.set_item("message", exc.str()?)?;
            self.phase = Phase::Failed;
        }
        ws.call_method1("send_json", (message,))
    }
}
#[pymethods]
impl ChartStream {
    #[new]
    fn new(app: Py<PyAny>, socket: Py<PyAny>, header: String) -> Self {
        Self {
            app,
            socket,
            header,
            phase: Phase::Start,
            key: None,
            meta: None,
            queue: None,
        }
    }
    fn advance<'py>(
        &mut self,
        py: Python<'py>,
        result: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        match self.step(py, result) {
            Ok(value) => Ok(value),
            Err(e) => self.failed(py, e),
        }
    }
    fn reject<'py>(
        &mut self,
        py: Python<'py>,
        exc: Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.failed(py, PyErr::from_value(exc))
    }
    fn release(&mut self, py: Python<'_>) -> PyResult<()> {
        if let Some(queue) = self.queue.take() {
            self.app
                .bind(py)
                .getattr("listeners")?
                .call_method1(
                    "get",
                    (self.key.as_ref().unwrap().bind(py), PySet::empty(py)?),
                )?
                .call_method1("discard", (queue,))?;
        }
        Ok(())
    }
}

#[pyfunction]
pub fn stream_notify(
    listeners: &Bound<'_, PyAny>,
    key: &Bound<'_, PyAny>,
    item: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = key.py();
    let queues = listeners.call_method1("get", (key, PyTuple::empty(py)))?;
    let snapshot = py.get_type::<PyTuple>().call1((queues,))?;
    for queue in snapshot.try_iter()? {
        let queue = queue?;
        if queue.call_method0("full")?.is_truthy()? {
            queue.call_method0("get_nowait")?;
        }
        queue.call_method1("put_nowait", (item,))?;
    }
    Ok(())
}

#[pyfunction]
pub fn stream_bars<'py>(
    py: Python<'py>,
    feed: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    rows: &Bound<'py, PyAny>,
    long_periods: &Bound<'py, PyAny>,
    session: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let symbol = key.get_item(0)?;
    let period = key.get_item(1)?;
    let mode = key.get_item(2)?;
    let selected = if mode.ne("all")? && !long_periods.contains(&period)? {
        let offset = i32::from(
            feed.call_method1("time_label", (&symbol, &period))?
                .eq("end")?,
        );
        let extended = mode.eq("extended")?;
        let accepted = PyList::empty(py);
        for bar in rows.try_iter()? {
            let bar = bar?;
            let phase = session
                .call1((bar.get_item("time")?.sub(offset)?, &symbol))?
                .get_item(0)?;
            if phase.eq("regular")? || extended && (phase.eq("pre")? || phase.eq("post")?) {
                accepted.append(bar)?
            }
        }
        accepted.into_any()
    } else {
        rows.clone()
    };
    let origin = feed.getattr("provider")?.getattr("source_id")?;
    let bars = PyList::empty(py);
    for bar in selected.try_iter()? {
        let bar = bar?;
        let out = PyDict::new(py);
        out.call_method1("update", (bar,))?;
        out.set_item("provider", &origin)?;
        bars.append(out)?;
    }
    Ok(bars)
}

/// Persist the complete filtered batch before notifying any subscriber.
#[pyfunction]
pub fn stream_update<'py>(
    app: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    rows: &Bound<'py, PyAny>,
) -> PyResult<crate::scan_io::ScanRequest> {
    let feed = app
        .getattr("market_data")?
        .call_method1("for_market", (key.get_item(0)?, "live"))?;
    let bars = stream_bars(
        app.py(),
        &feed,
        key,
        rows,
        &app.getattr("LONG_PERIODS")?,
        &app.getattr("session_fields")?,
    )?;
    let save = app
        .getattr("asyncio")?
        .call_method1("to_thread", (app.getattr("save_bars")?, key, &bars))?
        .unbind();
    let (app, key, bars) = (app.clone().unbind(), key.clone().unbind(), bars.unbind());
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        io.wait(save).await?;
        Python::with_gil(|py| {
            stream_publish(app.bind(py), key.bind(py), bars.bind(py).as_any())?;
            Ok(py.None())
        })
    }))
}

#[pyfunction]
pub fn stream_publish(
    app: &Bound<'_, PyAny>,
    key: &Bound<'_, PyAny>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let py = app.py();
    let symbol = key.get_item(0)?;
    let period = key.get_item(1)?;
    let mode = key.get_item(2)?;
    let rows = PyList::empty(py);
    for bar in bars.try_iter()? {
        let bar = bar?;
        let row = PyDict::new(py);
        for (k, v) in [("symbol", &symbol), ("period", &period), ("mode", &mode)] {
            if bar.contains(k)? {
                return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                    "dict() got multiple values for keyword argument '{k}'"
                )));
            }
            row.set_item(k, v)?;
        }
        row.call_method1("update", (bar,))?;
        rows.append(row)?;
    }
    if rows.is_empty() {
        return Ok(());
    }
    let revision = app.call_method1("scope_for", (&symbol, &period))?;
    let convert = app.getattr("row_to_bar")?;
    // Keep the native batch path unless the host supplied its own V1 row
    // converter. Such providers can also have their own revision format.
    let projected = if convert.is(&app.getattr("_default_row_to_bar")?) {
        crate::history_access::project(
            app,
            &symbol,
            &period,
            &revision,
            rows.as_any(),
            false,
            false,
        )?
    } else {
        py.import("builtins")?.call_method1("map", (convert, rows))?
    };
    for row in projected.try_iter()? {
        let event = PyDict::new(py);
        event.set_item("type", "bar")?;
        event.set_item("series_revision", &revision)?;
        event.set_item("bar", row?)?;
        app.call_method1("notify_stream", (key, event))?;
    }
    Ok(())
}

#[pyfunction]
pub fn chart_key<'py>(
    py: Python<'py>,
    app: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    mode: &Bound<'py, PyAny>,
    fill_history: bool,
) -> PyResult<Bound<'py, PyTuple>> {
    let symbol = symbol.call_method0("upper")?;
    let archived = fill_history
        && app
            .getattr("ARCHIVE_SYMBOL_RE")?
            .call_method1("fullmatch", (&symbol,))?
            .is_truthy()?;
    if !app
        .getattr("SYMBOL_RE")?
        .call_method1("fullmatch", (&symbol,))?
        .is_truthy()?
        && !archived
    {
        return Err(PyValueError::new_err(
            "股票代码应为 US.AAPL、SH.600519 或 SZ.000001 格式",
        ));
    }
    if !app.getattr("PERIODS")?.contains(period)? || !app.getattr("MODES")?.contains(mode)? {
        return Err(PyValueError::new_err("不支持的周期或时段"));
    }
    if (app.getattr("LONG_PERIODS")?.contains(period)?
        || !symbol.call_method1("startswith", ("US.",))?.is_truthy()?)
        && mode.ne("regular")?
    {
        return Err(PyValueError::new_err("A 股和日 / 周 / 月线请选择常规时段"));
    }
    PyTuple::new(py, [symbol, period.clone(), mode.clone()])
}
