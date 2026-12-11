//! Translate vendor OHLC and snapshots to the public market-data contract.
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PySet, PyString},
};

pub(super) fn number(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    if let Ok(v) = value.downcast_exact::<PyFloat>() {
        return Ok(v.value());
    }
    // Vendor data may include numeric text, Decimal or a scalar with __float__.
    value.py().get_type::<PyFloat>().call1((value,))?.extract()
}

pub(super) fn optional(
    value: Option<Bound<'_, PyAny>>,
    nonnegative: bool,
) -> PyResult<Option<f64>> {
    let Some(value) = value.filter(|v| !v.is_none()) else {
        return Ok(None);
    };
    match number(&value) {
        Ok(v) => Ok((v.is_finite() && (!nonnegative || v >= 0.0)).then_some(v)),
        Err(e)
            if e.is_instance_of::<PyTypeError>(value.py())
                || e.is_instance_of::<PyValueError>(value.py()) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn field_name(name: &Bound<'_, PyAny>) -> PyResult<bool> {
    if !name.is_instance_of::<PyString>() {
        // Retain the Python regexp's TypeError for malformed non-string keys.
        name.py()
            .import("re")?
            .call_method1("fullmatch", ("[a-z][a-z0-9_]{0,63}", name))?;
        return Ok(false);
    }
    let Ok(s) = name.extract::<String>() else {
        return Ok(false);
    };
    let bytes = s.as_bytes();
    Ok((1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_'))
}

pub(super) const PRICE_FIELDS: [&str; 4] = ["open", "high", "low", "close"];

pub(super) fn prices<'py>(
    mut field: impl FnMut(usize) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<[f64; 4]> {
    let mut values = [0.; 4];
    for (i, price) in values.iter_mut().enumerate() {
        *price = number(&field(i)?)?;
    }
    if values.iter().all(|v| v.is_finite()) {
        Ok(values)
    } else {
        Err(PyValueError::new_err("行情源返回了无效 OHLC 价格"))
    }
}

#[pyfunction]
pub fn normalize_bar<'py>(
    py: Python<'py>,
    row: &Bound<'py, PyDict>,
    key: &Bound<'py, PyAny>,
    adjustment: &Bound<'py, PyAny>,
    chips: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let bar = PyDict::new(py);
    let values = prices(|i| row.as_any().get_item(PRICE_FIELDS[i]))?;
    for (field, price) in PRICE_FIELDS.into_iter().zip(values) {
        bar.set_item(field, price)?;
    }
    let stamp = row.as_any().get_item("time")?;
    if !stamp.is_instance_of::<PyInt>() || !stamp.gt(0)? || !stamp.lt(10_000_000_000_i64)? {
        return Err(PyValueError::new_err("K 线时间须为 UTC Unix 秒"));
    }
    bar.set_item("time", &stamp)?;
    let fields = PyDict::new(py);
    if let Some(extra) = row.get_item("fields")? {
        for entry in extra.call_method0("items")?.try_iter()? {
            let (name, value): (Bound<'_, PyAny>, Bound<'_, PyAny>) = entry?.extract()?;
            if !field_name(&name)? {
                return Err(PyValueError::new_err("扩展行情字段名无效"));
            }
            if (value.is_exact_instance_of::<PyFloat>() || value.is_exact_instance_of::<PyInt>())
                && number(&value)?.is_finite()
            {
                fields.set_item(name, value)?;
            } else {
                fields.set_item(name, py.None())?;
            }
        }
    }
    if let Some(distribution) = row.get_item("chip_distribution")? {
        for name in ["chip_winner_95", "chip_cost_85"] {
            if fields.contains(name)? {
                fields.del_item(name)?;
            }
        }
        let close = bar.as_any().get_item("close")?;
        let derived = chips.call1((distribution, key, adjustment, stamp, close))?;
        fields.update(derived.downcast::<PyDict>()?.as_mapping())?;
    }
    for (field, bounded) in [("chip_winner_95", true), ("chip_cost_85", false)] {
        if let Some(v) = fields.get_item(field)?.filter(|v| !v.is_none()) {
            if (bounded && (v.lt(0)? || v.gt(1)?)) || (!bounded && v.le(0)?) {
                fields.set_item(field, py.None())?;
            }
        }
    }
    bar.set_item("fields", fields)?;
    for field in ["volume", "turnover"] {
        bar.set_item(field, optional(row.get_item(field)?, true)?)?;
    }
    Ok(bar)
}

#[pyfunction]
pub fn normalize_snapshots<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyAny>,
    requested: &Bound<'py, PySet>,
    provider: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let quotes = PyList::empty(py);
    for incoming in rows.try_iter()? {
        let row = incoming?;
        let get = |key| -> PyResult<Bound<'py, PyAny>> {
            if let Ok(dict) = row.downcast_exact::<PyDict>() {
                return Ok(dict
                    .get_item(key)?
                    .unwrap_or_else(|| py.None().into_bound(py)));
            }
            row.call_method1("get", (key,))
        };
        let symbol = get("symbol")?;
        if !requested.contains(&symbol)? {
            return Err(PyValueError::new_err("行情快照返回的证券代码与请求不符"));
        }
        let quote = PyDict::new(py);
        quote.set_item("symbol", symbol)?;
        for field in ["name", "update_time"] {
            let v = get(field)?;
            if v.is_truthy()? {
                quote.set_item(field, v.str()?)?;
            } else {
                quote.set_item(field, "")?;
            }
        }
        for field in [
            "price",
            "change_percent",
            "pre_price",
            "pre_change_percent",
            "after_price",
            "after_change_percent",
            "overnight_price",
            "overnight_change_percent",
        ] {
            quote.set_item(field, optional(Some(get(field)?), false)?)?;
        }
        quote.set_item("provider", provider)?;
        quotes.append(quote)?;
    }
    Ok(quotes)
}

/// Compute historical WINNER(95% of close) and COST(85%) on one matched histogram.
/// Keep the original price object for COST, including integer and float ties.
#[pyfunction]
pub fn chip_levels<'py>(
    py: Python<'py>,
    levels: &Bound<'py, PyList>,
    close: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    use pyo3::types::PyTuple;
    let result = PyDict::new(py);
    let mut prices = Vec::with_capacity(levels.len());
    let mut total = 0u128;
    for point in levels.iter() {
        if !point.is_exact_instance_of::<PyTuple>() && !point.is_exact_instance_of::<PyList>() {
            // A sequence subclass can override iteration and indexing.
            return Ok(None);
        }
        if point.len()? != 2 {
            return Ok(Some(result));
        }
        let price = point.get_item(0)?;
        let shares = point.get_item(1)?;
        if !price.is_exact_instance_of::<PyInt>() && !price.is_exact_instance_of::<PyFloat>() {
            return Ok(Some(result));
        }
        let value = number(&price)?;
        if !value.is_finite()
            || value <= 0.0
            || !shares.is_exact_instance_of::<PyInt>()
            || shares.lt(0)?
        {
            return Ok(Some(result));
        }
        if price.is_exact_instance_of::<PyInt>() && price.gt(1_u64 << 53)? {
            return Ok(None);
        }
        let Ok(shares) = shares.extract::<u64>() else {
            return Ok(None);
        };
        total += u128::from(shares);
        prices.push((value, shares, price));
    }
    if total == 0 {
        return Ok(Some(result));
    }

    // Decimal(str(...)) uses the caller's decimal context for the threshold.
    // In particular, a price exactly at 95% does not belong to profitable shares.
    let decimal = py.import("decimal")?.getattr("Decimal")?;
    let threshold = decimal
        .call1((close.str()?,))?
        .mul(decimal.call1(("0.95",))?)?;
    let mut profitable = 0u128;
    for (_, shares, price) in &prices {
        if decimal.call1((price.str()?,))?.lt(&threshold)? {
            profitable += u128::from(*shares);
        }
    }
    prices.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let target = total / 100 * 85 + (total % 100 * 85).div_ceil(100);
    let mut cumulative = 0u128;
    for (_, shares, price) in prices {
        cumulative += u128::from(shares);
        if cumulative >= target {
            let ratio = profitable
                .into_pyobject(py)?
                .call_method1("__truediv__", (total,))?;
            result.set_item("chip_winner_95", ratio)?;
            result.set_item("chip_cost_85", price)?;
            break;
        }
    }
    Ok(Some(result))
}

