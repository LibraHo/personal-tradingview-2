//! Atomic classified VWAP checkpoint, minute sums and daily reports on the caller's SQLite connection.
use crate::capital::{vwap_daily, VwapBatch};
use pyo3::{
    exceptions::{PyKeyError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

const SCHEMA:&str = "
CREATE TABLE IF NOT EXISTS classified_vwap_state(
 symbol TEXT, config TEXT, day TEXT, seq TEXT, segment INTEGER,
 start REAL, end REAL, gap INTEGER, samples INTEGER, excluded INTEGER, PRIMARY KEY(symbol,config,day));
CREATE TABLE IF NOT EXISTS classified_vwap_minutes(
 symbol TEXT, config TEXT, day TEXT, segment INTEGER, time INTEGER,
 size TEXT, direction TEXT, amount REAL, volume REAL, PRIMARY KEY(symbol,config,day,segment,time,size,direction));
CREATE TABLE IF NOT EXISTS classified_vwap_daily_basis(
 symbol TEXT, thresholds TEXT, day TEXT, config TEXT, PRIMARY KEY(symbol,thresholds,day));";
const WRITE_MINUTE: &str = "INSERT INTO classified_vwap_minutes VALUES(?,?,?,?,?,?,?,?,?)
 ON CONFLICT(symbol,config,day,segment,time,size,direction)
 DO UPDATE SET amount=amount+excluded.amount,volume=volume+excluded.volume";
const STATES: &str = "SELECT s.* FROM classified_vwap_state s
 JOIN classified_vwap_daily_basis b ON b.symbol=s.symbol AND b.day=s.day AND b.config=s.config
 WHERE s.symbol=? AND b.thresholds=? AND s.samples>0 ORDER BY s.day";
const TOTALS:&str = "SELECT size,direction,SUM(amount) AS amount,SUM(volume) AS volume
 FROM classified_vwap_minutes WHERE symbol=? AND config=? AND day=? AND segment=? GROUP BY size,direction";

#[pyfunction]
pub fn vwap_thresholds<'py>(symbol: &str, values: &Obj<'py>) -> PyResult<Bound<'py, PyTuple>> {
    let py = values.py();
    let mut result = if symbol.starts_with("US.") {
        [10000., 50000., 200000.]
    } else {
        [40000., 200000., 1000000.]
    };
    if values.is_truthy()? {
        if values.len()? != 3 {
            return Err(PyValueError::new_err("请设置三个递增的成交金额门槛"));
        }
        // Convert the entire sequence before validating so malformed values retain their original errors.
        let parsed: Vec<_> = values
            .try_iter()?
            .map(|v| crate::market_data::finite_number(&v?))
            .collect::<PyResult<_>>()?;
        let invalid = || PyValueError::new_err("金额门槛须为三个递增的正数，最大 1 万亿");
        for (slot, n) in result.iter_mut().zip(parsed) {
            *slot = n.filter(|v| *v > 0. && *v <= 1e12).ok_or_else(invalid)?;
        }
        if !(result[0] < result[1] && result[1] < result[2]) {
            return Err(invalid());
        }
    }
    PyTuple::new(py, result)
}

fn configured(state: &Obj<'_>, json: &Obj<'_>, limits: &Obj<'_>) -> PyResult<bool> {
    let py = state.py();
    let compare = || -> PyResult<bool> {
        let cfg = json.call_method1("loads", (state.get_item("config")?,))?;
        Ok(cfg.call_method1("get", ("v",))?.eq(2)?
            && py
                .get_type::<PyTuple>()
                .call1((cfg.get_item("thresholds")?,))?
                .eq(limits)?)
    };
    match compare() {
        Err(e)
            if e.is_instance_of::<PyValueError>(py)
                || e.is_instance_of::<PyTypeError>(py)
                || e.is_instance_of::<PyKeyError>(py) =>
        {
            Ok(false)
        }
        value => value,
    }
}

#[pyfunction]
pub fn vwap_daily_points<'py>(
    db: &Obj<'py>,
    symbol: &str,
    limits: &Obj<'py>,
    direction: &str,
    zone: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    let json = py.import("json")?;
    let limits = py.get_type::<PyTuple>().call1((limits,))?;
    let states = db
        .call_method1(
            "execute",
            (STATES, (symbol, json.call_method1("dumps", (&limits,))?)),
        )?
        .call_method0("fetchall")?;
    let mut days = std::collections::BTreeMap::<String, Obj<'py>>::new();
    for state in states.try_iter()? {
        let state = state?;
        if !configured(&state, &json, &limits)? {
            continue;
        }
        let day = state.get_item("day")?.extract::<String>()?;
        let end = |row: &Obj<'py>| -> PyResult<Obj<'py>> {
            let n = row.get_item("end")?;
            if n.is_truthy()? {
                Ok(n)
            } else {
                Ok(0i32.into_pyobject(py)?.into_any())
            }
        };
        if let Some(previous) = days.get(&day) {
            if !end(&state)?.gt(end(previous)?)? {
                continue;
            }
        }
        days.insert(day, state);
    }
    let datetime = py.import("datetime")?.getattr("datetime")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("tzinfo", zone)?;
    let points = PyList::empty(py);
    for (day, state) in days {
        let rows = db
            .call_method1(
                "execute",
                (
                    TOTALS,
                    (
                        symbol,
                        state.get_item("config")?,
                        &day,
                        state.get_item("segment")?,
                    ),
                ),
            )?
            .call_method0("fetchall")?
            .downcast_into::<PyList>()?;
        let summary = vwap_daily(&rows, direction)?;
        let instant = datetime
            .call_method1("fromisoformat", (&day,))?
            .call_method("replace", (), Some(&kwargs))?
            .call_method0("timestamp")?;
        let point = PyDict::new(py);
        point.set_item(
            "time",
            py.get_type::<pyo3::types::PyInt>().call1((instant,))?,
        )?;
        point.set_item("trade_date", day)?;
        point.set_item("values", summary.get_item(0)?)?;
        point.set_item("weights", summary.get_item(1)?)?;
        point.set_item("partial", true)?;
        point.set_item("sample_count", state.get_item("samples")?)?;
        point.set_item("gap", state.get_item("gap")?.is_truthy()?)?;
        point.set_item("coverage_start", state.get_item("start")?)?;
        point.set_item("coverage_end", state.get_item("end")?)?;
        points.append(point)?;
    }
    Ok(points)
}

