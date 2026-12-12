//! Journal reads for an embedded connection and legacy text encodings.
//! Use the file reader's queries while retaining the caller's transaction.
use crate::{review::review_dashboard_data, review_db::review_rules_db, settings::http_error};
use nas_market_storage::review;
use pyo3::{
    exceptions::PyUnicodeEncodeError,
    prelude::*,
    types::{PyDict, PyList},
};
type Obj<'py> = Bound<'py, PyAny>;
type Dict<'py> = Bound<'py, PyDict>;
type List<'py> = Bound<'py, PyList>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(review_init_db, module)?)?;
    module.add_function(wrap_pyfunction!(review_dates, module)?)?;
    module.add_function(wrap_pyfunction!(review_annotate, module)?)?;
    module.add_function(wrap_pyfunction!(review_embedded_days, module)?)?;
    module.add_function(wrap_pyfunction!(review_embedded_dashboard, module)?)?;
    module.add_function(wrap_pyfunction!(review_embedded_export, module)?)?;
    Ok(())
}

#[pyfunction]
pub(super) fn review_init_db(db: &Obj<'_>) -> PyResult<()> {
    let has = |sql: &str| {
        db.call_method1("execute", (sql,))?
            .call_method0("fetchone")?
            .is_truthy()
    };
    if has("SELECT 1 FROM sqlite_master WHERE type='index' AND name='review_ledger_target'")?
        && has("SELECT 1 FROM review_rules WHERE id='us-default-0'")?
    {
        return Ok(());
    }
    db.call_method1("executescript", (review::SCHEMA,))?;
    for market in ["CN", "US"] {
        for (index, title) in review::DEFAULT_RULES.into_iter().enumerate() {
            let id = format!("{}-default-{index}", market.to_ascii_lowercase());
            db.call_method1(
                "execute",
                (
                    "INSERT OR IGNORE INTO review_rules VALUES(?,?,?,1,1,?)",
                    (id, market, title, index),
                ),
            )?;
        }
    }
    db.call_method0("commit")?;
    Ok(())
}

#[pyfunction]
pub(super) fn review_dates(py: Python<'_>, value: &str) -> PyResult<[String; 6]> {
    let day = review::date(value).ok_or_else(|| http_error(py, 422, Some(review::INVALID_DATE)))?;
    Ok(review::dashboard_dates(day))
}

// Older records may contain unpaired UTF-16 surrogates. Match on the original
// string objects in that case so names survive without replacement characters.
fn legacy_mentions<'py>(pattern: Obj<'py>, fields: &List<'py>) -> PyResult<Obj<'py>> {
    let names = PyDict::new(fields.py());
    for text in fields.iter() {
        for hit in pattern.call_method1("finditer", (text,))?.try_iter()? {
            let hit = hit?;
            let code = hit.get_item(1)?.call_method0("upper")?;
            let name = hit.get_item(2)?;
            if !names.call_method1("get", (&code,))?.is_truthy()? {
                if name.is_truthy()? {
                    names.set_item(code, name.call_method0("strip")?)?;
                } else {
                    names.set_item(code, "")?;
                }
            }
        }
    }
    Ok(names.items().into_any())
}

#[pyfunction]
fn review_annotate<'py>(
    entry: &Obj<'py>,
    native: &Obj<'py>,
    patterns: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    if entry.is_none() {
        return Ok(entry.clone());
    }
    let py = entry.py();
    let market = entry.get_item("market")?;
    let fields = PyList::empty(py);
    for key in ["context", "reason", "lesson", "plan"] {
        fields.append(entry.get_item(key)?)?;
    }
    let legacy = || legacy_mentions(patterns.get_item(&market)?, &fields);
    let matches = if native.is_none() || !(market.eq("CN")? || market.eq("US")?) {
        legacy()?
    } else {
        match native.call1((&market, &fields)) {
            Ok(items) => items,
            Err(e) if e.is_instance_of::<PyUnicodeEncodeError>(py) => legacy()?,
            Err(e) => return Err(e),
        }
    };
    let symbols = PyList::empty(py);
    for item in matches.try_iter()? {
        let item = item?;
        let pair = PyDict::new(py);
        pair.set_item("symbol", item.get_item(0)?)?;
        pair.set_item("name", item.get_item(1)?)?;
        symbols.append(pair)?;
    }
    let copy = entry.downcast::<PyDict>()?.copy()?;
    copy.set_item("mentioned_symbols", symbols)?;
    Ok(copy.into_any())
}

fn decode<'py>(row: &Obj<'py>) -> PyResult<Obj<'py>> {
    row.py()
        .import("json")?
        .call_method1("loads", (row.get_item("value")?,))
}

