//! Normalize board membership, heat-map snapshots and exchange breadth.
use crate::market_data::optional;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};

fn symbol(code: &str, members: bool) -> bool {
    let Some((market, suffix)) = code.split_once('.') else {
        return false;
    };
    if !matches!(market, "SH" | "SZ" | "US") {
        return false;
    }
    if members && market == "US" {
        return (1..=12).contains(&suffix.len())
            && suffix
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.');
    }
    if members && suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_digit()) {
        return true;
    }
    suffix
        .strip_prefix("BK")
        .or_else(|| suffix.strip_prefix("LIST"))
        .is_some_and(|digits| {
            (1..=10).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit())
        })
}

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
            .is_ok_and(|s| symbol(&s, mode == "members"))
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
