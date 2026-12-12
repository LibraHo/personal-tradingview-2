//! Registry commands shared by the strategy API and the signal worker.
//! Keep ephemeral authorizations in process and preserve adapted SQLite bindings on older stores.
use crate::{python_db::with_connection, strategy_store::StrategyDatabase};
use nas_market_storage::strategies as sql;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyclass(subclass, frozen)]
pub struct StrategyRegistry {
    #[pyo3(get)]
    path: String,
    #[pyo3(get)]
    arms: Py<PyDict>,
    #[pyo3(get)]
    db: Py<PyAny>,
    grants_revision: Py<PyDict>,
    gate: Py<PyAny>,
    driver: Py<StrategyDatabase>,
    host: Py<PyAny>,
}
impl StrategyRegistry {
    fn now<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        self.host.bind(py).getattr("time")?.call_method0("time")
    }
    fn dumps<'py>(&self, v: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = v.py();
        let kw = PyDict::new(py);
        kw.set_item("ensure_ascii", false)?;
        self.host
            .bind(py)
            .getattr("json")?
            .call_method("dumps", (v,), Some(&kw))
    }
    fn direct(&self, sid: &Obj<'_>, values: &[&Obj<'_>]) -> PyResult<bool> {
        if !sid.is_exact_instance_of::<PyString>() {
            return Ok(false);
        }
        let db = self.host.bind(sid.py()).getattr("sqlite3")?;
        let adapters = db.getattr("adapters")?;
        let protocol = db.getattr("PrepareProtocol")?;
        if adapters.contains((sid.get_type(), &protocol))? {
            return Ok(false);
        }
        for v in values {
            if !(v.is_exact_instance_of::<PyString>()
                || v.is_exact_instance_of::<PyFloat>()
                || (v.is_exact_instance_of::<PyInt>() && v.extract::<i64>().is_ok()))
                || adapters.contains((v.get_type(), &protocol))?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn records<'py>(
        &self,
        py: Python<'py>,
        kind: &str,
        sid: Option<&Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        if match sid {
            Some(id) => self.direct(id, &[])?,
            None => true,
        } {
            let records = self.driver.bind(py).call_method1("records", (kind, sid))?;
            if !records.is(&py.NotImplemented()) {
                return Ok(records);
            }
        }
        let query = match kind {
            "get" => sql::GET,
            "events" => sql::EVENTS,
            _ => sql::LIST_IDS,
        };
        with_connection(self.db.bind(py), |db| {
            let cursor = match sid {
                Some(id) => db.call_method1("execute", (query, (id,)))?,
                None => db.call_method1("execute", (query,))?,
            };
            let out = PyList::empty(py);
            let dict = py.import("builtins")?.getattr("dict")?;
            for r in cursor.try_iter()? {
                out.append(dict.call1((r?,))?)?;
            }
            Ok(out.into_any())
        })
    }
    fn append(
        &self,
        db: &Obj<'_>,
        sid: &Obj<'_>,
        time: &Obj<'_>,
        kind: &Obj<'_>,
        message: &Obj<'_>,
        payload: &Obj<'_>,
    ) -> PyResult<()> {
        db.call_method1(
            "execute",
            (sql::ADD_EVENT, (sid, time, kind, message, payload)),
        )?;
        db.call_method1("execute", (sql::PRUNE,))?;
        db.call_method1("execute", (sql::UPDATE_STATUS, (message, sid)))?;
        Ok(())
    }
}

#[pymethods]
impl StrategyRegistry {
    #[new]
    fn new(
        py: Python<'_>,
        path: String,
        driver: Py<StrategyDatabase>,
        db: Py<PyAny>,
        host: Py<PyAny>,
    ) -> PyResult<Self> {
        Ok(Self {
            path,
            driver,
            db,
            host,
            arms: PyDict::new(py).unbind(),
            grants_revision: PyDict::new(py).unbind(),
            gate: py.import("threading")?.call_method0("RLock")?.unbind(),
        })
    }

