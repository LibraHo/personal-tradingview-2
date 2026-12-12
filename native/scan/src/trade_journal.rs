//! Operations and post-fill plans share a reservation transaction. Use the
//! file store where possible and honor caller-owned SQLite connections otherwise.
use crate::{order_preview::denied, protection, python_db::with_connection};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;
const PENDING: &str = "SELECT payload FROM operations WHERE state IN ('UNKNOWN','SENDING')";

#[pyclass(subclass)]
pub struct TradeJournal;

fn store<'py>(engine: &Obj<'py>, eligible: bool) -> PyResult<Obj<'py>> {
    if eligible && engine.hasattr("_log_store")? {
        engine.call_method0("_log_store")
    } else {
        Ok(engine.py().None().into_bound(engine.py()))
    }
}

fn standard(engine: &Obj<'_>, method: &str) -> PyResult<bool> {
    Ok(!engine.getattr("__dict__")?.contains(method)?
        && engine
            .get_type()
            .getattr(method)?
            .is(&engine.py().get_type::<TradeJournal>().getattr(method)?))
}

fn check_rows(db: &Obj<'_>, check: &Obj<'_>) -> PyResult<()> {
    let payloads = PyList::empty(db.py());
    for row in db.call_method1("execute", (PENDING,))?.try_iter()? {
        payloads.append(row?.get_item(0)?)?;
    }
    check.call1((payloads,))?;
    Ok(())
}

fn save_plan(db: &Obj<'_>, id: &Obj<'_>, data: &Obj<'_>) -> PyResult<()> {
    db.call_method1(
        "execute",
        ("INSERT OR REPLACE INTO protection VALUES (?,?)", (id, data)),
    )?;
    Ok(())
}

#[pymethods]
impl TradeJournal {
    #[new]
    #[pyo3(signature=(*_args,**_kwargs))]
    fn new(_args: &Bound<'_, PyTuple>, _kwargs: Option<&Bound<'_, PyDict>>) -> Self {
        Self
    }

    fn _initialize_log(slf: &Bound<'_, Self>) -> PyResult<()> {
        let source = slf.getattr("config")?.getattr("source_id")?;
        let kw = PyDict::new(slf.py());
        kw.set_item("create", true)?;
        let log = slf.call_method("_log_store", (), Some(&kw))?;
        if !log.is_none() && source.is_exact_instance_of::<PyString>() {
            log.call_method1("initialize", (source,))?;
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |db| {
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            let legacy = db
                .call_method1(
                    "execute",
                    ("SELECT 1 FROM sqlite_master WHERE type='table' AND name='operations'",),
                )?
                .call_method0("fetchone")?;
            db.call_method1("execute",("CREATE TABLE IF NOT EXISTS broker_identity (singleton INTEGER PRIMARY KEY CHECK(singleton=1), source TEXT NOT NULL)",))?;
            let identity = db
                .call_method1(
                    "execute",
                    ("SELECT source FROM broker_identity WHERE singleton=1",),
                )?
                .call_method0("fetchone")?;
            if identity.is_none() {
                if legacy.is_truthy()? && source.ne("opend")? {
                    return Err(PyValueError::new_err(
                        "旧交易数据库属于 OpenD，其他券商需要独立的数据库",
                    ));
                }
                db.call_method1(
                    "execute",
                    ("INSERT INTO broker_identity VALUES(1,?)", (source,)),
                )?;
            } else if identity.get_item(0)?.ne(source)? {
                return Err(PyValueError::new_err("交易数据库属于另一券商"));
            }
            for sql in ["CREATE TABLE IF NOT EXISTS operations (id TEXT PRIMARY KEY, owner TEXT, kind TEXT, payload TEXT, state TEXT, result TEXT, created REAL)",
                "CREATE TABLE IF NOT EXISTS preferences (key TEXT PRIMARY KEY, value TEXT)",
                "UPDATE operations SET state='UNKNOWN' WHERE state='SENDING'"]{
                db.call_method1("execute",(sql,))?;
            }
            Ok(())
        })
    }