#[pyfunction]
pub(super) fn review_embedded_days<'py>(
    db: &Obj<'py>,
    market: &str,
    start: &str,
    end: &str,
    before: &str,
    limit: usize,
    annotate: &Obj<'py>,
) -> PyResult<Dict<'py>> {
    let py = db.py();
    let items = PyList::empty(py);
    let mut cursor = py.None().into_bound(py);
    for row in db
        .call_method1(
            "execute",
            (review::DAY_PAGE, (market, start, end, before, limit + 1)),
        )?
        .try_iter()?
    {
        let row = row?;
        if items.len() == limit {
            cursor = items.as_any().get_item(-1)?.get_item("day")?;
            break;
        }
        items.append(annotate.call1((decode(&row)?,))?)?;
    }
    let page = PyDict::new(py);
    page.set_item("items", items)?;
    page.set_item("next_before", cursor)?;
    Ok(page)
}

fn snapshot(db: &Obj<'_>) -> PyResult<()> {
    if !db.getattr("in_transaction")?.is_truthy()? {
        db.call_method1("execute", ("BEGIN",))?;
    }
    // The connection context commits or rolls back when the route returns.
    Ok(())
}

#[pyfunction]
pub(super) fn review_embedded_dashboard<'py>(
    db: &Obj<'py>,
    market: &str,
    dates: [String; 6],
    annotate: &Obj<'py>,
) -> PyResult<Dict<'py>> {
    let py = db.py();
    let w = review::Window::from(&dates);
    snapshot(db)?;
    let rules = review_rules_db(db, market, None)?;
    let mut weekly = py.None().into_bound(py);
    let mut prior = py.None().into_bound(py);
    for row in db
        .call_method1(
            "execute",
            (review::WEEK_ROWS, (market, w.start, w.previous)),
        )?
        .try_iter()?
    {
        let row = row?;
        if row.get_item("week")?.eq(w.start)? {
            weekly = decode(&row)?;
        } else {
            prior = decode(&row)?;
        }
    }
    if !weekly.is_truthy()? {
        let empty = PyDict::new(py);
        empty.set_item("market", market)?;
        empty.set_item("week", w.start)?;
        empty.set_item("revision", 0)?;
        for field in ["focus_rule_id", "focus_title", "action", "summary"] {
            empty.set_item(field, "")?;
        }
        weekly = empty.into_any();
    }
    let previous = PyList::empty(py);
    let current = PyList::empty(py);
    let month = PyList::empty(py);
    let mut entry = py.None().into_bound(py);
    let params = (market, w.previous, w.end, w.month_start, w.month_end);
    for row in db
        .call_method1("execute", (review::DASHBOARD_DAYS, params))?
        .try_iter()?
    {
        let row = row?;
        let day = row.get_item("day")?.extract::<String>()?;
        let day = day.as_str();
        let value = annotate.call1((decode(&row)?,))?;
        if day >= w.previous && day <= w.end {
            if day < w.start {
                previous.append(&value)?;
            } else {
                current.append(&value)?;
            }
        }
        if day >= w.month_start && day <= w.month_end {
            month.append(&value)?;
        }
        if day == w.day {
            entry = value;
        }
    }
    let (stats, history) = review_dashboard_data(&rules, &previous, &current, &month)?;
    let result = PyDict::new(py);
    result.set_item("market", market)?;
    result.set_item("day", w.day)?;
    result.set_item("rules", rules)?;
    result.set_item("entry", entry)?;
    result.set_item("week_start", w.start)?;
    result.set_item("week_end", w.end)?;
    result.set_item("previous_weekly", prior)?;
    result.set_item("weekly", weekly)?;
    result.set_item("stats", stats)?;
    result.set_item("history", history)?;
    Ok(result)
}

#[pyfunction]
pub(super) fn review_embedded_export<'py>(
    db: &Obj<'py>,
    market: &str,
    clock: &Obj<'py>,
    book: &Obj<'py>,
    annotate: &Obj<'py>,
) -> PyResult<Dict<'py>> {
    snapshot(db)?;
    let result = PyDict::new(db.py());
    result.set_item("version", 2)?;
    result.set_item("market", market)?;
    result.set_item("exported_at", clock.call0()?)?;
    result.set_item("rules", review_rules_db(db, market, None)?)?;
    result.set_item("ledger", book.call1((db, market))?)?;
    for (key, query) in [("days", review::DAY_EXPORT), ("weeks", review::WEEK_EXPORT)] {
        let entries = PyList::empty(db.py());
        for row in db.call_method1("execute", (query, (market,)))?.try_iter()? {
            let value = decode(&row?)?;
            entries.append(if key == "days" {
                annotate.call1((value,))?
            } else {
                value
            })?;
        }
        result.set_item(key, entries)?;
    }
    Ok(result)
}
