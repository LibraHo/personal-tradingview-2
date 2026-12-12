//! Convert SDK rows into the journal's broker-independent positions and fills.
use crate::market_data::number;
use crate::order_preview::{denied, get};
use pyo3::{
    exceptions::{PyOverflowError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString},
};

fn reject(py: Python<'_>, detail: &str) -> PyResult<PyErr> {
    Ok(denied(
        &py.import("app.broker_provider")?.getattr("ArchiveError")?,
        detail,
    ))
}

fn default_if_empty<'py>(
    value: Bound<'py, PyAny>,
    fallback: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    Ok(if value.is_truthy()? { value } else { fallback })
}

#[pyfunction]
pub fn archive_instrument<'py>(
    py: Python<'py>,
    row: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let module = py.import("app.opend_broker")?;
    let code = default_if_empty(get(row, "code")?, PyString::new(py, "").into_any())?;
    let contract = module
        .getattr("OPTION")?
        .call_method1("fullmatch", (&code,))?;
    let out = PyDict::new(py);
    let us_stock = module.getattr("_US_STOCK")?;
    if contract.is_none() {
        if us_stock.call_method1("fullmatch", (&code,))?.is_none() {
            return Err(reject(py, "券商返回了无法识别的美股证券代码")?);
        }
        out.set_item("kind", "stock")?;
        out.set_item("symbol", &code)?;
    } else {
        let groups = contract.call_method0("groups")?;
        let expiry: String = groups.get_item(1)?.extract()?;
        // The shared ledger pattern accepts Unicode decimal digits.
        let digits: Vec<char> = expiry.chars().collect();
        let pair = |i: usize| digits[i..i + 2].iter().collect::<String>();
        let date = format!("20{}-{}-{}", pair(0), pair(2), pair(4));
        let expiry = match module
            .getattr("date")?
            .call_method1("fromisoformat", (date,))
        {
            Ok(day) => day.call_method0("isoformat")?,
            Err(error) if error.is_instance_of::<PyValueError>(py) => {
                let invalid = reject(py, "期权合约到期日无法识别")?;
                invalid.set_cause(py, Some(error));
                return Err(invalid);
            }
            Err(error) => return Err(error),
        };
        let owner = default_if_empty(get(row, "stock_owner")?, groups.get_item(0)?)?;
        let strike = py
            .get_type::<PyInt>()
            .call1((groups.get_item(3)?,))?
            .extract::<i64>()?;
        if us_stock.call_method1("fullmatch", (&owner,))?.is_none() || strike == 0 {
            return Err(reject(py, "期权标的或行权价无法识别")?);
        }
        out.set_item("kind", "option")?;
        out.set_item("symbol", owner)?;
        out.set_item("code", &code)?;
        out.set_item("expiry", expiry)?;
        out.set_item("strike", strike as f64 / 1000.)?;
        out.set_item("right", groups.get_item(2)?)?;
    }
    out.set_item("code", code)?;
    Ok(out)
}

#[pyfunction]
pub fn archive_finite(value: &Bound<'_, PyAny>, label: &str) -> PyResult<f64> {
    let py = value.py();
    match number(value) {
        Ok(n) if n.is_finite() && !value.is_instance_of::<PyBool>() => return Ok(n),
        Err(e)
            if !(e.is_instance_of::<PyValueError>(py)
                || e.is_instance_of::<PyTypeError>(py)
                || e.is_instance_of::<PyOverflowError>(py)) =>
        {
            return Err(e)
        }
        _ => {}
    }
    Err(reject(py, &format!("券商返回的{label}无效"))?)
}

#[pyfunction]
pub fn archive_position<'py>(
    py: Python<'py>,
    row: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let result = archive_instrument(py, row)?;
    let qty = archive_finite(&get(row, "qty")?, "持仓数量")?;
    result.set_item(
        "qty",
        if get(row, "position_side")?.eq("SHORT")? {
            -qty.abs()
        } else {
            qty
        },
    )?;
    let average = get(row, "average_cost")?;
    if !average.is_none() {
        result.set_item("cost", archive_finite(&average, "持仓成本")?)?;
    } else if get(row, "cost_price_valid")?.is_truthy()? {
        result.set_item(
            "cost",
            archive_finite(&get(row, "cost_price")?, "持仓成本")?,
        )?;
    }
    Ok(result)
}

// Standard OpenD timestamps are exchange-local wall times. Use the same fold
// as Python's ZoneInfo for repeated and skipped times at the DST boundary.
fn local_time(text: &str) -> Option<String> {
    use chrono::{Datelike, FixedOffset, NaiveDateTime, Timelike};
    let (stamp, fraction) = text.split_once('.').unwrap_or((text, ""));
    if stamp.len() != 19
        || !stamp.is_ascii()
        || (text.len() != stamp.len() && fraction.is_empty())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || !stamp.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ' || c == b'T',
            13 | 16 => c == b':',
            _ => c.is_ascii_digit(),
        })
    {
        return None;
    }
    let local =
        NaiveDateTime::parse_from_str(&stamp.replace('T', " "), "%Y-%m-%d %H:%M:%S").ok()?;
    if local.year() < 1 || local.nanosecond() != 0 {
        return None;
    }
    let epoch = crate::calendar::wall_timestamp(chrono_tz::America::New_York, local)?;
    let offset = FixedOffset::east_opt((local.and_utc().timestamp() - epoch).try_into().ok()?)?;
    let micros = fraction
        .bytes()
        .take(6)
        .fold(0, |n, c| n * 10 + u32::from(c - b'0'))
        * 10u32.pow(6 - fraction.len().min(6) as u32);
    let stamp = stamp.replace(' ', "T");
    Some(if micros == 0 {
        format!("{stamp}{offset}")
    } else {
        format!("{stamp}.{micros:06}{offset}")
    })
}

