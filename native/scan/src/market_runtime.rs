//! Own the worker dependencies and register teardown as each resource starts.
//! The host unwinds its AsyncExitStack even on cancellation or partial startup.
use crate::{
    market_routes::attr,
    scan_io::{Io, ScanRequest},
};
use pyo3::{
    exceptions::{PyException, PyOSError, PyTimeoutError},
    prelude::*,
    types::{PyDict, PyList, PySet, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

/// Synchronous analysis workers use the authorized chart's event loop. There
/// is no second network request through the public authentication proxy.
#[pyclass(frozen)]
struct LocalBars {
    app: Py<PyAny>,
    event_loop: Py<PyAny>,
}
#[pymethods]
impl LocalBars {
    fn __call__<'py>(&self, py: Python<'py>, params: &Bound<'py, PyDict>) -> PyResult<Obj<'py>> {
        let app = self.app.bind(py);
        let method = if params.contains("before")? {
            "older_bars"
        } else {
            "bars"
        };
        let pending = app.call_method(method, (), Some(params))?;
        let future = app
            .getattr("asyncio")?
            .call_method1("run_coroutine_threadsafe", (pending, &self.event_loop))?;
        match future.call_method1("result", (45,)) {
            Err(e) if e.is_instance_of::<PyTimeoutError>(py) => {
                future.call_method0("cancel")?;
                Err(e)
            }
            outcome => outcome,
        }
    }
}

#[pyclass(frozen)]
struct DatabasePath(Py<PyAny>);
#[pymethods]
impl DatabasePath {
    fn __call__<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        self.0.bind(py).getattr("DB")
    }
}

#[pyfunction]
fn cancel_group<'py>(tasks: &Bound<'py, PyList>) -> PyResult<Obj<'py>> {
    let py = tasks.py();
    for task in tasks.iter() {
        task.call_method0("cancel")?;
    }
    let options = PyDict::new(py);
    options.set_item("return_exceptions", true)?;
    py.import("asyncio")?
        .call_method("gather", PyTuple::new(py, tasks.iter())?, Some(&options))
}

fn group<'py>(stack: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let py = stack.py();
    let tasks = PyList::empty(py);
    stack.call_method1(
        "push_async_callback",
        (wrap_pyfunction!(cancel_group, py)?, &tasks),
    )?;
    Ok(tasks)
}

fn clear_on_exit(stack: &Obj<'_>, owner: &Obj<'_>, name: &str) -> PyResult<()> {
    let py = stack.py();
    stack.call_method1(
        "callback",
        (
            py.import("builtins")?.getattr("setattr")?,
            owner,
            name,
            py.None(),
        ),
    )?;
    Ok(())
}

fn directory(app: &Obj<'_>, stack: &Obj<'_>) -> PyResult<()> {
    let py = app.py();
    let routes = app.getattr("market_data")?;
    let bridge = app.getattr("bridge")?;
    let markets = PySet::empty(py)?;
    for market in ["CN", "US"] {
        if routes
            .call_method1("for_market", (market, "search_symbols"))?
            .getattr("provider")?
            .is(&bridge)
        {
            markets.add(market)?;
        }
    }
    if markets.is_empty() {
        return Ok(());
    }
    let runtime = app.getattr("asyncio")?;
    let stop = runtime.call_method0("Event")?;
    let work = app.call_method1(
        "maintain_directory",
        (
            bridge,
            app.getattr("connect_db")?,
            &stop,
            app.getattr("Bridge")?,
            markets,
        ),
    )?;
    let task = runtime.call_method1("create_task", (work,))?;
    // Signal the single directory executor and wait for it before closing
    // its connection. Do not cancel a database operation in another thread.
    stack.call_method1("push_async_callback", (runtime.getattr("shield")?, task))?;
    stack.call_method1("callback", (stop.getattr("set")?,))?;
    Ok(())
}

