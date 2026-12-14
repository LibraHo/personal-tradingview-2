//! Validation and migration of chart drawings from both workspace formats.
use pyo3::{
    exceptions::{PyKeyError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PySet, PyString},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
pub(super) const KINDS: [(&str, &str); 4] = [
    ("horizontal", "drawings"),
    ("trend", "trends"),
    ("fib", "fibos"),
    ("measure", "measures"),
];
const STYLE: &str = "画线颜色、粗细、线型或显隐格式不正确";
const POINTS: &str = "需要两个有效端点，价格须大于零，time 使用 Unix 秒";
const LEVELS: &str = "比例须为 0–4.236 的数值，最多 32 条";
const COLORS: &str = "比例颜色格式不正确";

fn valid_color(value: &Obj<'_>) -> bool {
    value.extract::<String>().is_ok_and(|s| {
        s.len() == 7
            && s.as_bytes()[0] == b'#'
            && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    })
}

fn finite(value: &Obj<'_>) -> PyResult<bool> {
    Ok(!value.is_instance_of::<PyBool>()
        && (value.is_instance_of::<PyInt>() || value.is_instance_of::<PyFloat>())
        && value.extract::<f64>()?.is_finite())
}

fn present<'py>(dict: &Bound<'py, PyDict>, key: &str) -> PyResult<Obj<'py>> {
    Ok(dict
        .get_item(key)?
        .unwrap_or_else(|| dict.py().None().into_bound(dict.py())))
}

fn clean_points<'py>(
    py: Python<'py>,
    raw: &Bound<'py, PyDict>,
    kind: &str,
) -> PyResult<Bound<'py, PyList>> {
    let value = present(raw, "points")?;
    let points = value
        .downcast::<PyList>()
        .map_err(|_| PyValueError::new_err(POINTS))?;
    if points.len() != 2 {
        return Err(PyValueError::new_err(POINTS));
    }
    let clean = PyList::empty(py);
    for row in points {
        let point = row
            .downcast::<PyDict>()
            .map_err(|_| PyValueError::new_err(POINTS))?;
        let time = present(point, "time")?;
        if !finite(&time)? || !time.gt(0)? || !time.le(4102444800u64)? {
            return Err(PyValueError::new_err(POINTS));
        }
        let price = present(point, "price")?;
        if !finite(&price)? || !price.gt(0)? {
            return Err(PyValueError::new_err(POINTS));
        }
        let item = PyDict::new(py);
        item.set_item("time", time)?;
        item.set_item("price", price)?;
        clean.append(item)?;
    }
    if kind != "measure"
        && clean
            .get_item(0)?
            .get_item("time")?
            .eq(clean.get_item(1)?.get_item("time")?)?
    {
        return Err(PyValueError::new_err(
            "需要两个时间不同、价格大于零的端点，time 使用 Unix 秒",
        ));
    }
    Ok(clean)
}

fn fib_style<'py>(
    raw: &Bound<'py, PyDict>,
    out: &Bound<'py, PyDict>,
    strict: bool,
) -> PyResult<()> {
    let py = raw.py();
    if let Some(levels) = raw.get_item("levels")? {
        let levels = levels
            .downcast::<PyList>()
            .map_err(|_| PyValueError::new_err(LEVELS))?;
        if levels.len() > 32 {
            return Err(PyValueError::new_err(LEVELS));
        }
        let result = PyList::empty(py);
        let seen = PySet::empty(py)?;
        for level in levels {
            if !finite(&level)? || level.lt(0)? || level.gt(4.236)? {
                return Err(PyValueError::new_err(LEVELS));
            }
            if !seen.contains(&level)? {
                seen.add(&level)?;
                result.append(level)?;
            }
        }
        out.set_item("levels", result)?;
    }
    let colors = PyDict::new(py);
    out.set_item("levelColors", &colors)?;
    let Some(value) = raw.get_item("levelColors")? else {
        return Ok(());
    };
    let entries = value
        .downcast::<PyDict>()
        .map_err(|_| PyValueError::new_err(COLORS))?;
    if entries.len() > 64 {
        return Err(PyValueError::new_err(COLORS));
    }
    let float = py.get_type::<PyFloat>();
    for (ratio, color) in entries {
        let number = match float.call1((ratio,)) {
            Ok(v) => Some(v.extract::<f64>()?),
            Err(e)
                if e.is_instance_of::<PyValueError>(py) || e.is_instance_of::<PyTypeError>(py) =>
            {
                None
            }
            Err(e) => return Err(e),
        };
        if let Some(n) = number.filter(|n| (0.0..=4.236).contains(n) && valid_color(&color)) {
            let key = if n.fract() == 0. {
                (n as i32).to_string()
            } else {
                PyFloat::new(py, n).str()?.to_string()
            };
            colors.set_item(key, color)?;
        } else if strict {
            return Err(PyValueError::new_err(COLORS));
        }
    }
    Ok(())
}