#[pyfunction]
pub fn archive_fill<'py>(py: Python<'py>, row: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
    let id = get(row, "deal_id")?;
    if id.is_instance_of::<PyBool>()
        || !(id.is_instance_of::<PyInt>() || id.is_instance_of::<PyString>())
        || !id.str()?.call_method0("strip")?.is_truthy()?
    {
        return Err(reject(py, "券商成交编号缺失或精度不明确")?);
    }
    let status = get(row, "status")?;
    let result = PyDict::new(py);
    result.set_item("broker_id", id.str()?)?;
    result.set_item("broker_status", &status)?;
    if status.eq("CANCELLED")? {
        return Ok(result);
    }
    status.hash()?;
    if !(status.eq("OK")? || status.eq("CHANGED")?) {
        return Err(reject(py, "出现无法归档的券商成交状态")?);
    }
    let side = get(row, "trd_side")?;
    side.hash()?;
    if !(side.eq("BUY")? || side.eq("BUY_BACK")? || side.eq("SELL")? || side.eq("SELL_SHORT")?) {
        return Err(reject(py, "券商成交方向无法识别")?);
    }
    let time = get(row, "create_time")?;
    let at = match time
        .downcast_exact::<PyString>()
        .ok()
        .and_then(|s| local_time(&s.to_cow().ok()?))
    {
        Some(local) => PyString::new(py, &local).into_any(),
        None => archive_time(&time)?,
    };
    result.update(archive_instrument(py, row)?.as_mapping())?;
    result.set_item("at", at)?;
    result.set_item("side", side)?;
    result.set_item("price", archive_finite(&get(row, "price")?, "成交价格")?)?;
    result.set_item("qty", archive_finite(&get(row, "qty")?, "成交数量")?)?;
    Ok(result)
}

fn nullable_scalar(value: Bound<'_, PyAny>) -> PyResult<Bound<'_, PyAny>> {
    if value.is_instance_of::<PyFloat>() && !value.extract::<f64>()?.is_finite() {
        Ok(value.py().None().into_bound(value.py()))
    } else {
        Ok(value)
    }
}

#[pyfunction]
pub fn broker_records<'py>(
    py: Python<'py>,
    frame: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let result = PyList::empty(py);
    for row in frame.call_method1("to_dict", ("records",))?.try_iter()? {
        let out = PyDict::new(py);
        for item in row?.call_method0("items")?.try_iter()? {
            let pair = item?;
            let key = pair.get_item(0)?;
            let value = pair.get_item(1)?;
            let converted = if key.eq("acc_id")? || key.eq("order_id")? || key.eq("position_id")? {
                value.str()?.into_any()
            } else if value.hasattr("item")? {
                nullable_scalar(value.call_method0("item")?)?
            } else if value.is_instance_of::<PyFloat>() {
                nullable_scalar(value)?
            } else if value.is_none()
                || value.is_instance_of::<PyInt>()
                || value.is_instance_of::<PyString>()
                || value.is_instance_of::<PyList>()
            {
                value
            } else {
                value.str()?.into_any()
            };
            out.set_item(key, converted)?;
        }
        result.append(out)?;
    }
    Ok(result)
}

/// Use the runtime's ISO parser for offset-bearing or non-standard SDK timestamps. Normalise
/// fractional seconds to the six digits accepted by every supported interpreter.
#[pyfunction]
pub fn archive_time<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::PySlice;
    let py = value.py();
    let parse = || -> PyResult<Bound<'py, PyAny>> {
        let raw = value.str()?;
        let matches = py
            .import("re")?
            .call_method1("finditer", (r"(?<=\d:\d\d)\.(\d+)(?=Z|[+-]|$)", &raw))?;
        let parts = PyList::empty(py);
        let mut start = 0isize;
        for found in matches.try_iter()? {
            let found = found?;
            let (from, to) = found.call_method0("span")?.extract::<(isize, isize)>()?;
            parts.append(raw.get_item(PySlice::new(py, start, from, 1))?)?;
            parts.append(".")?;
            let fraction = found
                .get_item(1)?
                .get_item(PySlice::new(py, 0, 6, 1))?
                .call_method1("ljust", (6, "0"))?;
            parts.append(fraction)?;
            start = to;
        }
        parts.append(raw.get_item(PySlice::new(py, start, isize::MAX, 1))?)?;
        let text = PyString::new(py, "").call_method1("join", (parts,))?;
        let iso = if text.call_method1("endswith", ("Z",))?.is_truthy()? {
            text.call_method1("removesuffix", ("Z",))?.add("+00:00")?
        } else {
            text
        };
        py.import("datetime")?
            .getattr("datetime")?
            .call_method1("fromisoformat", (iso,))
    };
    let mut at = match parse() {
        Err(cause) if cause.is_instance_of::<PyValueError>(py) => {
            let err = reject(py, "券商成交时间无效")?;
            err.set_cause(py, Some(cause));
            return Err(err);
        }
        other => other?,
    };
    if at.getattr("tzinfo")?.is_none() {
        let opts = PyDict::new(py);
        opts.set_item("tzinfo", py.import("app.opend_broker")?.getattr("ET")?)?;
        at = at.call_method("replace", (), Some(&opts))?;
    }
    at.call_method0("isoformat")
}
