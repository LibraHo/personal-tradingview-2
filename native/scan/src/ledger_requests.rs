//! Request coordinator for embedded callers and V1 bodies requiring the
//! compatibility decoder. A successful or rejected direct write is final.
use crate::{
    ledger_input::{ledger_manual_fields, ledger_plan_fields, ledger_validate_symbol},
    python_db::with_connection,
    settings::http_error,
};
use pyo3::{prelude::*, types::PyDict};
type Obj<'py> = Bound<'py, PyAny>;

#[pyclass(frozen)]
pub struct LedgerRequests {
    host: Py<PyAny>,
    connect: Py<PyAny>,
    read_path: Py<PyAny>,
    error: Py<PyAny>,
}

// A direct import may reserve an ID before discovering a legacy row. If that
// transaction rolls back, the embedded path must return the same ID.
#[pyclass]
struct FillId {
    factory: Py<PyAny>,
    value: Option<Py<PyAny>>,
}
#[pymethods]
impl FillId {
    fn __call__(&mut self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        if let Some(id) = &self.value {
            return Ok(id.clone_ref(py));
        }
        let id = self.factory.call0(py)?;
        self.value = Some(id.clone_ref(py));
        Ok(id)
    }
}
impl LedgerRequests {
    fn connection<'py>(
        &self,
        py: Python<'py>,
        op: impl FnOnce(&Obj<'py>, &Obj<'py>, &Obj<'py>) -> PyResult<Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        let host = self.host.bind(py);
        let read = self.read_path.bind(py);
        with_connection(self.connect.bind(py), |db| {
            host.call_method1("schema", (db,))?;
            let path = if read.is_truthy()? {
                read.call1((db,))?
            } else {
                py.None().into_bound(py)
            };
            op(host, db, &path)
        })
    }
    fn write<'py>(
        &self,
        py: Python<'py>,
        direct: impl FnOnce(&Obj<'py>, &Obj<'py>, &Obj<'py>) -> PyResult<Option<Obj<'py>>>,
        embedded: impl FnOnce(&Obj<'py>, &Obj<'py>) -> PyResult<Obj<'py>>,
    ) -> PyResult<Obj<'py>> {
        self.connection(py, |host, db, path| {
            if !path.is_none() {
                if let Some(result) = direct(host, path, self.error.bind(py))? {
                    let (status, raw): (u16, String) = result.extract()?;
                    match status {
                        200 => return host.getattr("json")?.call_method1("loads", (raw,)),
                        0 => (),
                        _ => return Err(http_error(py, status, Some(&raw))),
                    }
                }
            }
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            embedded(host, db)
        })
    }
}

