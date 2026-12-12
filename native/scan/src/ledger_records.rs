//! Ledger operations on a connection owned by an import, review, or plan task.
//! Keep Python's original scalar values for historic payloads, notably large IDs.
use crate::{order_preview::get, settings::http_error};
use nas_market_storage::{ledger, ledger_fills, review_write};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

type Obj<'py> = Bound<'py, PyAny>;

fn target<'py>(
    db: &Obj<'py>,
    market: &str,
    kind: &str,
    id: &Obj<'py>,
) -> PyResult<Option<Obj<'py>>> {
    if !matches!(kind, "fill" | "plan") {
        return Ok(None);
    }
    let (_, query, _) = ledger::reference_queries(kind == "fill");
    let row = db
        .call_method1("execute", (query, (market, id)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        Ok(None)
    } else {
        Ok(Some(row.get_item(0)?))
    }
}

#[pyfunction]
pub fn ledger_resolve_fill<'py>(
    db: &Obj<'py>,
    market: &str,
    ident: &Obj<'py>,
) -> PyResult<Option<Obj<'py>>> {
    target(db, market, "fill", ident)
}

#[pyfunction]
pub fn ledger_reference_ids<'py>(
    db: &Obj<'py>,
    market: &str,
    kind: &str,
    ident: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let ids = PyList::empty(db.py());
    if let Some(canonical) = target(db, market, kind, ident)? {
        ids.append(canonical)?;
        if kind == "fill" {
            for row in db
                .call_method1("execute", (ledger::ALIASES, (market, ident)))?
                .try_iter()?
            {
                ids.append(row?.get_item(0)?)?;
            }
        }
    }
    Ok(ids)
}

#[pyfunction]
pub fn review_backlinks<'py>(
    db: &Obj<'py>,
    market: &str,
    kind: &str,
    ident: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let canonical = target(db, market, kind, ident)?
        .ok_or_else(|| http_error(py, 404, Some("未找到交易档案")))?;
    let (_, _, lookup) = ledger::reference_queries(kind == "fill");
    let items = PyList::empty(py);
    for row in db
        .call_method1("execute", (lookup, (market, kind, canonical)))?
        .try_iter()?
    {
        let row = row?;
        let item = PyDict::new(py);
        item.set_item("kind", row.get_item(0)?)?;
        item.set_item("day", row.get_item(1)?)?;
        items.append(item)?;
    }
    let result = PyDict::new(py);
    result.set_item("items", items)?;
    Ok(result)
}

#[pyfunction]
pub fn review_update_references<'py>(
    db: &Obj<'py>,
    market: &str,
    journal_kind: &str,
    day: &str,
    texts: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    let fields = texts
        .try_iter()?
        .map(|item| item?.extract::<String>())
        .collect::<PyResult<Vec<_>>>()?;
    let refs = review_write::references(fields.into_iter());
    let items = PyList::empty(py);
    db.call_method1(
        "execute",
        (review_write::CLEAR_REFERENCES, (market, journal_kind, day)),
    )?;
    for (kind, id, label) in refs {
        let key = id.into_pyobject(py)?.into_any();
        if target(db, market, &kind, &key)?.is_none() {
            return Err(http_error(
                py,
                422,
                Some("引用的计划或成交不在当前市场，请重新选择"),
            ));
        }
        // A reference retains the original fill ID. Lookups include aliases after reconciliation.
        db.call_method1(
            "execute",
            (
                review_write::ADD_REFERENCE,
                (market, journal_kind, day, &kind, &key),
            ),
        )?;
        let item = PyDict::new(py);
        item.set_item("kind", kind)?;
        item.set_item("id", key)?;
        item.set_item("label", label)?;
        items.append(item)?;
    }
    Ok(items)
}

#[pyfunction]
pub fn ledger_plan_record<'py>(
    db: &Obj<'py>,
    market: &str,
    ident: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let loads = py.import("json")?.getattr("loads")?;
    let history = PyList::empty(py);
    for row in db
        .call_method1("execute", (ledger::PLAN_VERSIONS, (market, ident)))?
        .try_iter()?
    {
        history.append(loads.call1((row?.get_item(0)?,))?)?;
    }
    if history.is_empty() {
        return Err(http_error(py, 404, Some("计划不存在")));
    }
    let result = PyDict::new(py);
    result.call_method1("update", (history.as_any().get_item(-1)?,))?;
    result.set_item("history", history)?;
    Ok(result)
}