#[pyfunction]
#[pyo3(signature=(raw,kind,identifier,strict=false))]
pub fn clean_object<'py>(
    raw: &Obj<'py>,
    kind: &str,
    identifier: &Obj<'py>,
    strict: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let py = raw.py();
    let (color, extra): (&str, &[&str]) = match kind {
        "horizontal" => ("#c6d6e7", &["price"]),
        "trend" => ("#e3b76b", &["points", "extend"]),
        "fib" => ("#739dde", &["points", "levels", "levelColors"]),
        "measure" => ("#40bba8", &["points", "axis"]),
        _ => return Err(PyKeyError::new_err(kind.to_owned())),
    };
    let error = || PyValueError::new_err("画线字段不正确");
    let raw = raw.downcast::<PyDict>().map_err(|_| error())?;
    if strict
        && raw.keys().iter().any(|k| {
            !k.extract::<String>().is_ok_and(|name| {
                matches!(
                    name.as_str(),
                    "id" | "timeframeScope" | "color" | "lineWidth" | "lineStyle" | "visible"
                ) || extra.contains(&name.as_str())
            })
        })
    {
        return Err(error());
    }
    let out = PyDict::new(py);
    out.set_item("id", identifier)?;
    let scope = raw.call_method1("get", ("timeframeScope", "current"))?;
    if strict && !scope.eq("current")? && !scope.eq("all")? {
        return Err(PyValueError::new_err("周期显示范围须为 current 或 all"));
    }
    out.set_item(
        "timeframeScope",
        if scope.eq("all")? { "all" } else { "current" },
    )?;
    let solid = matches!(kind, "trend" | "measure");
    for (key, default) in [
        ("color", color.into_bound_py_any(py)?),
        (
            "lineWidth",
            (if solid { 2 } else { 1 }).into_bound_py_any(py)?,
        ),
        (
            "lineStyle",
            (if solid { 0 } else { 2 }).into_bound_py_any(py)?,
        ),
        ("visible", true.into_bound_py_any(py)?),
    ] {
        let value = raw.get_item(key)?.unwrap_or_else(|| default.clone());
        let valid = match key {
            "color" => valid_color(&value),
            "visible" => value.is_instance_of::<PyBool>(),
            _ => {
                value.is_exact_instance_of::<PyInt>()
                    && value.extract::<i32>().is_ok_and(|n| {
                        if key == "lineWidth" {
                            (1..=4).contains(&n)
                        } else {
                            (0..=2).contains(&n)
                        }
                    })
            }
        };
        if strict && !valid {
            return Err(PyValueError::new_err(STYLE));
        }
        out.set_item(key, if valid { value } else { default })?;
    }
    if kind == "horizontal" {
        let price = present(raw, "price")?;
        if !finite(&price)? || price.le(0)? {
            return Err(PyValueError::new_err("价格必须大于零"));
        }
        out.set_item("price", price)?;
        return Ok(out);
    }
    let points = clean_points(py, raw, kind)?;
    out.set_item("points", &points)?;
    match kind {
        "measure" => {
            let a = points.get_item(0)?;
            let b = points.get_item(1)?;
            let same_time = a.get_item("time")?.eq(b.get_item("time")?)?;
            let same_price = a.get_item("price")?.eq(b.get_item("price")?)?;
            let axis = present(raw, "axis")?;
            if !(axis.eq("horizontal")? && !same_time && same_price
                || axis.eq("vertical")? && same_time && !same_price)
            {
                return Err(PyValueError::new_err(
                    "水平测量须同价异时，垂直测量须同时异价",
                ));
            }
            out.set_item("axis", axis)?;
        }
        "trend" => {
            let extend = raw.call_method1("get", ("extend", "none"))?;
            let valid = extend
                .extract::<String>()
                .is_ok_and(|s| matches!(s.as_str(), "none" | "left" | "right" | "both"));
            if strict && !valid {
                return Err(PyValueError::new_err("延长方向不正确"));
            }
            out.set_item(
                "extend",
                if valid {
                    extend
                } else {
                    "none".into_bound_py_any(py)?
                },
            )?;
        }
        _ => fib_style(raw, &out, strict)?,
    }
    Ok(out)
}

