//! One account import owns the snapshot, execution stream and allocated IDs.
//! A legacy row can force replay on the caller's connection. Reuse every ID
//! allocated before that rollback, in order, without consuming a second UUID.
use crate::{
    ledger_import::{ledger_embedded_executions, ledger_embedded_positions},
    ledger_input::{ledger_snapshot_rows, ledger_trade_fields},
    python_db::with_connection,
    settings::http_error,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};
use std::collections::VecDeque;
type Obj<'py> = Bound<'py, PyAny>;

pub(super) fn classify<'py>(
    host: &Obj<'py>,
    raw: &Obj<'py>,
) -> PyResult<(Obj<'py>, String, Obj<'py>)> {
    if raw
        .call_method1("get", ("broker_status",))?
        .eq("CANCELLED")?
    {
        let args = PyDict::new(host.py());
        args.set_item("broker_id", raw.call_method1("get", ("broker_id",))?)?;
        let item = host.getattr("Cancelled")?.call((), Some(&args))?;
        return Ok((
            item.getattr("broker_id")?,
            "CANCELLED".into(),
            host.py().None().into_bound(host.py()),
        ));
    }
    let item = host
        .getattr("BrokerFill")?
        .call_method1("model_validate", (raw,))?;
    item.call_method1("check", ("US",))?;
    Ok((
        item.getattr("broker_id")?,
        item.getattr("broker_status")?.extract()?,
        item,
    ))
}

#[pyclass]
struct Callbacks {
    host: Py<PyAny>,
    uuid: Py<PyAny>,
    reserved: VecDeque<Py<PyAny>>,
}

#[pymethods]
impl Callbacks {
    fn reserve(&mut self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let id = self.uuid.call0(py)?;
        self.reserved.push_back(id.clone_ref(py));
        Ok(id)
    }
    fn allocate(&mut self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.reserved
            .pop_front()
            .map_or_else(|| self.uuid.call0(py), Ok)
    }
    fn classify<'py>(&self, raw: &Obj<'py>) -> PyResult<(Obj<'py>, String, Obj<'py>)> {
        classify(self.host.bind(raw.py()), raw)
    }
    fn encode<'py>(&self, item: &Obj<'py>) -> PyResult<Obj<'py>> {
        let host = self.host.bind(item.py());
        host.call_method1("dump", (ledger_trade_fields(item, host)?,))
    }
}

struct Batch<'a, 'py> {
    host: &'a Obj<'py>,
    market: &'a str,
    body: &'a Obj<'py>,
    source: Obj<'py>,
    error: &'a Obj<'py>,
    // Broker callbacks retain the original account for cancellation and lookup.
    broker: Option<(&'a Obj<'py>, &'a Obj<'py>)>,
}
impl<'py> Batch<'_, 'py> {
    fn save(&self, db: &Obj<'py>, path: Obj<'py>) -> PyResult<Obj<'py>> {
        let py = db.py();
        let host = self.host;
        let source = &self.source;
        let market = self.market;
        let complete = self.body.getattr("complete")?.is_truthy()?;
        let callbacks = Bound::new(
            py,
            Callbacks {
                host: host.clone().unbind(),
                uuid: host.getattr("uuid")?.getattr("uuid4")?.unbind(),
                reserved: VecDeque::new(),
            },
        )?;
        let direct = !path.is_none()
            && match self.broker {
                Some((account, fills)) => {
                    fills.is_exact_instance_of::<PyList>()
                        && account.eq(self.body.getattr("account")?)?
                }
                None => true,
            };
        if !direct {
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        }
        let (at, account, rows) = ledger_snapshot_rows(market, self.body, source, host)?;
        let fingerprint = if self.broker.is_some() {
            py.None().into_bound(py)
        } else {
            let values = PyList::empty(py);
            values.append(&at)?;
            values.append(complete)?;
            values.append(source)?;
            values.append(&rows)?;
            host.call_method1("digest", (values,))?
        };
        if direct {
            let timeout = db
                .call_method1("execute", ("PRAGMA busy_timeout",))?
                .call_method0("fetchone")?
                .get_item(0)?;
            let entries = PyList::empty(py);
            for (code, row) in rows.iter() {
                entries.append((
                    code,
                    row.get_item("symbol")?,
                    host.call_method1("dump", (row,))?,
                ))?;
            }
            let executions = self
                .broker
                .map(|(_, fills)| fills.clone())
                .unwrap_or_else(|| PyList::empty(py).into_any());
            let args = PyTuple::new(
                py,
                [
                    path,
                    market.into_pyobject(py)?.into_any(),
                    account.clone(),
                    at.clone(),
                    self.body.getattr("complete")?,
                    source.clone(),
                    entries.into_any(),
                    fingerprint.clone(),
                    timeout,
                    executions,
                    callbacks.getattr("classify")?,
                    callbacks.getattr("encode")?,
                    callbacks.getattr("reserve")?,
                    host.getattr("canonical_json")?,
                    self.error.clone(),
                ],
            )?;
            let (status, raw): (u16, String) =
                host.call_method1("_native_archive", args)?.extract()?;
            match status {
                200 => return host.getattr("json")?.call_method1("loads", (raw,)),
                0 => db.call_method1("execute", ("BEGIN IMMEDIATE",))?,
                _ => return Err(http_error(py, status, Some(&raw))),
            };
        }
        let positions = ledger_embedded_positions(
            host,
            db,
            market,
            &account,
            &at,
            complete,
            source,
            &rows,
            &fingerprint,
        )?;
        match self.broker {
            None => Ok(positions),
            Some((original, fills)) => ledger_embedded_executions(
                host,
                db,
                original,
                source,
                &positions,
                fills,
                &callbacks.getattr("allocate")?,
            ),
        }
    }
}

#[pyfunction]
pub fn ledger_import_positions<'py>(
    host: &Obj<'py>,
    connect: &Obj<'py>,
    market: &str,
    body: &Obj<'py>,
    read_path: &Obj<'py>,
    error: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let batch = Batch {
        host,
        market,
        body,
        source: body.getattr("source")?,
        error,
        broker: None,
    };
    with_connection(connect, |db| {
        host.call_method1("schema", (db,))?;
        let path = if read_path.is_truthy()? {
            read_path.call1((db,))?
        } else {
            db.py().None().into_bound(db.py())
        };
        batch.save(db, path)
    })
}

#[pyfunction]
pub fn ledger_ingest_broker<'py>(
    host: &Obj<'py>,
    connect: &Obj<'py>,
    account: &Obj<'py>,
    as_of: &Obj<'py>,
    rows: &Obj<'py>,
    fills: &Obj<'py>,
    provider: &str,
    database_path: &Obj<'py>,
    error: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = host.py();
    let args = PyDict::new(py);
    args.set_item("account", account)?;
    args.set_item("as_of", as_of)?;
    args.set_item("complete", true)?;
    args.set_item("rows", rows)?;
    let body = host.getattr("Snapshot")?.call((), Some(&args))?;
    let source = if provider == "opend" {
        "opend".to_owned()
    } else {
        format!("broker:{provider}")
    };
    let batch = Batch {
        host,
        market: "US",
        body: &body,
        source: source.into_pyobject(py)?.into_any(),
        error,
        broker: Some((account, fills)),
    };
    with_connection(connect, |db| {
        host.call_method1("schema", (db,))?;
        let path = if database_path.is_truthy()? {
            host.call_method1("storage_path", (db, database_path.call0()?))?
        } else {
            py.None().into_bound(py)
        };
        batch.save(db, path)
    })
}
