//! Normalize board membership, heat-map snapshots and exchange breadth.
use crate::market_data::optional;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

use nas_market_storage::scan_scope::radar_symbol;

fn get<'py>(row: &Bound<'py, PyAny>, key: &str) -> PyResult<Bound<'py, PyAny>> {
    row.call_method1("get", (key,))
}
fn text_or<'py>(
    row: &Bound<'py, PyAny>,
    key: &str,
    default: &Bound<'py, PyString>,
) -> PyResult<Bound<'py, PyString>> {
    let value = get(row, key)?;
    if value.is_truthy()? {
        value.str()
    } else {
        Ok(default.clone())
    }
}
fn finite(row: &Bound<'_, PyAny>, key: &str) -> PyResult<Option<f64>> {
    optional(Some(get(row, key)?), false)
}

#[pyfunction]
pub fn radar_rows<'py>(
    py: Python<'py>,
    mode: &str,
    kind: &str,
    rows: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let selected = PyDict::new(py);
    let result = PyList::empty(py);
    let empty = PyString::new(py, "");
    for record in rows.try_iter()? {
        let row = record?;
        let heat = mode == "heatmap";
        let code = row
            .call_method1("get", (if heat { "plate" } else { "code" }, ""))?
            .str()?;
        if !code
            .extract::<String>()
            .is_ok_and(|s| radar_symbol(&s, mode == "members"))
        {
            continue;
        }
        let item = PyDict::new(py);
        item.set_item("symbol", &code)?;
        match mode {
            "catalog" => {
                item.set_item("name", row.get_item("plate_name")?.str()?)?;
                item.set_item("kind", kind)?;
                item.set_item("instrument", "板块指数")?;
            }
            "members" => item.set_item("name", text_or(&row, "stock_name", &empty)?)?,
            "heatmap" => {
                item.set_item("name", text_or(&row, "plate_name", &code)?)?;
                for (key, source) in [
                    ("change", "change_rate"),
                    ("turnover", "turnover"),
                    ("up", "rise_count"),
                    ("down", "fall_count"),
                    ("flat", "equal_count"),
                ] {
                    item.set_item(key, finite(&row, source)?)?;
                }
                item.set_item("leader", text_or(&row, "leader_stock", &empty)?)?;
                result.append(item)?;
                continue;
            }
            _ => return Err(PyValueError::new_err("Unknown board row type")),
        }
        selected.set_item(code, item)?;
    }
    if mode == "heatmap" {
        Ok(result)
    } else {
        Ok(selected.values())
    }
}

#[pyfunction]
pub fn radar_breadth<'py>(
    py: Python<'py>,
    data: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let bins = PyList::empty(py);
    let result = PyDict::new(py);
    result.set_item("limit_up", py.None())?;
    result.set_item("limit_down", py.None())?;
    let zero = 0_u8.into_pyobject(py)?.into_any();
    // Use arbitrary-width counts because upstream numeric text can exceed i64.
    let mut counts = [zero.clone(), zero.clone(), zero.clone(), zero.clone()];
    let label = |v: f64| -> PyResult<String> {
        PyFloat::new(py, v)
            .call_method1("__format__", ("g",))?
            .extract()
    };
    for item in data
        .call_method1("get", ("range_list", PyList::empty(py)))?
        .try_iter()?
    {
        let row = item?;
        let Some(count) = finite(&row, "stock_count")?.filter(|c| *c >= 0.) else {
            continue;
        };
        let kind = row.call_method1("get", ("type", ""))?.str()?;
        let left = finite(&row, "left_border")?;
        let right = finite(&row, "right_border")?;
        let count = py.get_type::<PyInt>().call1((count,))?;
        let (index, title) = match kind.extract::<String>().as_deref().unwrap_or("") {
            "RISE_LIMIT" => {
                result.set_item("limit_up", count)?;
                continue;
            }
            "FALL_LIMIT" => {
                result.set_item("limit_down", count)?;
                continue;
            }
            "POSITIVE_INFINITY" => (
                0,
                match left {
                    Some(l) => format!(">{}%", label(l)?),
                    None => "大幅上涨".into(),
                },
            ),
            "NEGATIVE_INFINITY" => (
                1,
                match right {
                    Some(r) => format!("<{}%", label(r)?),
                    None => "大幅下跌".into(),
                },
            ),
            "NORMAL_RANGE" => match (left, right) {
                (Some(l), Some(r)) if l == 0. && r == 0. => (2, "平盘".into()),
                (Some(l), Some(r)) => (
                    if l >= 0. && r > 0. {
                        0
                    } else if l < 0. && r <= 0. {
                        1
                    } else {
                        3
                    },
                    format!("{}% ～ {}%", label(l)?, label(r)?),
                ),
                _ => continue,
            },
            _ => continue,
        };
        counts[index] = counts[index].add(&count)?;
        let bin = PyDict::new(py);
        bin.set_item("label", title)?;
        bin.set_item("count", count)?;
        bin.set_item("side", ["up", "down", "flat", "unknown"][index])?;
        bins.append(bin)?;
    }
    if bins.is_empty() {
        return Err(PyValueError::new_err("数据源未返回可用的涨跌分布"));
    }
    let [up, down, flat, unclassified] = counts;
    let classified = up.add(&down)?.add(&flat)?;
    result.set_item("bins", bins)?;
    result.set_item("total", classified.add(&unclassified)?)?;
    result.set_item(
        "up_ratio",
        if classified.is_truthy()? {
            up.div(&classified)?
                .mul(100)?
                .call_method1("__round__", (2,))?
        } else {
            py.None().into_bound(py)
        },
    )?;
    result.set_item("net_advances", up.sub(&down)?)?;
    result.set_item("scope", text_or(data, "plate", &PyString::new(py, ""))?)?;
    for (key, v) in [
        ("up", up),
        ("down", down),
        ("flat", flat),
        ("unclassified", unclassified),
    ] {
        result.set_item(key, v)?;
    }
    Ok(result)
}

