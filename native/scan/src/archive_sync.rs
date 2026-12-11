//! The provider-specific journal shares the caller's SQLite transaction. Reads of
//! initialized status rows do not acquire a writer lock.
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString},
};

fn one<'py>(db: &Bound<'py, PyAny>, sql: &str, provider: &str) -> PyResult<Bound<'py, PyAny>> {
    db.call_method1("execute", (sql, (provider,)))?
        .call_method0("fetchone")
}

fn table(db: &Bound<'_, PyAny>, name: &str) -> PyResult<bool> {
    Ok(!one(
        db,
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
        name,
    )?
    .is_none())
}

fn begin(db: &Bound<'_, PyAny>) -> PyResult<()> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    Ok(())
}

#[pyfunction]
pub fn archive_schema(db: &Bound<'_, PyAny>, provider: &str) -> PyResult<()> {
    if table(db, "ledger_broker_sync")?
        && !one(
            db,
            "SELECT 1 FROM ledger_broker_sync WHERE provider=?",
            provider,
        )?
        .is_none()
    {
        return Ok(());
    }
    if !db.getattr("in_transaction")?.is_truthy()? {
        begin(db)?;
    }
    db.call_method1(
        "execute",
        ("CREATE TABLE IF NOT EXISTS ledger_broker_sync(
        provider TEXT PRIMARY KEY, state TEXT NOT NULL, message TEXT NOT NULL,
        last_success TEXT, range_start TEXT, range_end TEXT)",),
    )?;
    db.call_method1(
        "execute",
        ("CREATE TABLE IF NOT EXISTS ledger_broker_accounts(
        provider TEXT NOT NULL, account TEXT NOT NULL, through TEXT, as_of TEXT NOT NULL,
        PRIMARY KEY(provider,account))",),
    )?;
    if provider == "opend" && table(db, "ledger_opend_sync")? {
        db.call_method1("execute", ("INSERT OR IGNORE INTO ledger_broker_sync
            SELECT 'opend',state,message,last_success,range_start,range_end FROM ledger_opend_sync WHERE singleton=1",))?;
        db.call_method1(
            "execute",
            ("INSERT OR IGNORE INTO ledger_broker_accounts
            SELECT 'opend',account,through,as_of FROM ledger_opend_accounts",),
        )?;
    }
    db.call_method1("execute", ("INSERT OR IGNORE INTO ledger_broker_sync(provider,state,message) VALUES(?,'idle','等待券商同步')", (provider,)))?;
    Ok(())
}

#[pyfunction]
pub fn archive_status<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    provider: &str,
    interval: i64,
) -> PyResult<Bound<'py, PyDict>> {
    archive_schema(db, provider)?;
    let row = one(
        db,
        "SELECT state,message,last_success FROM ledger_broker_sync WHERE provider=?",
        provider,
    )?;
    let out = PyDict::new(py);
    for key in ["state", "message", "last_success"] {
        out.set_item(key, row.get_item(key)?)?;
    }
    let rows = db.call_method1("execute", ("SELECT account,through,as_of FROM ledger_broker_accounts WHERE provider=? ORDER BY account", (provider,)))?;
    let accounts = PyList::empty(py);
    for row in rows.try_iter()? {
        accounts.append(py.get_type::<PyDict>().call1((row?,))?)?;
    }
    out.set_item("provider", provider)?;
    out.set_item("accounts", accounts)?;
    out.set_item("interval_seconds", interval)?;
    Ok(out)
}

// The HTTP adapter has already checked the dates. Compare pending bounds under
// the same write lock as the enqueue so competing requests cannot replace them.
#[pyfunction]
pub fn archive_enqueue(
    db: &Bound<'_, PyAny>,
    provider: &str,
    start: Option<&str>,
    end: Option<&str>,
) -> PyResult<bool> {
    begin(db)?;
    archive_schema(db, provider)?;
    let row = one(
        db,
        "SELECT state,range_start,range_end FROM ledger_broker_sync WHERE provider=?",
        provider,
    )?;
    let state = row.get_item("state")?;
    if state.eq("queued")? || state.eq("running")? {
        return Ok(start.is_none()
            || (row.get_item("range_start")?.eq(start)? && row.get_item("range_end")?.eq(end)?));
    }
    db.call_method1("execute", ("UPDATE ledger_broker_sync SET state='queued',message='等待同步',range_start=?,range_end=? WHERE provider=?", (start,end,provider)))?;
    Ok(true)
}

#[pyfunction]
pub fn archive_start<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    provider: &str,
    date: &Bound<'py, PyAny>,
) -> PyResult<Py<PyAny>> {
    begin(db)?;
    archive_schema(db, provider)?;
    let row = one(
        db,
        "SELECT range_start,range_end FROM ledger_broker_sync WHERE provider=?",
        provider,
    )?;
    let start = row.get_item("range_start")?;
    let bounds = if start.is_truthy()? {
        (
            date.call_method1("fromisoformat", (start,))?,
            date.call_method1("fromisoformat", (row.get_item("range_end")?,))?,
        )
            .into_pyobject(py)?
            .into_any()
            .unbind()
    } else {
        py.None()
    };
    db.call_method1("execute", ("UPDATE ledger_broker_sync SET state='running',message='正在读取券商持仓和成交' WHERE provider=?", (provider,)))?;
    Ok(bounds)
}

