//! Archive operations on the caller's SQLite transaction. Use the same queries
//! as the direct file path, preserving legacy blobs and arbitrary-size scalars.
use crate::{
    ledger_input::{ledger_digest, ledger_validate_symbol},
    ledger_records::{
        ledger_candidate_pair, ledger_fill_data, ledger_fill_view, ledger_plan_record,
        ledger_resolve_fill, ledger_snapshot_plan, ledger_write_fill,
    },
    order_preview::get,
    settings::http_error,
};
use nas_market_storage::{ledger, ledger_fills as fills, ledger_plans as plans};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::BTreeSet;

type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    macro_rules! add {($($name:ident),*)=>{$(module.add_function(wrap_pyfunction!($name,module)?)?;)*}}
    add!(
        ledger_embedded_book,
        ledger_read_record,
        ledger_receipt,
        ledger_remember,
        ledger_embedded_plan,
        ledger_embedded_delete,
        ledger_new_fill,
        ledger_embedded_manual,
        ledger_embedded_review,
        ledger_embedded_reconcile,
        ledger_embedded_link
    );
    Ok(())
}

#[pyfunction(signature=(host,db,market,symbol,limit,offset,kind))]
fn ledger_embedded_book<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    symbol: Option<&str>,
    limit: Option<usize>,
    offset: &Obj<'py>,
    kind: Option<&str>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let symbol = symbol.filter(|s| !s.is_empty());
    let kind = kind.filter(|s| !s.is_empty());
    let queries = ledger::book_queries(symbol.is_some(), kind.is_some(), limit.is_some());
    let args = PyList::new(py, [market])?;
    if let Some(symbol) = symbol {
        ledger_validate_symbol(py, symbol, market)?;
        args.append(symbol)?;
    }
    let loads = py.import("json")?.getattr("loads")?;
    let stamp = host.getattr("stamp")?;
    let page = |query: &str| -> PyResult<Obj<'py>> {
        let params = args.call_method0("copy")?;
        if let Some(n) = limit {
            params.call_method1("append", (n.saturating_add(1),))?;
            params.call_method1("append", (offset,))?;
        }
        db.call_method1("execute", (query, params))
    };
    let plans = PyList::empty(py);
    let fills = PyList::empty(py);
    let mut more = false;
    for row in page(&queries.plans)?.try_iter()? {
        let id = row?.get_item(0)?;
        if limit == Some(plans.len()) {
            more = true;
            break;
        }
        plans.append(ledger_plan_record(db, market, &id)?)?;
    }
    if let Some(kind) = kind {
        args.append(kind)?;
    }
    for row in page(&queries.fills)?.try_iter()? {
        let raw = row?.get_item(0)?;
        if limit == Some(fills.len()) {
            more = true;
            break;
        }
        fills.append(ledger_fill_view(db, &loads.call1((raw,))?, &stamp)?)?;
    }
    let positions = PyList::empty(py);
    for row in db
        .call_method1("execute", (queries.positions, args))?
        .try_iter()?
    {
        positions.append(loads.call1((row?.get_item(0)?,))?)?;
    }
    let accounts = PyList::empty(py);
    for row in db
        .call_method1("execute", (ledger::ACCOUNTS, (market,)))?
        .try_iter()?
    {
        let row = row?;
        let account = PyDict::new(py);
        for key in ["account", "as_of", "source"] {
            account.set_item(key, row.get_item(key)?)?;
        }
        account.set_item("complete", row.get_item("complete")?.is_truthy()?)?;
        accounts.append(account)?;
    }
    let out = PyDict::new(py);
    for (key, value) in [
        ("plans", plans),
        ("fills", fills),
        ("positions", positions),
        ("accounts", accounts),
    ] {
        out.set_item(key, value)?;
    }
    out.set_item(
        "next_offset",
        limit.filter(|_| more).map(|n| offset.add(n)).transpose()?,
    )?;
    Ok(out.into_any())
}