/// Keep old SQLite JSON encodings readable and preserve the previous quote on a
/// provider, encoder or database failure. The caller holds the shared quote lock.
#[pyfunction]
pub fn radar_cache<'py>(
    py: Python<'py>,
    ttl: &Bound<'py, PyAny>,
    read: &Bound<'py, PyAny>,
    fetch: &Bound<'py, PyAny>,
    write: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    cached(
        py,
        ttl,
        read.call0()?,
        fetch,
        |at, payload| write.call1((at, payload)).map(drop),
        clock,
    )
}

type Obj<'py> = Bound<'py, PyAny>;

fn cached<'py>(
    py: Python<'py>,
    ttl: &Obj<'py>,
    row: Obj<'py>,
    fetch: &Obj<'py>,
    write: impl FnOnce(&Obj<'py>, &Obj<'py>) -> PyResult<()>,
    clock: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    use pyo3::exceptions::PyException;
    let json = py.import("json")?;
    let cached = |error: Option<&PyErr>| -> PyResult<Bound<'py, PyDict>> {
        let payload = json.call_method1("loads", (row.get_item(1)?,))?;
        let out = PyDict::new(py);
        mapping_extend(&out, &payload)?;
        out.set_item("updated", row.get_item(0)?)?;
        out.set_item("stale", error.is_some())?;
        if let Some(error) = error {
            out.set_item("error", error.value(py).str()?)?;
        }
        Ok(out)
    };
    let has_row = row.is_truthy()?;
    if has_row && clock.call0()?.sub(row.get_item(0)?)?.lt(ttl)? {
        return cached(None);
    }
    let refresh = || -> PyResult<Bound<'py, PyDict>> {
        let payload = fetch.call0()?;
        let updated = clock.call0()?;
        write(&updated, &payload)?;
        let out = PyDict::new(py);
        // Map unpacking in V1 rejects non-mapping values after committing the JSON.
        mapping_extend(&out, &payload)?;
        out.set_item("updated", updated)?;
        out.set_item("stale", false)?;
        Ok(out)
    };
    match refresh() {
        Err(err) if has_row && err.is_instance_of::<PyException>(py) => cached(Some(&err)),
        other => other,
    }
}

fn mapping_extend<'py>(out: &Bound<'py, PyDict>, payload: &Bound<'py, PyAny>) -> PyResult<()> {
    if !payload.hasattr("keys")? {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "'{}' object is not a mapping",
            payload.get_type().name()?
        )));
    }
    // Use dict.update to retain arbitrary mapping keys and their original insertion order.
    out.call_method1("update", (payload,))?;
    Ok(())
}

/// Keep a post-close snapshot until the next session. Never promote an intraday
/// quote to the closing snapshot. A calendar miss uses the weekday schedule.
#[pyfunction]
pub fn radar_rest(now:f64,updated:f64,us:bool,calendar:Option<Vec<String>>)->bool{
    use chrono::{Datelike, Timelike, Days};
    use nas_market_storage::monitor_clock::{local,market_zone};
    let zone=market_zone(us);
    let (Some(n),Some(u))=(local(now,zone),local(updated,zone)) else{return false};
    if updated>now{return false}
    let trading=|day:chrono::NaiveDate| calendar.as_ref().map_or(day.weekday().number_from_monday()<=5,|days|days.contains(&day.to_string()));
    let minute=n.hour()*60+n.minute();
    let close=if us{960}else{900};
    let mut day=n.date_naive();
    let mut threshold=close;
    if trading(day)&&minute>=570{
        if !us&&(690..780).contains(&minute){threshold=690}
        else if minute<close{return false}
    }else{
        for _ in 0..20{
            let Some(prev)=day.checked_sub_days(Days::new(1)) else{return false};
            day=prev;
            if trading(day){break}
        }
        if !trading(day){return false}
    }
    u.date_naive()>day || (u.date_naive()==day && u.hour()*60+u.minute()>=threshold)
}