    fn operation<'py>(slf: &Bound<'py, Self>, op_id: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let log = store(slf.as_any(), op_id.is_exact_instance_of::<PyString>())?;
        if !log.is_none() {
            return log.call_method1("operation", (op_id,));
        }
        let row = with_connection(&slf.getattr("db")?, |db| {
            db.call_method1("execute", ("SELECT * FROM operations WHERE id=?", (op_id,)))?
                .call_method0("fetchone")
        })?;
        if !row.is_truthy()? {
            return Ok(py.None().into_bound(py));
        }
        let result = py.get_type::<PyDict>().call1((&row,))?;
        let decode = py.import("json")?.getattr("loads")?;
        result.set_item("payload", decode.call1((row.get_item("payload")?,))?)?;
        let raw = row.get_item("result")?;
        result.set_item(
            "result",
            if raw.is_truthy()? {
                decode.call1((raw,))?
            } else {
                py.None().into_bound(py)
            },
        )?;
        Ok(result)
    }

    fn journal<'py>(slf: &Bound<'py, Self>, acc: &Obj<'py>, env: &Obj<'py>) -> PyResult<Obj<'py>> {
        slf.call_method1("account", (acc, env))?;
        let log = store(
            slf.as_any(),
            env.is_exact_instance_of::<PyString>() && standard(slf.as_any(), "operation")?,
        )?;
        let account = acc.str()?;
        if !log.is_none() {
            return log.call_method1("journal", (account, env));
        }
        let rows = with_connection(&slf.getattr("db")?, |db| {
            db.call_method1("execute",("SELECT id FROM operations ORDER BY (state IN ('UNKNOWN','SENDING')) DESC, created DESC LIMIT 100",))?.call_method0("fetchall")
        })?;
        let out = PyList::empty(slf.py());
        for row in rows.try_iter()? {
            let op = slf.call_method1("operation", (row?.get_item("id")?,))?;
            let payload = op.get_item("payload")?;
            if payload.get_item("acc_id")?.eq(&account)? && payload.get_item("env")?.eq(env)? {
                out.append(op)?;
            }
        }
        Ok(out.into_any())
    }

    fn _previous_operation<'py>(
        slf: &Bound<'py, Self>,
        op_id: &Obj<'py>,
        owner: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let previous = slf.call_method1("operation", (op_id,))?;
        if previous.is_truthy()? && previous.get_item("owner")?.ne(owner)? {
            return Err(denied(
                &slf.py().import("app.trading")?.getattr("TradeError")?,
                "此操作属于另一登录会话",
            ));
        }
        Ok(previous)
    }

    #[pyo3(signature=(op_id,state,result=None))]
    fn _settle_operation(
        slf: &Bound<'_, Self>,
        op_id: &Obj<'_>,
        state: &str,
        result: Option<&Obj<'_>>,
    ) -> PyResult<()> {
        let log = store(slf.as_any(), op_id.is_exact_instance_of::<PyString>())?;
        let payload = if state == "MANUALLY_REVIEWED" {
            None
        } else {
            Some(slf.py().import("json")?.call_method1("dumps", (result,))?)
        };
        if !log.is_none() {
            log.call_method1("settle", (op_id, state, payload))?;
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |db| {
            if let Some(payload) = payload {
                db.call_method1("execute",("UPDATE operations SET state=?,result=? WHERE id=? AND state IN ('SENDING','UNKNOWN')",(state,payload,op_id)))?;
            } else {
                db.call_method1(
                    "execute",
                    (
                        "UPDATE operations SET state=? WHERE id=? AND state='UNKNOWN'",
                        (state, op_id),
                    ),
                )?;
            }
            Ok(())
        })
    }

    fn _check_pending_operations(
        slf: &Bound<'_, Self>,
        store: &Obj<'_>,
        check_pending: &Obj<'_>,
    ) -> PyResult<()> {
        if !store.is_none() {
            check_pending.call1((store.call_method0("pending")?,))?;
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |db| check_rows(db, check_pending))
    }

    fn _reserve_operation(
        slf: &Bound<'_, Self>,
        store: &Obj<'_>,
        owner: &Obj<'_>,
        op_id: &Obj<'_>,
        kind: &Obj<'_>,
        order: &Obj<'_>,
        payload: &Obj<'_>,
        created: &Obj<'_>,
        check_pending: &Obj<'_>,
    ) -> PyResult<bool> {
        if !store.is_none()
            && standard(slf.as_any(), "create_protection")?
            && standard(slf.as_any(), "save_protection")?
        {
            let plan = slf.call_method1("protection_record", (op_id, owner, order))?;
            let data = if plan.is_none() {
                None
            } else {
                Some(slf.py().import("json")?.call_method1("dumps", (plan,))?)
            };
            return store
                .call_method1(
                    "reserve",
                    (op_id, owner, kind, payload, created, check_pending, data),
                )?
                .extract();
        }
        with_connection(&slf.getattr("db")?, |db| {
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            let existing = db
                .call_method1("execute", ("SELECT 1 FROM operations WHERE id=?", (op_id,)))?
                .call_method0("fetchone")?;
            if !existing.is_none() {
                return Ok(false);
            }
            check_rows(db, check_pending)?;
            db.call_method1("execute",("INSERT INTO operations (id,owner,kind,payload,state,result,created) VALUES (?,?,?,?,?,?,?)",
                (op_id,owner,kind,payload,"SENDING",slf.py().None(),created)))?;
            slf.call_method1("create_protection", (op_id, owner, order, db))?;
            Ok(true)
        })
    }

    fn _preset_row<'py>(slf: &Bound<'py, Self>, encoded: &Obj<'py>) -> PyResult<Obj<'py>> {
        with_connection(&slf.getattr("db")?, |db| {
            if !encoded.is_none() {
                db.call_method1(
                    "execute",
                    (
                        "INSERT OR REPLACE INTO preferences VALUES (?,?)",
                        ("presets", encoded),
                    ),
                )?;
            }
            db.call_method1(
                "execute",
                ("SELECT value FROM preferences WHERE key=?", ("presets",)),
            )?
            .call_method0("fetchone")
        })
    }

    fn init_protection(slf: &Bound<'_, Self>) -> PyResult<()> {
        let log = store(slf.as_any(), true)?;
        if !log.is_none() {
            log.call_method0("recover_plans")?;
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |db| {
            db.call_method1(
                "execute",
                ("CREATE TABLE IF NOT EXISTS protection (id TEXT PRIMARY KEY, data TEXT)",),
            )?;
            let rows = db
                .call_method1("execute", ("SELECT id,data FROM protection",))?
                .call_method0("fetchall")?;
            let json = slf.py().import("json")?;
            for row in rows.try_iter()? {
                let row = row?;
                let plan = json.call_method1("loads", (row.get_item("data")?,))?;
                if plan.get_item("state")?.eq("WAITING")? {
                    plan.set_item("state", "PAUSED")?;
                    plan.set_item("message", "服务已重启，请核对买单和止损后重新启用跟进")?;
                    db.call_method1(
                        "execute",
                        (
                            "UPDATE protection SET data=? WHERE id=?",
                            (json.call_method1("dumps", (plan,))?, row.get_item("id")?),
                        ),
                    )?;
                }
            }
            Ok(())
        })
    }

    #[pyo3(signature=(p,db=None))]
    fn save_protection(slf: &Bound<'_, Self>, p: &Obj<'_>, db: Option<&Obj<'_>>) -> PyResult<()> {
        let id = p.get_item("id")?;
        let data = slf.py().import("json")?.call_method1("dumps", (p,))?;
        if let Some(conn) = db {
            return save_plan(conn, &id, &data);
        }
        let log = store(slf.as_any(), id.is_exact_instance_of::<PyString>())?;
        if !log.is_none() {
            log.call_method1("save_plan", (id, data))?;
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |conn| save_plan(conn, &id, &data))
    }

    #[pyo3(signature=(acc=None,env=None))]
    fn protections<'py>(
        slf: &Bound<'py, Self>,
        acc: Option<&Obj<'py>>,
        env: Option<&Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        let log = store(
            slf.as_any(),
            acc.is_none_or(|a| a.is_exact_instance_of::<PyString>()),
        )?;
        if !log.is_none() {
            return log.call_method1("plans", (acc, env));
        }
        let rows = with_connection(&slf.getattr("db")?, |db| {
            db.call_method1(
                "execute",
                ("SELECT data FROM protection ORDER BY rowid DESC",),
            )?
            .call_method0("fetchall")
        })?;
        let result = PyList::empty(slf.py());
        let decode = slf.py().import("json")?.getattr("loads")?;
        for row in rows.try_iter()? {
            let plan = decode.call1((row?.get_item(0)?,))?;
            if !plan.is_truthy()? {
                continue;
            }
            if let Some(account) = acc {
                if plan.get_item("acc_id")?.ne(account.str()?)? || plan.get_item("env")?.ne(env)? {
                    continue;
                }
            }
            result.append(plan)?;
        }
        Ok(result.into_any())
    }

    fn protection_record<'py>(
        slf: &Bound<'py, Self>,
        op_id: &Obj<'py>,
        owner: &Obj<'py>,
        order: &Obj<'py>,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        protection::protection_record(slf.py(), op_id, owner, order)
    }
    fn create_protection(
        slf: &Bound<'_, Self>,
        op_id: &Obj<'_>,
        owner: &Obj<'_>,
        order: &Obj<'_>,
        db: &Obj<'_>,
    ) -> PyResult<()> {
        let plan = slf.call_method1("protection_record", (op_id, owner, order))?;
        if !plan.is_none() {
            slf.call_method1("save_protection", (plan, db))?;
        }
        Ok(())
    }
    fn pause_protections(slf: &Bound<'_, Self>, message: &Obj<'_>) -> PyResult<()> {
        protection::pause_protections(slf.as_any(), message)
    }
    fn resume_protection<'py>(
        slf: &Bound<'py, Self>,
        owner: &Obj<'py>,
        plan_id: &Obj<'py>,
    ) -> PyResult<Bound<'py, PyDict>> {
        protection::resume_protection(slf.as_any(), owner, plan_id)
    }
    fn verify_prior_stops(
        slf: &Bound<'_, Self>,
        children: &Obj<'_>,
        broker_orders: &Obj<'_>,
    ) -> PyResult<()> {
        if !children.is_truthy()? {
            return Ok(());
        }
        with_connection(&slf.getattr("db")?, |db| {
            protection::verify_prior_stops(children, broker_orders, db)
        })
    }
    fn protection_tick(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        protection::protection_tick(
            slf.as_any(),
            &py.import("app.trading")?.getattr("ACTIVE")?,
            &py.import("uuid")?.getattr("uuid4")?,
        )
    }
}