#[pyfunction]
fn ledger_receipt<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    kind: &str,
    key: &Obj<'py>,
    value: &Obj<'py>,
) -> PyResult<Option<Obj<'py>>> {
    let fingerprint = ledger_digest(value, host)?;
    let row = db
        .call_method1("execute", (plans::RECEIPT, (market, kind, key)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Ok(None);
    }
    if row.get_item(0)?.ne(fingerprint)? {
        return Err(http_error(db.py(), 409, Some("相同请求编号已用于不同内容")));
    }
    Ok(Some(row.get_item(1)?))
}
#[pyfunction]
fn ledger_remember(
    host: &Obj<'_>,
    db: &Obj<'_>,
    market: &str,
    kind: &str,
    key: &Obj<'_>,
    value: &Obj<'_>,
    id: &Obj<'_>,
) -> PyResult<()> {
    let fingerprint = ledger_digest(value, host)?;
    db.call_method1(
        "execute",
        (plans::REMEMBER, (market, kind, key, fingerprint, id)),
    )?;
    Ok(())
}

#[pyfunction]
fn ledger_embedded_plan<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    ident: &Obj<'py>,
    body: &Obj<'py>,
    fields: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let request = body.getattr("request_id")?;
    let update = ident.is_truthy()?;
    let kind = if update { "plan-edit" } else { "plan" };
    let payload = fields.call_method0("copy")?;
    if update {
        payload.set_item("revision", body.getattr("revision")?)?;
        payload.set_item("id", ident)?;
    }
    if request.is_truthy()? {
        if let Some(saved) = ledger_receipt(host, db, market, kind, &request, &payload)? {
            return Ok(
                ledger_plan_record(db, market, if update { ident } else { &saved })?.into_any(),
            );
        }
    }
    let record = fields.call_method0("copy")?;
    let (id, revision, created) = if update {
        let prior = ledger_plan_record(db, market, ident)?.into_any();
        let revision = body.getattr("revision")?;
        if prior.get_item("revision")?.ne(&revision)? {
            return Err(http_error(py, 409, Some("交易计划已更新，请读取最新版本")));
        }
        if prior.get_item("symbol")?.ne(body.getattr("symbol")?)?
            || prior.get_item("side")?.ne(body.getattr("side")?)?
        {
            return Err(http_error(py, 422, Some("修改计划不能变更标的或交易方向")));
        }
        if record.get_item("status")?.eq("closed")?
            && !record.contains("reflection")?
            && prior.contains("reflection")?
        {
            record.set_item("reflection", prior.get_item("reflection")?)?;
        }
        if !body.getattr("model_fields_set")?.contains("details")? && prior.contains("details")? {
            let mut details = prior.get_item("details")?;
            if details.is_truthy()? && body.getattr("trigger")?.ne(prior.get_item("trigger")?)? {
                details = details.call_method0("copy")?;
                details.set_item("entry_note", body.getattr("trigger")?)?;
            }
            record.set_item("details", details)?;
        }
        (
            ident.clone(),
            revision.add(1)?,
            prior.get_item("created_at")?,
        )
    } else {
        (
            host.getattr("uuid")?
                .call_method0("uuid4")?
                .getattr("hex")?,
            1i32.into_pyobject(py)?.into_any(),
            host.call_method0("now")?,
        )
    };
    if request.is_truthy()? {
        ledger_remember(host, db, market, kind, &request, &payload, &id)?;
    }
    let effective = if update {
        host.call_method0("now")?
    } else {
        created.clone()
    };
    record.set_item("id", &id)?;
    record.set_item("market", market)?;
    record.set_item("revision", &revision)?;
    record.set_item("created_at", created)?;
    record.set_item("updated_at", &effective)?;
    db.call_method1(
        "execute",
        (
            plans::INSERT,
            (
                market,
                &id,
                body.getattr("symbol")?,
                revision,
                effective,
                host.call_method1("dump", (record,))?,
            ),
        ),
    )?;
    Ok(ledger_plan_record(db, market, &id)?.into_any())
}

#[pyfunction]
fn ledger_embedded_delete<'py>(db: &Obj<'py>, market: &str, id: &Obj<'py>) -> PyResult<Obj<'py>> {
    ledger_plan_record(db, market, id)?;
    let run = |query: &str| db.call_method1("execute", (query, (market, id)));
    if run(plans::LINKED)?.call_method0("fetchone")?.is_truthy()? {
        return Err(http_error(
            db.py(),
            409,
            Some("计划已关联成交，请先解除关联"),
        ));
    }
    if db
        .call_method1("execute", (plans::HAS_REFS,))?
        .call_method0("fetchone")?
        .is_truthy()?
        && run(plans::REFERENCED)?
            .call_method0("fetchone")?
            .is_truthy()?
    {
        return Err(http_error(
            db.py(),
            409,
            Some("计划已被复盘引用，请先移除引用"),
        ));
    }
    for query in plans::DELETE_PLAN {
        run(query)?;
    }
    run(plans::FORGET)?;
    let result = PyDict::new(db.py());
    result.set_item("deleted", true)?;
    result.set_item("id", id)?;
    Ok(result.into_any())
}