/// Normalize a whole vendor response before saving or publishing any part of it.
#[pyfunction]
pub fn quote_bars<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    adjustment: &Bound<'py, PyAny>,
    feed: &Bound<'py, PyAny>,
    normalize: &Bound<'py, PyAny>,
    chips: &Bound<'py, PyAny>,
    native: bool,
) -> PyResult<Bound<'py, PyList>> {
    let bars = PyList::empty(py);
    for item in rows.try_iter()? {
        let row = item?;
        let basis = if feed.is_none() {
            adjustment.clone()
        } else {
            feed.getattr("adjustment")?
        };
        if native {
            if let Ok(dict) = row.downcast_exact::<PyDict>() {
                if dict
                    .get_item("fields")?
                    .is_none_or(|v| v.is_exact_instance_of::<PyDict>())
                {
                    bars.append(normalize_bar(py, dict, key, &basis, chips)?)?;
                    continue;
                }
            }
        }
        bars.append(normalize.call1((row, key, basis))?)?;
    }
    Ok(bars)
}

#[pyfunction]
pub fn fetch_quote_history<'py>(
    py: Python<'py>,
    feed: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    days: &Bound<'py, PyAny>,
    end: &Bound<'py, PyAny>,
    now: f64,
    normalize: &Bound<'py, PyAny>,
    chips: &Bound<'py, PyAny>,
    native: bool,
) -> PyResult<usize> {
    let fetch = feed.call_method1("feature", ("fetch_bars",))?;
    let rows = fetch.call1((key, days, end, feed.getattr("adjustment")?))?;
    let bars = quote_bars(
        py,
        &rows,
        key,
        &py.None().into_bound(py),
        feed,
        normalize,
        chips,
        native,
    )?;
    for bar in &bars {
        bar.set_item("observed_at", now)?;
    }
    feed.call_method1("save", (key, &bars))?;
    Ok(bars.len())
}