#[pyfunction]
pub fn archive_cursor<'py>(
    py: Python<'py>,
    db: &Bound<'py, PyAny>,
    provider: &str,
    account: &str,
) -> PyResult<Py<PyAny>> {
    let row = db
        .call_method1(
            "execute",
            (
                "SELECT through FROM ledger_broker_accounts WHERE provider=? AND account=?",
                (provider, account),
            ),
        )?
        .call_method0("fetchone")?;
    if row.is_none() {
        Ok(py.None())
    } else {
        Ok(row.get_item("through")?.unbind())
    }
}

#[pyfunction]
pub fn archive_checkpoint(
    db: &Bound<'_, PyAny>,
    provider: &str,
    account: &str,
    through: Option<&str>,
    stamp: &str,
) -> PyResult<()> {
    db.call_method1("execute",("INSERT INTO ledger_broker_accounts VALUES(?,?,?,?)
        ON CONFLICT(provider,account) DO UPDATE SET through=coalesce(excluded.through,through),as_of=excluded.as_of",(provider,account,through,stamp)))?;
    Ok(())
}

#[pyfunction]
pub fn archive_pause(db: &Bound<'_, PyAny>, provider: &str) -> PyResult<()> {
    db.call_method1("execute", ("UPDATE ledger_broker_sync SET state='queued',message='服务重启后继续同步' WHERE provider=?", (provider,)))?;
    Ok(())
}

#[pyfunction]
pub fn archive_finish(
    db: &Bound<'_, PyAny>,
    provider: &str,
    problems: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if problems.is_truthy()? {
        let message = PyString::new(db.py(), "；").call_method1("join", (problems,))?;
        db.call_method1("execute", ("UPDATE ledger_broker_sync SET state='error',message=?,range_start=NULL,range_end=NULL WHERE provider=?", (message,provider)))?;
    } else {
        let stamp = clock.call0()?.call_method0("isoformat")?;
        db.call_method1("execute", ("UPDATE ledger_broker_sync SET state='ready',message='同步完成',last_success=?,range_start=NULL,range_end=NULL WHERE provider=?", (stamp,provider)))?;
    }
    Ok(())
}

#[pyfunction]
pub fn archive_accounts<'py>(
    py: Python<'py>,
    broker: &Bound<'py, PyAny>,
    error: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let accounts = PyList::empty(py);
    for row in broker.call_method0("accounts")?.try_iter()? {
        let row = row?;
        if row.get_item("trd_env")?.eq("REAL")? {
            accounts.append(row.get_item("acc_id")?)?;
        }
    }
    for account in accounts.iter() {
        if !account.is_instance_of::<PyString>()
            || !account.call_method0("strip")?.is_truthy()?
            || !account.eq(account.call_method0("strip")?)?
        {
            return Err(crate::order_preview::denied(
                error,
                "券商账户编号须为完整字符串",
            ));
        }
    }
    if accounts.is_empty() {
        return Err(crate::order_preview::denied(
            error,
            "券商未返回可读取的美股实盘账户",
        ));
    }
    Ok(py
        .get_type::<PyDict>()
        .call_method1("fromkeys", (accounts,))?
        .downcast_into()?)
}

#[pyfunction]
pub fn archive_account(
    py: Python<'_>,
    worker: &Bound<'_, PyAny>,
    broker: &Bound<'_, PyAny>,
    account_id: &str,
    bounds: &Bound<'_, PyAny>,
    now: &Bound<'_, PyAny>,
    stopping: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let module = py.import("app.ledger_broker")?;
    let provider: String = worker.getattr("provider")?.extract()?;
    let name = if provider == "opend" {
        "OpenD"
    } else {
        &provider
    };
    let account = format!("{name}:REAL:{account_id}");
    let cursor = worker.call_method1("_cursor", (&account,))?;
    let today = now
        .call_method1("astimezone", (module.getattr("ET")?,))?
        .call_method0("date")?;
    let delta = module.getattr("timedelta")?;
    let chunk = delta.call1((89,))?;
    let explicit = bounds.is_truthy()?;
    let (mut start, end) = if explicit {
        (bounds.get_item(0)?, bounds.get_item(1)?)
    } else {
        let start = if cursor.is_truthy()? {
            module
                .getattr("date")?
                .call_method1("fromisoformat", (cursor,))?
                .sub(delta.call1((2,))?)?
        } else {
            today.sub(&chunk)?
        };
        (start, today)
    };
    let positions = broker.call_method1("archive_positions", (account_id,))?;
    let stamp = module
        .getattr("_utcnow")?
        .call0()?
        .call_method0("isoformat")?;
    while start.le(&end)? {
        if stopping.call_method0("is_set")?.is_truthy()? {
            return Err(PyErr::from_value(
                module.getattr("WorkerStopping")?.call0()?,
            ));
        }
        let chunk_end = start.add(&chunk)?;
        let last = if end.lt(&chunk_end)? {
            &end
        } else {
            &chunk_end
        };
        let fills = broker.call_method1("archive_fills", (account_id, &start, last, now))?;
        worker.call_method1(
            "ingest",
            (
                worker.getattr("connect")?,
                &account,
                &stamp,
                &positions,
                fills,
            ),
        )?;
        // Only a committed automatic import can advance its account cursor.
        let through = if explicit {
            py.None().into_bound(py)
        } else {
            last.call_method0("isoformat")?
        };
        worker.call_method1("_checkpoint", (&account, through, &stamp))?;
        start = last.add(delta.call1((1,))?)?;
        if start.le(&end)?
            && stopping
                .call_method1("wait", (module.getattr("REQUEST_GAP")?,))?
                .is_truthy()?
        {
            return Err(PyErr::from_value(
                module.getattr("WorkerStopping")?.call0()?,
            ));
        }
    }
    Ok(())
}

fn diagnostic(module: &Bound<'_, PyModule>, error: &PyErr) -> PyResult<String> {
    let py = module.py();
    let value = error.value(py);
    Ok(if value.is_instance(&module.getattr("ArchiveError")?)? {
        value.str()?.extract()?
    } else if value.is_instance(&module.getattr("BrokerRejected")?)? {
        "券商未接受查询，请检查登录、账户权限或查询频率".into()
    } else if error.is_instance_of::<pyo3::exceptions::PyValueError>(py)
        || value.is_instance(&module.getattr("HTTPException")?)?
    {
        "券商数据未通过归档校验，请核对券商记录".into()
    } else if value.is_instance(&module.getattr("sqlite3")?.getattr("Error")?)? {
        "归档数据库暂时无法读写".into()
    } else {
        "券商连接或归档失败，请检查服务状态".into()
    })
}

fn warn(module: &Bound<'_, PyModule>, message: &str, error: &PyErr) -> PyResult<()> {
    let kind = error.get_type(module.py()).getattr("__name__")?;
    module
        .getattr("log")?
        .call_method1("warning", (message, kind))?;
    Ok(())
}

#[pyfunction]
#[pyo3(signature=(worker,stopping=None))]
pub fn archive_once(
    py: Python<'_>,
    worker: &Bound<'_, PyAny>,
    stopping: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    if !worker.getattr("enabled")?.is_truthy()? {
        return Ok(());
    }
    let module = py.import("app.ledger_broker")?;
    let stopping = match stopping {
        Some(s) if s.is_truthy()? => s.clone(),
        _ => module.getattr("threading")?.call_method0("Event")?,
    };
    let bounds = worker.call_method1(
        "_journal",
        (module.getattr("archive_start")?, module.getattr("date")?),
    )?;
    let now = module.getattr("_utcnow")?.call0()?;
    let problems = PyList::empty(py);
    let mut broker = None;
    let run = (|| -> PyResult<()> {
        let opened = worker.call_method0("broker_factory")?;
        let broker = broker.insert(opened);
        let accounts = archive_accounts(py, broker, &module.getattr("ArchiveError")?)?;
        for account in accounts.keys().iter() {
            let result = (|| -> PyResult<()> {
                if stopping.call_method0("is_set")?.is_truthy()? {
                    return Err(PyErr::from_value(
                        module.getattr("WorkerStopping")?.call0()?,
                    ));
                }
                worker.call_method1("_account", (&*broker, &account, &bounds, &now, &stopping))?;
                Ok(())
            })();
            if let Err(error) = result {
                if error
                    .value(py)
                    .is_instance(&module.getattr("WorkerStopping")?)?
                    || !error.is_instance_of::<pyo3::exceptions::PyException>(py)
                {
                    return Err(error);
                }
                let id: String = account.extract()?;
                let tail = id
                    .chars()
                    .skip(id.chars().count().saturating_sub(4))
                    .collect::<String>();
                problems.append(format!("账户尾号 {tail}：{}", diagnostic(&module, &error)?))?;
                warn(&module, "Broker ledger account sync failed (%s)", &error)?;
            }
        }
        Ok(())
    })();
    let outcome = (|| -> PyResult<bool> {
        if let Err(error) = run {
            if error
                .value(py)
                .is_instance(&module.getattr("WorkerStopping")?)?
            {
                worker.call_method1("_journal", (module.getattr("archive_pause")?,))?;
                return Ok(false);
            }
            if !error.is_instance_of::<pyo3::exceptions::PyException>(py) {
                return Err(error);
            }
            problems.append(diagnostic(&module, &error)?)?;
            warn(&module, "Broker ledger sync failed (%s)", &error)?;
        }
        Ok(true)
    })();
    if let Some(broker) = broker.filter(|b| !b.is_none()) {
        if let Err(error) = broker.call_method0("close") {
            if !error.is_instance_of::<pyo3::exceptions::PyException>(py) {
                return Err(error);
            }
            warn(&module, "Closing Broker ledger context failed (%s)", &error)?;
        }
    }
    if outcome? {
        worker.call_method1(
            "_journal",
            (
                module.getattr("archive_finish")?,
                problems,
                module.getattr("_utcnow")?,
            ),
        )?;
    }
    Ok(())
}