pub(super) fn snapshot<'py>(
    db: &Obj<'py>,
    market: &str,
    plan: &Obj<'py>,
    fill: &Obj<'py>,
    review: bool,
) -> PyResult<Option<Obj<'py>>> {
    ledger_snapshot_plan(
        db,
        market,
        plan,
        &fill.get_item("symbol")?.extract::<String>()?,
        &fill.get_item("at")?,
        &fill.get_item("side")?.extract::<String>()?,
        review,
    )
}

pub(super) fn write_revision(host: &Obj<'_>, db: &Obj<'_>, fill: &Obj<'_>) -> PyResult<()> {
    fill.set_item("revision", fill.get_item("revision")?.add(1)?)?;
    ledger_write_fill(db, fill, &host.getattr("dump")?)
}

#[pyfunction]
fn ledger_embedded_link<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    plan: &Obj<'py>,
    id: &Obj<'py>,
    body: &Obj<'py>,
    unlink: bool,
) -> PyResult<Obj<'py>> {
    ledger_plan_record(db, market, plan)?;
    let fill = ledger_fill_data(db, market, id)?;
    let conflict = |message| http_error(db.py(), 409, Some(message));
    if fill.get_item("revision")?.ne(body.getattr("revision")?)? {
        return Err(conflict("成交已更新，请读取最新版本"));
    }
    let prior = get(&fill, "plan_id")?;
    if unlink {
        if prior.ne(plan)? {
            return Err(conflict("该成交没有关联此计划"));
        }
        fill.set_item("plan_id", db.py().None())?;
        fill.set_item("plan_snapshot", db.py().None())?;
    } else {
        if get(&fill, "broker_status")?.eq("CANCELLED")? {
            return Err(http_error(db.py(), 422, Some("成交已撤销")));
        }
        if !prior.is_none() && prior.ne(plan)? {
            return Err(conflict("成交已关联其他计划，请先解除关联"));
        }
        fill.set_item("plan_snapshot", snapshot(db, market, plan, &fill, true)?)?;
        fill.set_item("plan_id", plan)?;
    }
    write_revision(host, db, &fill)?;
    Ok(ledger_fill_view(db, &fill, &host.getattr("stamp")?)?.into_any())
}

#[pyfunction]
pub(super) fn ledger_new_fill<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    account: &Obj<'py>,
    fields: &Obj<'py>,
    source: &Obj<'py>,
    broker: &Obj<'py>,
    plan: &Obj<'py>,
    allocate: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let fill = fields.call_method0("copy")?;
    let uid = if allocate.is_truthy()? {
        allocate.call0()?
    } else {
        host.getattr("uuid")?.call_method0("uuid4")?
    };
    fill.set_item("id", uid.getattr("hex")?)?;
    fill.set_item("market", market)?;
    fill.set_item("account", account)?;
    fill.set_item("broker_id", broker)?;
    fill.set_item("source", source)?;
    fill.set_item("broker_status", "OK")?;
    fill.set_item("revision", 1)?;
    fill.set_item("plan_id", plan.is_truthy()?.then_some(plan))?;
    fill.set_item("plan_snapshot", snapshot(db, market, plan, &fill, false)?)?;
    fill.set_item("review", db.py().None())?;
    ledger_write_fill(db, &fill, &host.getattr("dump")?)?;
    Ok(fill)
}