#[pyfunction]
pub fn market_start(app: Py<PyAny>, stack: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let startup = Python::with_gil(|py| -> PyResult<_> {
            let app = app.bind(py);
            let stack = stack.bind(py);
            app.call_method0("init_db")?;
            app.getattr("drawing_api")?.call_method0("drawing_token")?;
            let runtime = app.getattr("asyncio")?;
            let event_loop = runtime.call_method0("get_running_loop")?;
            clear_on_exit(stack, app, "loop")?;
            app.setattr("loop", &event_loop)?;
            let providers = app
                .getattr("market_data")?
                .call_method0("configured_providers")?;
            let providers: Vec<Obj> = providers.try_iter()?.collect::<PyResult<_>>()?;
            let thread = runtime.getattr("to_thread")?;
            for provider in providers.iter().rev() {
                if let Some(close) = attr(provider, "close")? {
                    if close.is_truthy()? {
                        stack.call_method1("push_async_callback", (&thread, close))?;
                    }
                }
            }
            stack.call_method1(
                "push_async_callback",
                (thread, app.getattr("streams")?.getattr("close")?),
            )?;
            let analysis = py.import("app.market_analysis")?;
            let reader = LocalBars {
                app: app.clone().unbind(),
                event_loop: event_loop.unbind(),
            };
            analysis.setattr("local_bar_reader", Bound::new(py, reader)?)?;
            // A snapshot must not resume scan jobs, deliver the copied outbox,
            // sync broker records, or poll remote directories on startup.
            if std::env::var_os("NAS_MARKET_SNAPSHOT_DATE").is_some() {
                return Ok(None);
            }
            group(stack)?.append(
                runtime.call_method1("create_task", (app.call_method0("maintenance")?,))?,
            )?;
            // The scanner may enqueue its final notifications during shutdown.
            let notifications = group(stack)?;
            let scan = app.getattr("scan_service")?;
            stack.call_method1("push_async_callback", (scan.getattr("stop")?,))?;
            if std::env::var_os("NAS_MARKET_QUOTE_TRIAL").is_some() {
                // Keep live stream repair and on-demand scans, without resuming
                // copied jobs, polling monitors, delivering alerts or syncing accounts.
                scan.call_method0("init")?;
                return Ok(None);
            }
            Ok(Some((
                scan.call_method0("start")?.unbind(),
                notifications.unbind(),
            )))
        })?;
        let Some((pending, notifications)) = startup else {
            return Ok(Python::with_gil(|py| py.None()));
        };
        io.wait(pending).await?;
        Python::with_gil(|py| {
            let app = app.bind(py);
            let stack = stack.bind(py);
            let runtime = app.getattr("asyncio")?;
            let connect = app.getattr("connect_db")?;
            let notify = py
                .import("app.notifications")?
                .call_method1("Notifications", (&connect, app.getattr("DB")?))?;
            notifications
                .bind(py)
                .append(runtime.call_method1("create_task", (notify.call_method0("run")?,))?)?;
            let trackers = group(stack)?;
            let path = Bound::new(py, DatabasePath(app.clone().unbind()))?;
            let archive = py
                .import("app.ledger_broker")?
                .call_method1("run", (&connect, &path))?;
            trackers.append(runtime.call_method1("create_task", (archive,))?)?;
            let plans = py.import("app.plan_daily")?.call_method1(
                "run",
                (
                    connect,
                    app.getattr("scan_service")?.getattr("calendar")?,
                    app.getattr("actual_price_bars")?,
                    path,
                ),
            )?;
            trackers.append(runtime.call_method1("create_task", (plans,))?)?;
            directory(app, stack)?;
            Ok(py.None())
        })
    })
}

/// Wait for a stop/wake signal, or return when this worker's next poll is due.
async fn wait_event(io: &Io, event: &Py<PyAny>, timeout: f64) -> PyResult<()> {
    let pending = Python::with_gil(|py| {
        py.import("asyncio")?
            .call_method1("wait_for", (event.call_method0(py, "wait")?, timeout))
            .map(Bound::unbind)
    })?;
    if let Err(error) = io.wait(pending).await {
        Python::with_gil(|py| {
            if error.is_instance(py, &py.import("asyncio")?.getattr("TimeoutError")?) {
                Ok(())
            } else {
                Err(error)
            }
        })?;
    }
    Ok(())
}