fn workspace<'py>(raw: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = raw.py();
    let mut result = if raw.is_instance_of::<PyDict>() {
        py.import("copy")?
            .call_method1("deepcopy", (raw,))?
            .downcast_into::<PyDict>()?
    } else {
        PyDict::new(py)
    };
    let markets = match present(&result, "markets")?.downcast_into::<PyDict>() {
        Ok(markets) => markets,
        Err(_) => {
            let markets = PyDict::new(py);
            markets.set_item("US", result)?;
            result = PyDict::new(py);
            result.set_item("activeMarket", "US")?;
            result.set_item("markets", &markets)?;
            markets
        }
    };
    for market in ["US", "CN"] {
        if !present(&markets, market)?.is_instance_of::<PyDict>() {
            markets.set_item(market, PyDict::new(py))?;
        }
    }
    Ok(result)
}

pub(super) fn valid_id(value: &Obj<'_>) -> bool {
    value.extract::<String>().is_ok_and(|s| {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    })
}

#[pyfunction]
pub fn drawing_view<'py>(raw: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let py = raw.py();
    let workspace = workspace(raw)?;
    let markets = workspace.get_item("markets")?.unwrap();
    let view = PyDict::new(py);
    let result = PyDict::new(py);
    result.set_item("markets", &view)?;
    for market in ["US", "CN"] {
        let source = markets.get_item(market)?.downcast_into::<PyDict>()?;
        let target = PyDict::new(py);
        view.set_item(market, &target)?;
        for (kind, field) in KINDS {
            let groups = PyDict::new(py);
            target.set_item(field, &groups)?;
            let Ok(records) = present(&source, field)?.downcast_into::<PyDict>() else {
                continue;
            };
            for (key, rows) in records {
                let Ok(rows) = rows.downcast_into::<PyList>() else {
                    continue;
                };
                let cleaned = PyList::empty(py);
                let ids = PySet::empty(py)?;
                for (index, row) in rows.iter().take(100).enumerate() {
                    let field = if kind == "horizontal" && finite(&row)? {
                        Some("price")
                    } else if row.is_instance_of::<PyList>() {
                        Some("points")
                    } else {
                        None
                    };
                    let record = if let Some(field) = field {
                        let d = PyDict::new(py);
                        d.set_item(field, row)?;
                        d.into_any()
                    } else {
                        row
                    };
                    let id = if let Ok(d) = record.downcast::<PyDict>() {
                        present(d, "id")?
                    } else {
                        py.None().into_bound(py)
                    };
                    let id = if valid_id(&id) && !ids.contains(&id)? {
                        id
                    } else {
                        PyString::new(py, &format!("{kind}-{key}-{index}")).into_any()
                    };
                    match clean_object(&record, kind, &id, false) {
                        Ok(value) => {
                            ids.add(id)?;
                            cleaned.append(value)?;
                        }
                        Err(e)
                            if e.is_instance_of::<PyValueError>(py)
                                || e.is_instance_of::<PyTypeError>(py) => {}
                        Err(e) => return Err(e),
                    }
                }
                groups.set_item(key, cleaned)?;
            }
        }
        let hidden = PyDict::new(py);
        if let Ok(values) = present(&source, "drawingsHidden")?.downcast_into::<PyDict>() {
            for (key, value) in values {
                hidden.set_item(key, value.is_truthy()?)?;
            }
        }
        target.set_item("drawingsHidden", hidden)?;
        if let Ok(folders) = present(&source, "drawingFolders")?.downcast_into::<PyDict>() {
            target.set_item("drawingFolders", folders)?;
        }
    }
    Ok(result)
}

#[pyfunction]
pub fn merge_drawings<'py>(raw: &Obj<'py>, source: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    let out = workspace(raw)?;
    let markets = out.get_item("markets")?.unwrap();
    let view = drawing_view(source)?.get_item("markets")?.unwrap();
    for market in ["US", "CN"] {
        markets.get_item(market)?.call_method1("pop", ("drawingFolders", out.py().None()))?;
        markets
            .get_item(market)?
            .call_method1("update", (view.get_item(market)?,))?;
    }
    Ok(out)
}