#[pyfunction]
fn ledger_embedded_manual<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    body: &Obj<'py>,
    fields: &Bound<'py, PyDict>,
    payload: &Obj<'py>,
    allocate: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let request = body.getattr("request_id")?;
    if let Some(saved) = ledger_receipt(host, db, market, "fill", &request, payload)? {
        return ledger_fill_data(db, market, &saved);
    }
    let account = body.getattr("account")?;
    let broker = body.getattr("broker_id")?;
    let plan = body.getattr("plan_id")?;
    let row = db
        .call_method1("execute", (fills::EXISTING, (market, &account, &broker)))?
        .call_method0("fetchone")?;
    let fill = if row.is_truthy()? {
        let old = db
            .py()
            .import("json")?
            .call_method1("loads", (row.get_item(0)?,))?;
        let different = || {
            http_error(
                db.py(),
                409,
                Some("此账户的成交编号已存在，但明细不同，请核对"),
            )
        };
        for (k, v) in fields.iter() {
            if old.get_item(k)?.ne(v)? {
                return Err(different());
            }
        }
        if plan.is_truthy()? && old.get_item("plan_id")?.ne(&plan)? {
            return Err(different());
        }
        old
    } else {
        if market == "US"
            && broker.is_truthy()?
            && db
                .call_method1("execute", (fills::CANCELLED, (&account, &broker)))?
                .call_method0("fetchone")?
                .is_truthy()?
        {
            return Err(http_error(
                db.py(),
                409,
                Some("此券商成交编号已撤销，请先核对记录"),
            ));
        }
        ledger_new_fill(
            host,
            db,
            market,
            &account,
            fields,
            &body.getattr("source")?,
            &broker,
            &plan,
            allocate,
        )?
    };
    ledger_remember(
        host,
        db,
        market,
        "fill",
        &request,
        payload,
        &fill.get_item("id")?,
    )?;
    Ok(fill)
}

fn group_ids<'py>(review: &Obj<'py>) -> PyResult<Obj<'py>> {
    let empty = PyList::empty(review.py());
    if !review.is_truthy()? {
        return Ok(empty.into_any());
    }
    review.call_method1("get", ("group_ids", empty))
}

fn members(db: &Obj<'_>, market: &str, review: &Obj<'_>) -> PyResult<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for id in group_ids(review)?.try_iter()? {
        let id = ledger_resolve_fill(db, market, &id?)?
            .ok_or_else(|| http_error(db.py(), 404, Some("成交不存在")))?;
        out.insert(id.extract()?);
    }
    Ok(out)
}

const NOTES: [&str; 3] = ["execution", "quality", "note"];
#[pyfunction]
fn ledger_embedded_review<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    ident: &Obj<'py>,
    body: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let conflict = |msg| http_error(py, 409, Some(msg));
    let primary = ledger_fill_data(db, market, ident)?;
    if primary
        .get_item("revision")?
        .ne(body.getattr("revision")?)?
    {
        return Err(conflict("成交或复盘已更新，请读取最新版本"));
    }
    let keys = body.getattr("model_fields_set")?;
    if keys.contains("plan_id")? {
        let plan = body.getattr("plan_id")?;
        primary.set_item(
            "plan_snapshot",
            snapshot(db, market, &plan, &primary, true)?,
        )?;
        primary.set_item("plan_id", plan.is_truthy()?.then_some(plan))?;
    }
    let old = primary.get_item("review")?;
    let requested = if keys.contains("group_ids")? {
        body.getattr("group_ids")?
    } else {
        group_ids(&old)?
    };
    let revisions = body.getattr("group_revisions")?;
    let id = primary.get_item("id")?.extract::<String>()?;
    // Preserve the journal's requested order after resolving aliases.
    let mut group = vec![(id.clone(), primary.clone())];
    let mut seen = BTreeSet::from([id]);
    for requested in requested.try_iter()? {
        let item = ledger_fill_data(db, market, &requested?)?;
        let actual = item.get_item("id")?.extract::<String>()?;
        if seen.insert(actual.clone()) {
            group.push((actual, item));
        }
    }
    let previous = members(db, market, &old)?;
    for (id, item) in group.iter().skip(1) {
        if item.get_item("account")?.ne(primary.get_item("account")?)?
            || item.get_item("symbol")?.ne(primary.get_item("symbol")?)?
        {
            return Err(http_error(
                py,
                422,
                Some("合并复盘只支持同账户、同标的的成交"),
            ));
        }
        let expected = get(&revisions, id)?;
        if !expected.is_none() && item.get_item("revision")?.ne(&expected)? {
            return Err(conflict("选中的成交已更新，请刷新后核对"));
        }
        let review = item.get_item("review")?;
        if review.is_truthy()?
            && !previous.contains(id)
            && (group_ids(&review)?.is_truthy()? || expected.is_none())
        {
            return Err(conflict("选中的成交已有复盘，请先核对其版本及分组"));
        }
    }
    for id in previous.difference(&seen) {
        let item = ledger_fill_data(db, market, &id.as_str().into_pyobject(py)?.into_any())?;
        let expected = get(&revisions, id)?;
        if !expected.is_none() && item.get_item("revision")?.ne(&expected)? {
            return Err(conflict("移出分组的成交已更新，请刷新后核对"));
        }
        let review = item.get_item("review")?;
        if review.is_truthy()? {
            review.set_item("group_ids", PyList::empty(py))?;
            write_revision(host, db, &item)?;
        }
    }
    for (id, item) in &group {
        let note = PyDict::new(py);
        for key in NOTES {
            note.set_item(key, body.getattr(key)?)?;
        }
        note.set_item(
            "group_ids",
            group
                .iter()
                .filter_map(|(other, _)| (id != other).then_some(other))
                .collect::<Vec<_>>(),
        )?;
        item.set_item("review", note)?;
        write_revision(host, db, item)?;
    }
    Ok(ledger_fill_view(db, &primary, &host.getattr("stamp")?)?.into_any())
}