#[pyfunction]
pub fn radar_snapshot<'py>(
    db: &Obj<'py>,
    key: &Obj<'py>,
    ttl: &Obj<'py>,
    fetch: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    use crate::python_db::with_connection;
    use nas_market_storage::radar::{CREATE, READ, SAVE};
    let py = db.py();
    let row = with_connection(db, |conn| {
        conn.call_method1("execute", (CREATE,))?;
        conn.call_method1("execute", (READ, (key,)))?
            .call_method0("fetchone")
    })?;
    let mut rest=false;
    if let Ok(k)=key.extract::<String>(){
        let mut parts=k.split(':');
        if matches!(parts.next(),Some("heatmap"|"emotion")) && row.is_truthy()? {
            let us=parts.next()==Some("US");
            let now=clock.call0()?.extract::<f64>()?;
            let updated=row.get_item(0)?.extract::<f64>()?;
            let mut calendar=None;
            if let Some(dt)=nas_market_storage::monitor_clock::local(now,nas_market_storage::monitor_clock::market_zone(us)){
                let prefix=if us{"calendar:US:%"}else{"calendar:CN:%"};
                let today=dt.date_naive().to_string();
                let records=with_connection(db,|conn|conn.call_method1("execute",(
                    "SELECT key,payload FROM radar_cache WHERE key LIKE ? ORDER BY updated DESC LIMIT 12",(prefix,)))?.call_method0("fetchall"))?;
                for raw in records.try_iter()?{
                    let r=raw?;
                    let name=r.get_item(0)?.extract::<String>()?;
                    let bounds:Vec<_>=name.split(':').collect();
                    if bounds.len()!=4 || bounds[2]>today.as_str() || bounds[3]<today.as_str(){continue}
                    if let Ok(v)=serde_json::from_str::<serde_json::Value>(&r.get_item(1)?.extract::<String>()?){
                        if let Some(days)=v["days"].as_object().filter(|d|!d.is_empty()){
                            calendar=Some(days.keys().cloned().collect());
                            break
                        }
                    }
                }
            }
            rest=radar_rest(now,updated,us,calendar);
        }
    }
    let keep=PyFloat::new(py,f64::INFINITY);
    cached(
        py,
        if rest{keep.as_any()}else{ttl},
        row,
        fetch,
        |at, payload| {
            with_connection(db, |conn| {
                let opts = PyDict::new(py);
                opts.set_item("allow_nan", false)?;
                let data = py
                    .import("json")?
                    .call_method("dumps", (payload,), Some(&opts))?;
                conn.call_method1("execute", (SAVE, (key, at, data)))?;
                Ok(())
            })
        },
        clock,
    )
}

#[pyfunction]
pub fn radar_save_labels<'py>(
    db: &Obj<'py>,
    source: &Obj<'py>,
    capability: &Obj<'py>,
    labels: &Obj<'py>,
) -> PyResult<()> {
    if !labels.is_truthy()? {
        return Ok(());
    }
    crate::python_db::with_connection(db, |conn| {
        conn.call_method1("execute",("CREATE TABLE IF NOT EXISTS scan_symbol_labels(source TEXT, capability TEXT, symbol TEXT, name TEXT, PRIMARY KEY(source,capability,symbol))",))?;
        let entries = PyList::empty(db.py());
        for row in labels.call_method0("items")?.try_iter()? {
            let (symbol, name): (Obj, Obj) = row?.extract()?;
            if name.is_truthy()? {
                entries.append((source, capability, symbol, name))?;
            }
        }
        conn.call_method1(
            "executemany",
            (
                "INSERT OR REPLACE INTO scan_symbol_labels VALUES(?,?,?,?)",
                entries,
            ),
        )?;
        Ok(())
    })
}

#[pyfunction]
pub fn radar_routed<'py>(
    service: &Obj<'py>,
    capability: &str,
    scope: &Obj<'py>,
    args: &Bound<'py, pyo3::types::PyTuple>,
    select: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = service.py();
    let feed = select.call1((service.getattr("market_data")?, scope, capability))?;
    let params = pyo3::types::PyTuple::new(
        py,
        std::iter::once(scope.clone())
            .chain(args.iter())
            .collect::<Vec<_>>(),
    )?;
    let result = feed.call_method1("feature", (capability,))?.call1(params)?;
    let id = feed.getattr("provider")?.getattr("source_id")?;
    let source = result.call_method1("get", ("source",))?;
    let out = PyDict::new(py);
    mapping_extend(&out, &result)?;
    out.set_item("provider", &id)?;
    out.set_item(
        "source",
        if source.is_truthy()? {
            source
        } else {
            id.clone()
        },
    )?;
    if capability == "catalog"
        && id.ne("opend")?
        && !result.call_method1("get", ("stale",))?.is_truthy()?
    {
        let labels = PyDict::new(py);
        for row in result.get_item("rows")?.try_iter()? {
            let row = row?;
            labels.set_item(row.get_item("symbol")?, row.call_method1("get", ("name",))?)?;
        }
        radar_save_labels(
            &service.getattr("cache")?.getattr("connect_db")?,
            &id,
            "catalog".into_pyobject(py)?.as_any(),
            labels.as_any(),
        )?;
    }
    Ok(out)
}