/// The directory executor has a single thread so a slow refresh cannot race
/// another snapshot, or compete with the chart's normal request executor.
#[pyfunction]
pub fn directory_worker(
    host: Py<PyAny>,
    executor: Py<PyAny>,
    bridge: Py<PyAny>,
    connect: Py<PyAny>,
    stop: Py<PyAny>,
    factory: Py<PyAny>,
    markets: Py<PyAny>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        loop {
            let pending = Python::with_gil(|py| -> PyResult<_> {
                if stop.bind(py).call_method0("is_set")?.is_truthy()? {
                    return Ok(None);
                }
                let host = host.bind(py);
                let runtime = py.import("asyncio")?.call_method0("get_running_loop")?;
                let work = runtime.call_method1(
                    "run_in_executor",
                    (
                        &executor,
                        host.getattr("directory_cycle")?,
                        host,
                        &bridge,
                        &connect,
                        &stop,
                        &factory,
                        &markets,
                    ),
                )?;
                Ok(Some(work.unbind()))
            })?;
            let Some(pending) = pending else {
                return Ok(Python::with_gil(|py| py.None()));
            };
            if let Err(error) = io.wait(pending).await {
                Python::with_gil(|py| -> PyResult<()> {
                    if !error.is_instance_of::<PyException>(py) {
                        return Err(error);
                    }
                    let options = PyDict::new(py);
                    options.set_item("exc_info", error.value(py))?;
                    host.bind(py).getattr("LOG")?.call_method(
                        "exception",
                        ("Could not check securities directories",),
                        Some(&options),
                    )?;
                    Ok(())
                })?;
            }
            let interval =
                Python::with_gil(|py| host.bind(py).getattr("CHECK_INTERVAL")?.extract())?;
            wait_event(&io, &stop, interval).await?;
        }
    })
}

/// One read-only archive attempt at a time. Publish the shielded task to the
/// caller so cancellation can signal and join a still-running broker thread.
#[pyfunction]
pub fn archive_worker(
    host: Py<PyAny>,
    worker: Py<PyAny>,
    path: Py<PyAny>,
    stopping: Py<PyAny>,
    active: Py<PyList>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let wake = Python::with_gil(|py| -> PyResult<_> {
            let worker = worker.bind(py);
            worker.setattr("database_path", path)?;
            if !worker.getattr("enabled")?.is_truthy()? {
                return Ok(None);
            }
            let wake = py.import("asyncio")?.call_method0("Event")?;
            worker.setattr("wake", &wake)?;
            Ok(Some(wake.unbind()))
        })?;
        let Some(wake) = wake else {
            return Ok(Python::with_gil(|py| py.None()));
        };
        loop {
            let pending = Python::with_gil(|py| {
                let runtime = py.import("asyncio")?;
                wake.call_method0(py, "clear")?;
                let call =
                    runtime.call_method1("to_thread", (worker.getattr(py, "once")?, &stopping))?;
                let task = runtime.call_method1("create_task", (call,))?;
                active.bind(py).append(&task)?;
                runtime.call_method1("shield", (task,)).map(Bound::unbind)
            })?;
            let outcome = io.wait(pending).await;
            let sleep = Python::with_gil(|py| {
                active.bind(py).del_item(0)?;
                let host = host.bind(py);
                if let Err(error) = outcome {
                    if !error.is_instance_of::<PyOSError>(py)
                        && !error.is_instance(py, &host.getattr("sqlite3")?.getattr("Error")?)
                    {
                        return Err(error);
                    }
                    host.getattr("log")?.call_method1(
                        "warning",
                        (
                            "Broker ledger worker storage unavailable (%s)",
                            error.get_type(py).getattr("__name__")?,
                        ),
                    )?;
                }
                py.import("asyncio")?
                    .call_method1("sleep", (host.getattr("REQUEST_GAP")?,))
                    .map(Bound::unbind)
            })?;
            io.wait(sleep).await?;
            // A wake during the minimum request gap is retained for the next cycle.
            let timeout = Python::with_gil(|py| {
                let host = host.bind(py);
                host.getattr("INTERVAL")?
                    .sub(host.getattr("REQUEST_GAP")?)?
                    .extract()
            })?;
            wait_event(&io, &wake, timeout).await?;
        }
    })
}