#[pyfunction]
fn ledger_embedded_reconcile<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    body: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let conflict = |msg| http_error(py, 409, Some(msg));
    if market != "US" {
        return Err(http_error(py, 422, Some("此操作仅用于核对美股券商成交")));
    }
    let manual_id = body.getattr("manual_id")?;
    let broker_id = body.getattr("broker_fill_id")?;
    let manual = ledger_fill_data(db, market, &manual_id)?;
    let broker = ledger_fill_data(db, market, &broker_id)?;
    let m: String = manual.get_item("id")?.extract()?;
    let b: String = broker.get_item("id")?.extract()?;
    let stamp = host.getattr("stamp")?;
    if m == b {
        if manual_id.eq(&broker_id)? {
            return Err(http_error(py, 422, Some("请分别选择手工记录与券商记录")));
        }
        return Ok(ledger_fill_view(db, &manual, &stamp)?.into_any());
    }
    if !ledger_candidate_pair(&manual, &broker)? {
        return Err(conflict(
            "成交记录未匹配，请核对账户、合约、方向、数量、价格及时间",
        ));
    }
    let group = |review: &Obj<'py>| -> PyResult<BTreeSet<String>> {
        let mut peers = members(db, market, review)?;
        peers.remove(&m);
        peers.remove(&b);
        Ok(peers)
    };
    let note = manual.get_item("review")?;
    let other = broker.get_item("review")?;
    let mut peers = group(&note)?;
    let others = group(&other)?;
    if note.is_truthy()? && other.is_truthy()? {
        for key in NOTES {
            if note.get_item(key)?.ne(other.get_item(key)?)? {
                return Err(conflict("两条记录已有不同复盘，请核对并处理后合并"));
            }
        }
        if !peers.is_empty() && !others.is_empty() && peers != others {
            return Err(conflict("两条记录位于不同的复盘组，请先核对分组"));
        }
    }
    let a = manual.get_item("plan_id")?;
    let c = broker.get_item("plan_id")?;
    if a.is_truthy()? && c.is_truthy()? && a.ne(&c)? {
        return Err(conflict("两条记录关联的计划不同，请核对"));
    }
    let plan = if a.is_truthy()? { a } else { c };
    let merged = broker.call_method0("copy")?;
    merged.set_item("id", &m)?;
    merged.set_item("plan_snapshot", snapshot(db, market, &plan, &broker, true)?)?;
    merged.set_item("plan_id", plan)?;
    if note.is_truthy()? {
        merged.set_item("review", note)?;
    }
    let rev = manual.get_item("revision")?;
    if rev.gt(broker.get_item("revision")?)? {
        merged.set_item("revision", rev)?;
    }
    db.call_method1("execute", (fills::ALIAS, (&m, &b)))?;
    let review = merged.get_item("review")?;
    if review.is_truthy()? {
        peers.extend(others);
        review.set_item("group_ids", peers.iter().collect::<Vec<_>>())?;
        let mut all = peers.clone();
        all.insert(m);
        for id in &peers {
            let item = ledger_fill_data(db, market, &id.as_str().into_pyobject(py)?.into_any())?;
            item.get_item("review")?.set_item(
                "group_ids",
                all.iter().filter(|v| *v != id).collect::<Vec<_>>(),
            )?;
            write_revision(host, db, &item)?;
        }
    }
    write_revision(host, db, &merged)?;
    Ok(ledger_fill_view(db, &merged, &stamp)?.into_any())
}

