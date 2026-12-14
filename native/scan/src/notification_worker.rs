//! Notification delivery owns no market subscriptions. Keep scheduling on the
//! current event loop and keep all transport work outside the database lock.
use crate::{
    notification_embedded::{
        notification_collect_db, notification_deliver_db, notification_recover_db,
    },
    notifications::{notification_collect, notification_deliver, notification_recover},
    python_db::with_connection,
    scan_io::{Io, ScanRequest},
};
use nas_market_storage::notifications as store;
use pyo3::{
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::PyDict,
};

type Obj<'py> = Bound<'py, PyAny>;

fn dump<'py>(message: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = message.py();
    let options = PyDict::new(py);
    options.set_item("ensure_ascii", false)?;
    py.import("json")?
        .getattr("dumps")?
        .call((message,), Some(&options))
}

fn clock<'py>(host: &Obj<'py>) -> PyResult<Obj<'py>> {
    host.getattr("time")?.getattr("time")
}

fn uid<'py>(host: &Obj<'py>) -> PyResult<Obj<'py>> {
    host.getattr("uuid")?.call_method0("uuid4")?.getattr("hex")
}

#[pyfunction]
pub fn notification_enqueue<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    channel: &Obj<'py>,
    event: &Obj<'py>,
    message: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let now = clock(host)?.call0()?;
    let id = uid(host)?;
    db.call_method1(
        "execute",
        (store::ENQUEUE, (&id, channel, event, dump(message)?, now)),
    )?;
    Ok(id)
}

#[pyfunction]
pub fn notification_prepare<'py>(
    host: &Obj<'py>,
    event: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>, Obj<'py>)> {
    let parsed = host.getattr("json")?.call_method1("loads", (event,))?;
    let message = host.call_method1("format_event", (parsed,))?;
    Ok((uid(host)?, clock(host)?.call0()?, dump(&message)?))
}

#[pyfunction]
pub fn notification_dispatch<'py>(
    host: &Obj<'py>,
    secret: &Obj<'py>,
    config: &Obj<'py>,
    saved: &Obj<'py>,
    event: &Obj<'py>,
) -> PyResult<(&'static str, Obj<'py>)> {
    let py = host.py();
    let send = || -> PyResult<()> {
        let loads = host.getattr("json")?.getattr("loads")?;
        // Rebuild links at delivery so queued messages reflect a changed public URL.
        let message = if event.is_truthy()? {
            host.call_method1("format_event", (loads.call1((event,))?,))?
        } else {
            loads.call1((saved,))?
        };
        let credentials = loads.call1((secret,))?;
        let config = loads.call1((config,))?;
        if config.call_method1("get", ("format",))?.eq("email")? {
            host.call_method1("send_mail", (credentials.get_item("smtp")?, message))?;
        } else {
            host.call_method1("send_webhook", (credentials, message, config))?;
        }
        Ok(())
    };
    match send() {
        Ok(()) => Ok(("accepted", py.None().into_bound(py))),
        Err(e) if e.is_instance(py, &host.getattr("Rejected")?) => {
            Ok(("rejected", e.value(py).str()?.into_any()))
        }
        Err(e) if e.is_instance(py, &py.import("urllib.error")?.getattr("HTTPError")?) => {
            Ok(("http", e.value(py).getattr("code")?))
        }
        // Never include the destination or credential-bearing exception in the receipt.
        Err(e) if e.is_instance_of::<PyException>(py) => Ok(("unknown", py.None().into_bound(py))),
        Err(e) => Err(e),
    }
}

#[pyfunction]
pub fn notification_init<'py>(host: &Obj<'py>, service: &Obj<'py>, recover: bool) -> PyResult<()> {
    let path = service.getattr("path")?;
    with_connection(&service.getattr("db")?, |db| {
        db.call_method1("execute", (host.getattr("ROUTES_SCHEMA")?,))?;
        db.call_method1("executescript", (host.getattr("CHANNEL_SCHEMA")?,))?;
        if recover && path.is_none() {
            notification_recover_db(db, clock(host)?.call0()?.extract()?)?;
        }
        Ok(())
    })?;
    if recover && !path.is_none() {
        notification_recover(
            host.py(),
            path.extract()?,
            clock(host)?.call0()?.extract()?,
            &host.getattr("sqlite3")?.getattr("DatabaseError")?,
        )?;
    }
    Ok(())
}

#[pyfunction]
pub fn notification_poll<'py>(host: &Obj<'py>, service: &Obj<'py>) -> PyResult<()> {
    let path = service.getattr("path")?;
    let prepare = host.getattr("prepare_notice")?;
    if path.is_none() {
        return with_connection(&service.getattr("db")?, |db| {
            notification_collect_db(db, &prepare)
        });
    }
    notification_collect(
        host.py(),
        path.extract()?,
        prepare.unbind(),
        &host.getattr("sqlite3")?.getattr("DatabaseError")?,
    )
}

#[pyfunction]
pub fn notification_attempt<'py>(host: &Obj<'py>, service: &Obj<'py>) -> PyResult<()> {
    let clock = clock(host)?;
    let now = clock.call0()?.extract::<f64>()?;
    let day = store::budget_day(now).ok_or_else(|| PyValueError::new_err("无效的通知时间"))?;
    let path = service.getattr("path")?;
    let send = host.getattr("dispatch")?;
    if path.is_none() {
        return notification_deliver_db(&service.getattr("db")?, now, &day, &send, &clock);
    }
    notification_deliver(
        host.py(),
        path.extract()?,
        now,
        &day,
        &send,
        &clock,
        &host.getattr("sqlite3")?.getattr("DatabaseError")?,
    )
}

async fn cycle(io: &Io, service: &Py<PyAny>, runtime: &Py<PyAny>) -> PyResult<()> {
    for name in ["collect", "deliver_one"] {
        let request = Python::with_gil(|py| {
            runtime.call_method1(py, "to_thread", (service.getattr(py, name)?,))
        })?;
        io.wait(request).await?;
    }
    Ok(())
}

#[pyfunction]
pub fn notification_worker(host: Py<PyAny>, service: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let runtime = Python::with_gil(|py| {
            service.call_method1(py, "init", (true,))?;
            host.getattr(py, "asyncio")
        })?;
        loop {
            if let Err(error) = cycle(&io, &service, &runtime).await {
                Python::with_gil(|py| -> PyResult<()> {
                    if !error.is_instance_of::<PyException>(py) {
                        return Err(error);
                    }
                    host.getattr(py, "logging")?.call_method1(
                        py,
                        "error",
                        ("Notification worker cycle failed; will retry",),
                    )?;
                    Ok(())
                })?;
            }
            let sleep = Python::with_gil(|py| runtime.call_method1(py, "sleep", (2,)))?;
            io.wait(sleep).await?;
        }
    })
}