#[pymethods]
impl LedgerRequests {
    #[new]
    fn new(host: Py<PyAny>, connect: Py<PyAny>, read_path: Py<PyAny>, error: Py<PyAny>) -> Self {
        Self {
            host,
            connect,
            read_path,
            error,
        }
    }
    fn book<'py>(
        &self,
        market: &str,
        symbol: &Obj<'py>,
        limit: usize,
        offset: &Obj<'py>,
        kind: &Obj<'py>,
    ) -> PyResult<Obj<'py>> {
        let py = offset.py();
        self.connection(py, |host, db, path| {
            if !path.is_none() && offset.le(i64::MAX)? {
                if symbol.is_truthy()? {
                    ledger_validate_symbol(py, &symbol.extract::<String>()?, market)?;
                }
                let query = PyDict::new(py);
                query.set_item("symbol", symbol)?;
                query.set_item("kind", kind)?;
                query.set_item("limit", limit)?;
                query.set_item("offset", offset)?;
                let result = host.call_method("native_book", (path, market), Some(&query))?;
                if !result.is_none() {
                    return Ok(result);
                }
            }
            db.call_method1("execute", ("BEGIN",))?;
            host.call_method1("get_book", (db, market, symbol, limit, offset, kind))
        })
    }
    #[pyo3(signature=(market,id,kind,**params))]
    fn detail<'py>(
        &self,
        py: Python<'py>,
        market: &str,
        id: &str,
        kind: &str,
        params: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Obj<'py>> {
        self.connection(py, |host, db, path| {
            host.call_method("read_record", (db, path, market, id, kind), params)
        })
    }
    fn plan<'py>(&self, market: &str, id: &Obj<'py>, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = body.py();
        let fields = if body.is_none() {
            py.None().into_bound(py)
        } else {
            ledger_plan_fields(market, body)?
        };
        self.write(
            py,
            |host, path, error| {
                if body.is_none() {
                    return host
                        .call_method1("_native_delete_plan", (path, market, id, error))
                        .map(Some);
                }
                let revision = if id.is_none() {
                    0_i64.into_pyobject(py)?.into_any()
                } else {
                    body.getattr("revision")?
                };
                if revision.ge(i64::MAX)? {
                    return Ok(None);
                }
                let key = body.getattr("request_id")?;
                let fingerprint = if key.is_truthy()? {
                    let input = fields.call_method0("copy")?;
                    if id.is_truthy()? {
                        input.set_item("revision", &revision)?;
                        input.set_item("id", id)?;
                    }
                    host.call_method1("digest", (input,))?
                } else {
                    "".into_pyobject(py)?.into_any()
                };
                host.call_method1(
                    "_native_save_plan",
                    (
                        path,
                        market,
                        id,
                        revision,
                        key,
                        fingerprint,
                        host.call_method1("dump", (&fields,))?,
                        host.getattr("uuid")?.getattr("uuid4")?,
                        host.getattr("now")?,
                        host.getattr("canonical_json")?,
                        error,
                    ),
                )
                .map(Some)
            },
            |host, db| {
                if body.is_none() {
                    host.call_method1("delete_plan", (db, market, id))
                } else {
                    host.call_method1("save_plan", (db, market, id, body, &fields))
                }
            },
        )
    }
    fn link<'py>(
        &self,
        market: &str,
        id: &str,
        fill: &str,
        body: &Obj<'py>,
        unlink: bool,
    ) -> PyResult<Obj<'py>> {
        self.write(
            body.py(),
            |host, path, error| {
                let revision = body.getattr("revision")?;
                if revision.ge(i64::MAX)? {
                    return Ok(None);
                }
                host.call_method1(
                    "_native_link_fill",
                    (
                        path,
                        market,
                        id,
                        fill,
                        revision,
                        unlink,
                        host.getattr("canonical_json")?,
                        error,
                    ),
                )
                .map(Some)
            },
            |host, db| host.call_method1("link_plan_fill", (db, market, id, fill, body, unlink)),
        )
    }
    fn manual<'py>(&self, market: &str, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = body.py();
        let host = self.host.bind(py);
        let (fields, payload) = ledger_manual_fields(market, body, host)?;
        let id = Bound::new(
            py,
            FillId {
                factory: host.getattr("uuid")?.getattr("uuid4")?.unbind(),
                value: None,
            },
        )?;
        self.write(
            py,
            |host, path, error| {
                host.call_method1(
                    "_native_manual_fill",
                    (
                        path,
                        market,
                        host.call_method1("dump", (&fields,))?,
                        body.getattr("account")?,
                        body.getattr("broker_id")?,
                        body.getattr("plan_id")?,
                        body.getattr("source")?,
                        body.getattr("request_id")?,
                        host.call_method1("digest", (&payload,))?,
                        &id,
                        host.getattr("canonical_json")?,
                        error,
                    ),
                )
                .map(Some)
            },
            |host, db| {
                let record =
                    host.call_method1("save_manual", (db, market, body, (&fields, &payload), &id))?;
                host.call_method1("fill_view", (db, record))
            },
        )
    }
    fn review<'py>(&self, market: &str, id: &str, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.write(
            body.py(),
            |host, path, error| {
                let fields = body.call_method0("model_dump")?;
                let explicit = body.getattr("model_fields_set")?;
                for name in ["group_ids", "plan_id"] {
                    if !explicit.contains(name)? {
                        fields.del_item(name)?;
                    }
                }
                host.call_method1(
                    "_native_group_review",
                    (
                        path,
                        market,
                        id,
                        host.call_method1("dump", (fields,))?,
                        host.getattr("canonical_json")?,
                        error,
                    ),
                )
                .map(Some)
            },
            |host, db| host.call_method1("save_review", (db, market, id, body)),
        )
    }
    fn reconcile<'py>(&self, market: &str, body: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.write(
            body.py(),
            |host, path, error| {
                host.call_method1(
                    "_native_reconcile",
                    (
                        path,
                        market,
                        body.getattr("manual_id")?,
                        body.getattr("broker_fill_id")?,
                        host.getattr("canonical_json")?,
                        error,
                    ),
                )
                .map(Some)
            },
            |host, db| host.call_method1("reconcile", (db, market, body)),
        )
    }
}