/// File-backed and embedded archives share one read contract. The embedded
/// reader preserves connection-local adapters, JSON blobs and wide integers.
#[pyfunction(signature=(host,db,path,market,ident,kind,error,*,before_day="9999-12-31",before_bar=None,limit=30))]
fn ledger_read_record<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    path: Option<std::path::PathBuf>,
    market: &str,
    ident: &str,
    kind: &str,
    error: &Obj<'py>,
    before_day: &str,
    before_bar: Option<Obj<'py>>,
    limit: usize,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let before_bar = match before_bar {
        Some(value) => value,
        None => (1_i64 << 62).into_pyobject(py)?.into_any(),
    };
    let loads = py.import("json")?.getattr("loads")?;
    let fits = before_bar.le(i64::MAX)?;
    if let Some(path) = path.filter(|_| fits) {
        if let Some(json) = crate::review::ledger_detail(
            py,
            path,
            market,
            ident,
            kind,
            error,
            before_day,
            before_bar.extract()?,
            limit,
        )? {
            let record = loads.call1((json,))?;
            if record.is_none() {
                let message = match kind {
                    "plan_refs" | "fill_refs" => "未找到交易档案",
                    "fill" => "成交不存在",
                    _ => "计划不存在",
                };
                return Err(http_error(py, 404, Some(message)));
            }
            return Ok(record);
        }
    }
    let id = ident.into_pyobject(py)?.into_any();
    if let Some(target) = kind.strip_suffix("_refs") {
        return Ok(crate::ledger_records::review_backlinks(db, market, target, &id)?.into_any());
    }
    db.call_method1("execute", ("BEGIN",))?;
    if kind == "fill" {
        let fill = ledger_fill_data(db, market, &id)?;
        return Ok(ledger_fill_view(db, &fill, &host.getattr("stamp")?)?.into_any());
    }
    let record = ledger_plan_record(db, market, &id)?;
    if kind == "plan" {
        let links = PyList::empty(py);
        let symbol = record.as_any().get_item("symbol")?;
        for row in db
            .call_method1("execute", (ledger::PLAN_FILL_IDS, (market, symbol, ident)))?
            .try_iter()?
        {
            links.append(row?.get_item(0)?)?;
        }
        for (key, sql) in ledger::PLAN_LATEST {
            let row = db
                .call_method1("execute", (sql, (market, ident)))?
                .call_method0("fetchone")?;
            record.set_item(
                key,
                if row.is_none() {
                    row
                } else {
                    loads.call1((row.get_item(0)?,))?
                },
            )?;
        }
        record.set_item("fill_ids", links)?;
        return Ok(record.into_any());
    }
    let daily = match kind {
        "bars" => false,
        "daily" => true,
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "unknown ledger record",
            ))
        }
    };
    let (sql, cursor_key) = ledger::history_query(daily);
    let before = if daily {
        before_day.into_pyobject(py)?.into_any()
    } else {
        before_bar
    };
    let items = PyList::empty(py);
    let mut cursor = py.None().into_bound(py);
    for row in db
        .call_method1(
            "execute",
            (sql, (market, ident, before, limit.saturating_add(1))),
        )?
        .try_iter()?
    {
        let row = row?;
        if items.len() == limit {
            cursor = items.as_any().get_item(-1)?.get_item(cursor_key)?;
            break;
        }
        items.append(loads.call1((row.get_item(0)?,))?)?;
    }
    let result = PyDict::new(py);
    result.set_item("items", items)?;
    result.set_item("next_before", cursor)?;
    if daily {
        let status = db
            .call_method1("execute", (ledger::PLAN_DAY_STATUS, (market, ident)))?
            .call_method0("fetchone")?;
        result.set_item(
            "status",
            if status.is_none() {
                status
            } else {
                py.get_type::<PyDict>().call1((status,))?
            },
        )?;
    }
    Ok(result.into_any())
}