    fn revoke(&self, sid: &Obj<'_>) -> PyResult<()> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            self.grants_revision
                .bind(sid.py())
                .call_method1("pop", (sid, sid.py().None()))?;
            let arm = self
                .arms
                .bind(sid.py())
                .call_method1("pop", (sid, sid.py().None()))?;
            if arm.is_truthy()? {
                arm.set_item("cancelled", true)?;
            }
            Ok(())
        })
    }

    fn get<'py>(&self, sid: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            let py = sid.py();
            let rows = self.records(py, "get", Some(sid))?;
            if rows.is_empty()? {
                return Err(PyValueError::new_err("策略不存在"));
            }
            let row = rows.get_item(0)?.downcast_into::<PyDict>()?;
            let result = row.copy()?;
            result.set_item("enabled", row.as_any().get_item("enabled")?.is_truthy()?)?;
            result.set_item(
                "config",
                self.host
                    .bind(py)
                    .getattr("json")?
                    .call_method1("loads", (row.as_any().get_item("config")?,))?,
            )?;
            let mut summary = py.None().into_bound(py);
            if let Some(arm) = self.arms.bind(py).get_item(sid)? {
                if arm.is_truthy()? {
                    let revision = self.grants_revision.bind(py).get_item(sid)?;
                    let changed = match revision {
                        Some(revision) => revision.ne(row.as_any().get_item("revision")?)?,
                        None => false,
                    };
                    if changed || arm.get_item("expires")?.le(self.now(py)?)? {
                        self.revoke(sid)?;
                    } else {
                        let public = arm.downcast::<PyDict>()?.copy()?;
                        public.call_method1("pop", ("owner", py.None()))?;
                        summary = public.into_any();
                    }
                }
            }
            result.set_item("arm", summary)?;
            Ok(result)
        })
    }
    fn list<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for row in self.records(py, "ids", None)?.try_iter()? {
            out.append(self.get(&row?.get_item("id")?)?)?;
        }
        Ok(out)
    }
    fn save<'py>(&self, raw: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
        crate::python_db::with_manager(self.gate.bind(raw.py()), |_| {
            let py = raw.py();
            let cfg = self
                .host
                .bind(py)
                .call_method1("validate_strategy", (raw,))?;
            let mut sid = raw.call_method1("get", ("id",))?;
            let new = !sid.is_truthy()?;
            if new {
                if self.list(py)?.len() >= 16 {
                    return Err(PyValueError::new_err("最多保存 16 个策略"));
                }
                sid = self
                    .host
                    .bind(py)
                    .getattr("uuid")?
                    .call_method0("uuid4")?
                    .getattr("hex")?;
            } else {
                self.get(&sid)?;
            }
            self.revoke(&sid)?;
            let updated = self.now(py)?;
            let config = self.dumps(&cfg)?;
            let ok = if self.direct(&sid, &[&config, &updated])? {
                self.driver
                    .bind(py)
                    .call_method1("save", (&sid, &config, &updated, new))?
                    .is_truthy()?
            } else {
                with_connection(self.db.bind(py), |db| {
                    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
                    if new
                        && db
                            .call_method1("execute", (sql::COUNT,))?
                            .call_method0("fetchone")?
                            .get_item(0)?
                            .ge(16)?
                    {
                        return Ok(false);
                    }
                    db.call_method1(
                        "execute",
                        (sql::SAVE, (&sid, &config, "已保存 · 未监控", &updated)),
                    )?;
                    Ok(true)
                })?
            };
            if !ok {
                return Err(PyValueError::new_err("最多保存 16 个策略"));
            }
            self.get(&sid)
        })
    }
    #[pyo3(signature=(sid,enabled,baseline=None))]
    fn start<'py>(
        &self,
        sid: &Obj<'py>,
        enabled: &Obj<'py>,
        baseline: Option<&Obj<'py>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            let py = sid.py();
            self.get(sid)?;
            self.revoke(sid)?;
            let active = enabled.is_truthy()?;
            if active {
                let mut count = 0;
                for row in self.list(py)?.iter() {
                    if row.get_item("id")?.ne(sid)? && row.get_item("enabled")?.is_truthy()? {
                        count += 1;
                    }
                }
                if count >= 8 {
                    return Err(PyValueError::new_err("最多同时运行 8 个监控"));
                }
            }
            let value = py.import("builtins")?.call_method1("int", (enabled,))?;
            let stamp = match baseline {
                Some(b) if active && b.is_truthy()? => b.get_item("bar_time")?,
                _ => 0_i32.into_pyobject(py)?.into_any(),
            };
            let now = self.now(py)?;
            let ok = if self.direct(sid, &[&value, &stamp, &now])? {
                self.driver
                    .bind(py)
                    .call_method1("start", (sid, &value, &stamp, &now))?
                    .is_truthy()?
            } else {
                with_connection(self.db.bind(py), |db| {
                    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
                    if active
                        && db
                            .call_method1("execute", (sql::COUNT_ACTIVE, (sid,)))?
                            .call_method0("fetchone")?
                            .get_item(0)?
                            .ge(8)?
                    {
                        return Ok(false);
                    }
                    let status = if active {
                        "监控中 · 仅记录信号"
                    } else {
                        "已暂停"
                    };
                    db.call_method1("execute", (sql::START, (&value, &stamp, status, &now, sid)))?;
                    Ok(true)
                })?
            };
            if !ok {
                return Err(PyValueError::new_err("最多同时运行 8 个监控"));
            }
            self.get(sid)
        })
    }
    fn delete(&self, sid: &Obj<'_>) -> PyResult<()> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            self.get(sid)?;
            self.revoke(sid)?;
            let py = sid.py();
            if self.direct(sid, &[])? {
                self.driver.bind(py).call_method1("delete", (sid,))?;
            } else {
                with_connection(self.db.bind(py), |db| {
                    for query in [sql::DELETE, sql::DELETE_EVENTS] {
                        db.call_method1("execute", (query, (sid,)))?;
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })
    }
    #[pyo3(signature=(sid,kind,message,detail=None))]
    fn event(
        &self,
        sid: &Obj<'_>,
        kind: &Obj<'_>,
        message: &Obj<'_>,
        detail: Option<&Obj<'_>>,
    ) -> PyResult<()> {
        let py = sid.py();
        let now = self.now(py)?;
        let data = match detail {
            Some(v) if v.is_truthy()? => v.clone(),
            _ => PyDict::new(py).into_any(),
        };
        let payload = self.dumps(&data)?;
        if self.direct(sid, &[&now, kind, message, &payload])?
            && kind.is_exact_instance_of::<PyString>()
            && message.is_exact_instance_of::<PyString>()
        {
            self.driver
                .bind(py)
                .call_method1("event", (sid, now, kind, message, payload))?;
            Ok(())
        } else {
            with_connection(self.db.bind(py), |db| {
                self.append(db, sid, &now, kind, message, &payload)
            })
        }
    }

    fn events<'py>(&self, sid: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
        let py = sid.py();
        self.get(sid)?;
        let rows = self.records(py, "events", Some(sid))?;
        let loads = self.host.bind(py).getattr("json")?.getattr("loads")?;
        let out = PyList::empty(py);
        for row in rows.try_iter()? {
            let r = row?.downcast_into::<PyDict>()?;
            r.set_item("detail", loads.call1((r.as_any().get_item("detail")?,))?)?;
            out.append(r)?;
        }
        Ok(out)
    }

    #[pyo3(signature=(sid,bar_time,missed=false,revision=None))]
    fn claim(
        &self,
        sid: &Obj<'_>,
        bar_time: &Obj<'_>,
        missed: bool,
        revision: Option<&Obj<'_>>,
    ) -> PyResult<bool> {
        let py = sid.py();
        let detail = PyDict::new(py);
        detail.set_item("bar_time", bar_time)?;
        let skipped = if missed {
            Some((self.now(py)?, self.dumps(detail.as_any())?))
        } else {
            None
        };
        let direct = self.direct(sid, &[bar_time])?
            && match revision {
                Some(v) => self.direct(sid, &[v])?,
                None => true,
            }
            && match &skipped {
                Some((t, s)) => self.direct(sid, &[t, s])?,
                None => true,
            };
        if direct {
            return self
                .driver
                .bind(py)
                .call_method1("claim", (sid, bar_time, revision, skipped))?
                .is_truthy();
        }
        with_connection(self.db.bind(py), |db| {
            let args = match revision {
                Some(rev) => (bar_time, sid, bar_time, rev).into_pyobject(py)?,
                None => (bar_time, sid, bar_time).into_pyobject(py)?,
            };
            let changed = db
                .call_method1(
                    "execute",
                    (
                        if revision.is_some() {
                            sql::CLAIM_REVISION
                        } else {
                            sql::CLAIM
                        },
                        args,
                    ),
                )?
                .getattr("rowcount")?
                .is_truthy()?;
            if let Some((t, s)) = &skipped {
                if changed {
                    self.append(
                        db,
                        sid,
                        t,
                        &PyString::new(py, "SKIPPED").into_any(),
                        &PyString::new(py, "已跳过断线期间的历史信号，不补单").into_any(),
                        s,
                    )?;
                }
            }
            Ok(changed)
        })
    }

    fn arm(
        &self,
        sid: &Obj<'_>,
        owner: &Obj<'_>,
        acc: &Obj<'_>,
        env: &Obj<'_>,
        expires: &Obj<'_>,
    ) -> PyResult<()> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            let py = sid.py();
            let current = self.get(sid)?;
            if !current.as_any().get_item("enabled")?.is_truthy()? {
                return Err(PyValueError::new_err("请先启动监控"));
            }
            let arm = PyDict::new(py);
            for (k, v) in [
                ("owner", owner),
                ("acc_id", acc),
                ("env", env),
                ("expires", expires),
            ] {
                arm.set_item(k, v)?;
            }
            arm.set_item("executions", 0)?;
            self.event(
                sid,
                &PyString::new(py, "ARMED").into_any(),
                &PyString::new(py, "已启用限时自动执行；关闭网页仍继续，至授权到期").into_any(),
                None,
            )?;
            self.revoke(sid)?;
            self.grants_revision
                .bind(py)
                .set_item(sid, current.as_any().get_item("revision")?)?;
            self.arms.bind(py).set_item(sid, arm)
        })
    }
    fn disarm(&self, sid: &Obj<'_>) -> PyResult<()> {
        crate::python_db::with_manager(self.gate.bind(sid.py()), |_| {
            self.get(sid)?;
            self.revoke(sid)?;
            let py = sid.py();
            self.event(
                sid,
                &PyString::new(py, "DISARMED").into_any(),
                &PyString::new(py, "自动执行已关闭，继续仅监控").into_any(),
                None,
            )
        })
    }
    fn disarm_all(&self, py: Python<'_>) -> PyResult<()> {
        crate::python_db::with_manager(self.gate.bind(py), |_| {
            for key in self.arms.bind(py).keys().iter() {
                self.disarm(&key)?;
            }
            Ok(())
        })
    }
}