#[pyfunction]
pub fn vwap_checkpoint<'py>(
    batch: &VwapBatch,
    db: &Obj<'py>,
    symbol: &str,
    config: &str,
    limits: &Obj<'py>,
    direction: &str,
    close: &Obj<'py>,
    zone: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    let result = PyDict::new(py);
    let state = PyDict::new(py);
    state.set_item("seq", "-1")?;
    state.set_item("segment", 0)?;
    for k in ["start", "end"] {
        state.set_item(k, py.None())?;
    }
    for k in ["gap", "samples", "excluded"] {
        state.set_item(k, 0)?;
    }
    let currency = if symbol.starts_with("US.") {
        "USD"
    } else {
        "CNY"
    };
    result.set_item("symbol", symbol)?;
    result.set_item("cycle", "intraday")?;
    if let Some(day) = &batch.day {
        result.set_item("source", "moomoo OpenD")?;
        db.call_method1("executescript", (SCHEMA,))?;
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        let old = db
            .call_method1(
                "execute",
                (
                    "SELECT * FROM classified_vwap_state WHERE symbol=? AND config=? AND day=?",
                    (symbol, config, day),
                ),
            )?
            .call_method0("fetchone")?;
        if !old.is_none() {
            state.call_method1("update", (&old,))?;
        }
        let writes = batch.classify(
            &state,
            !old.is_none(),
            symbol,
            config,
            limits.extract()?,
            close,
        )?;
        db.call_method1("executemany", (WRITE_MINUTE, writes))?;
        let row = state.as_any();
        db.call_method1(
            "execute",
            (
                "INSERT OR REPLACE INTO classified_vwap_state VALUES(?,?,?,?,?,?,?,?,?,?)",
                (
                    symbol,
                    config,
                    day,
                    row.get_item("seq")?,
                    row.get_item("segment")?,
                    row.get_item("start")?,
                    row.get_item("end")?,
                    row.get_item("gap")?,
                    row.get_item("samples")?,
                    row.get_item("excluded")?,
                ),
            ),
        )?;
        let encoded = py.import("json")?.call_method1("dumps", (limits,))?;
        db.call_method1(
            "execute",
            (
                "INSERT OR REPLACE INTO classified_vwap_daily_basis VALUES(?,?,?,?)",
                (symbol, encoded, day, config),
            ),
        )?;
        let rows = db
            .call_method1(
                "execute",
                (
                    "SELECT time,size,direction,amount,volume FROM classified_vwap_minutes
            WHERE symbol=? AND config=? AND day=? AND segment=? ORDER BY time",
                    (symbol, config, day, row.get_item("segment")?),
                ),
            )?
            .call_method0("fetchall")?
            .downcast_into::<PyList>()?;
        let calendar = py.import("datetime")?;
        let date = calendar
            .getattr("datetime")?
            .call_method1("fromisoformat", (day,))?
            .call_method0("date")?;
        let cutoff = date
            .sub(calendar.getattr("timedelta")?.call1((7,))?)?
            .str()?;
        for table in [
            "classified_vwap_state",
            "classified_vwap_minutes",
            "classified_vwap_daily_basis",
        ] {
            db.call_method1(
                "execute",
                (format!("DELETE FROM {table} WHERE day < ?"), (&cutoff,)),
            )?;
        }
        // Minute projection runs after the caller commits, as in the original reader.
        result.set_item("points", rows)?;
        result.set_item(
            "daily_points",
            vwap_daily_points(db, symbol, limits, direction, zone)?,
        )?;
        result.set_item("trade_date", day)?;
        result.set_item("currency", currency)?;
        result.set_item("partial", true)?;
        result.set_item("gap", row.get_item("gap")?.is_truthy()?)?;
    } else {
        let exists=db.call_method1("execute",("SELECT 1 FROM sqlite_master WHERE type='table' AND name='classified_vwap_daily_basis'",))?.call_method0("fetchone")?.is_truthy()?;
        result.set_item("points", PyList::empty(py))?;
        result.set_item(
            "daily_points",
            if exists {
                vwap_daily_points(db, symbol, limits, direction, zone)?
            } else {
                PyList::empty(py)
            },
        )?;
        result.set_item("currency", currency)?;
        result.set_item("price_basis", "none")?;
        result.set_item("partial", true)?;
    }
    result.set_item("sample_count", state.as_any().get_item("samples")?)?;
    result.set_item("excluded_count", state.as_any().get_item("excluded")?)?;
    if batch.day.is_none() {
        result.set_item("gap", false)?;
        result.set_item("trade_date", py.None())?;
    }
    result.set_item("coverage_start", state.as_any().get_item("start")?)?;
    result.set_item("coverage_end", state.as_any().get_item("end")?)?;
    result.set_item("thresholds", limits)?;
    result.set_item("direction", direction)?;
    result.set_item("price_basis", "none")?;
    result.set_item("source", "moomoo OpenD")?;
    Ok(result)
}