#[pyfunction(signature=(db,market,ident,symbol,at,side,*,review_link=false))]
pub fn ledger_snapshot_plan<'py>(
    db: &Obj<'py>,
    market: &str,
    ident: &Obj<'py>,
    symbol: &str,
    at: &Obj<'py>,
    side: &str,
    review_link: bool,
) -> PyResult<Option<Obj<'py>>> {
    if !ident.is_truthy()? {
        return Ok(None);
    }
    let fail = |message| http_error(db.py(), 422, Some(message));
    let plan = ledger_plan_record(db, market, ident)?.into_any();
    ledger_fills::check_link(
        &plan.get_item("symbol")?.extract::<String>()?,
        symbol,
        &plan.get_item("side")?.extract::<String>()?,
        side,
    )
    .map_err(fail)?;
    let mut eligible = None;
    for revision in plan.get_item("history")?.try_iter()? {
        let revision = revision?;
        if revision.get_item("updated_at")?.le(at)? {
            eligible = Some(revision);
        }
    }
    let active = eligible
        .as_ref()
        .map(|v| v.get_item("status")?.eq("active"))
        .transpose()?;
    if ledger_fills::include_revision(active, review_link).map_err(fail)? {
        Ok(eligible)
    } else {
        Ok(None)
    }
}

#[pyfunction]
pub fn ledger_fill_data<'py>(db: &Obj<'py>, market: &str, ident: &Obj<'py>) -> PyResult<Obj<'py>> {
    let canonical = ledger_resolve_fill(db, market, ident)?
        .ok_or_else(|| http_error(db.py(), 404, Some("成交不存在")))?;
    let row = db
        .call_method1(
            "execute",
            ("SELECT value FROM ledger_fills WHERE id=?", (canonical,)),
        )?
        .call_method0("fetchone")?;
    db.py()
        .import("json")?
        .call_method1("loads", (row.get_item(0)?,))
}

#[pyfunction]
pub fn ledger_write_fill(db: &Obj<'_>, fill: &Obj<'_>, dump: &Obj<'_>) -> PyResult<()> {
    let values = (
        fill.get_item("id")?,
        fill.get_item("market")?,
        fill.get_item("account")?,
        fill.get_item("symbol")?,
        fill.get_item("code")?,
        fill.get_item("at")?,
        get(fill, "broker_id")?,
        dump.call1((fill,))?,
    );
    db.call_method1("execute", (ledger_fills::WRITE_FILL, values))?;
    Ok(())
}

#[pyfunction]
pub fn ledger_broker_source(source: &str) -> bool {
    ledger::broker_source(source)
}

#[pyfunction]
pub fn ledger_candidate_pair(manual: &Obj<'_>, imported: &Obj<'_>) -> PyResult<bool> {
    if ledger::broker_source(&manual.get_item("source")?.extract::<String>()?)
        || !ledger::broker_source(&imported.get_item("source")?.extract::<String>()?)
        || get(manual, "broker_id")?.is_truthy()?
        || imported.get_item("broker_status")?.eq("CANCELLED")?
    {
        return Ok(false);
    }
    for key in ledger::CANDIDATE_FIELDS {
        if manual.get_item(key)?.ne(imported.get_item(key)?)? {
            return Ok(false);
        }
    }
    let parse = manual
        .py()
        .import("datetime")?
        .getattr("datetime")?
        .getattr("fromisoformat")?;
    let delta = parse
        .call1((manual.get_item("at")?,))?
        .sub(parse.call1((imported.get_item("at")?,))?)?;
    Ok(delta.call_method0("total_seconds")?.extract::<f64>()?.abs() < 60.)
}

#[pyfunction]
pub fn ledger_fill_view<'py>(
    db: &Obj<'py>,
    fill: &Obj<'py>,
    stamp: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let datetime = py.import("datetime")?;
    let at = datetime
        .getattr("datetime")?
        .call_method1("fromisoformat", (fill.get_item("at")?,))?;
    let minute = datetime.call_method1("timedelta", (0, 60))?;
    let market = fill.get_item("market")?;
    let id = fill.get_item("id")?;
    let params = (
        &market,
        fill.get_item("account")?,
        fill.get_item("code")?,
        stamp.call1((at.sub(&minute)?,))?,
        stamp.call1((at.add(minute)?,))?,
        &id,
    );
    let hits = db.call_method1("execute", (ledger::CANDIDATES, params))?;
    let candidates = PyList::empty(py);
    if market.eq("US")? {
        let loads = py.import("json")?.getattr("loads")?;
        for hit in hits.try_iter()? {
            let item = loads.call1((hit?.get_item(0)?,))?;
            if ledger_candidate_pair(fill, &item)? || ledger_candidate_pair(&item, fill)? {
                candidates.append(item.get_item("id")?)?;
            }
        }
    }
    let aliases = PyList::empty(py);
    for row in db
        .call_method1("execute", (ledger::ALIASES, (market, id)))?
        .try_iter()?
    {
        aliases.append(row?.get_item(0)?)?;
    }
    let result = PyDict::new(py);
    result.call_method1("update", (fill,))?;
    result.set_item("candidate_ids", candidates)?;
    result.set_item("aliases", aliases)?;
    Ok(result)
}
