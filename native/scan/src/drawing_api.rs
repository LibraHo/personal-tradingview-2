//! Versioned drawing API operations. Validation before locking and revision checks
//! inside the transaction retain the observable ordering of conflicts and errors.
use crate::{
    drawings::{clean_object, drawing_view, merge_drawings, valid_id, KINDS},
    settings::http_error,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBool, PyDict, PyList},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;
type Changes<'py> = (Obj<'py>, Obj<'py>);
const PERIODS: [&str; 10] = [
    "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
];
const INPUT: &str = "请指定有效股票及周期";

fn valid_symbol(py: Python<'_>, s: &str) -> PyResult<bool> {
    if let Some(code) = s.strip_prefix("US.") {
        return Ok((1..=12).contains(&code.len())
            && code
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.'));
    }
    let Some(code) = s.strip_prefix("SH.").or_else(|| s.strip_prefix("SZ.")) else {
        return Ok(false);
    };
    if let Some(code) = code
        .strip_prefix("BK")
        .or_else(|| code.strip_prefix("LIST"))
    {
        return Ok((1..=10).contains(&code.len()) && code.bytes().all(|c| c.is_ascii_digit()));
    }
    Ok(code.chars().count() == 6
        && code
            .into_bound_py_any(py)?
            .call_method0("isdecimal")?
            .is_truthy()?)
}

fn scope(py: Python<'_>, symbol: &str, period: &str) -> PyResult<(String, String)> {
    if !valid_symbol(py, symbol)? || !PERIODS.contains(&period) {
        return Err(http_error(py, 422, Some(INPUT)));
    }
    Ok((
        if symbol.starts_with("US.") {
            "US"
        } else {
            "CN"
        }
        .to_owned(),
        format!("{symbol}:{period}"),
    ))
}

fn field(py: Python<'_>, kind: &str) -> PyResult<&'static str> {
    KINDS
        .iter()
        .find_map(|(name, field)| (*name == kind).then_some(*field))
        .ok_or_else(|| http_error(py, 422, Some("不支持的画线类型")))
}

fn string_field(body: &Bound<'_, PyDict>, key: &str, detail: &str) -> PyResult<String> {
    body.get_item(key)?
        .and_then(|v| v.extract::<String>().ok())
        .ok_or_else(|| http_error(body.py(), 422, Some(detail)))
}

fn checked<'py>(value: &Obj<'py>, kind: &str, id: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    clean_object(value, kind, id, true).map_err(|e| {
        if e.is_instance_of::<PyValueError>(value.py()) {
            return http_error(value.py(), 422, Some(&e.value(value.py()).to_string()));
        }
        e
    })
}

fn decode<'py>(raw: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = raw.py();
    if !raw.is_none() {
        return py.import("json")?.call_method1("loads", (raw,));
    }
    let value = PyDict::new(py);
    let symbols = py
        .import("os")?
        .call_method1("getenv", ("DEFAULT_SYMBOLS", "US.SNDK,US.SNXX,US.SNDQ"))?;
    value.set_item("symbols", symbols.call_method1("split", (",",))?)?;
    value.set_item("layout", 1)?;
    Ok(value.into_any())
}

fn encode<'py>(workspace: &Obj<'py>, revision: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = workspace.py();
    let kwargs = PyDict::new(py);
    kwargs.set_item("ensure_ascii", false)?;
    kwargs.set_item("allow_nan", false)?;
    let content = py
        .import("json")?
        .getattr("dumps")?
        .call((workspace,), Some(&kwargs))?;
    if content.call_method0("encode")?.len()? > 1024 * 1024 {
        return Err(http_error(py, 413, Some("工作区设置过大")));
    }
    (content, revision.str()?).into_bound_py_any(py)
}

#[pyfunction]
pub fn drawing_capabilities(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let out = PyDict::new(py);
    out.set_item("version", 1)?;
    out.set_item("kinds", PyList::new(py, KINDS.map(|(kind, _)| kind))?)?;
    let mut periods = PERIODS;
    periods.sort_unstable();
    out.set_item("periods", PyList::new(py, periods)?)?;
    out.set_item("timeframe_scopes", PyList::new(py, ["current", "all"])?)?;
    out.set_item("time_unit", "unix_seconds")?;
    out.set_item("trade_access", false)?;
    let limits = PyDict::new(py);
    limits.set_item("objects_per_kind_and_chart", 100)?;
    limits.set_item("fib_levels", 32)?;
    out.set_item("limits", limits)?;
    out.set_item("auth", "Bearer drawing token")?;
    Ok(out)
}

#[pyfunction]
pub fn drawing_read<'py>(
    raw: &Obj<'py>,
    revision: &Obj<'py>,
    only: bool,
    since: &Obj<'py>,
) -> PyResult<Changes<'py>> {
    let py = raw.py();
    let out = PyDict::new(py);
    if only {
        let changed = since.ne(revision)?;
        out.set_item("drawing_revision", revision)?;
        out.set_item("changed", changed)?;
        if changed {
            out.set_item("value", drawing_view(&decode(raw)?)?)?;
        }
    } else {
        out.set_item("value", decode(raw)?)?;
        out.set_item("drawing_revision", revision)?;
    }
    Ok((out.into_any(), py.None().into_bound(py)))
}

#[pyfunction]
pub fn drawing_save<'py>(
    raw: &Obj<'py>,
    revision: &Obj<'py>,
    value: &Obj<'py>,
    expected: &Obj<'py>,
) -> PyResult<Changes<'py>> {
    let existing = decode(raw)?;
    let conflict = expected.ne(revision)? && (revision.gt(0)? || !expected.is_none());
    let merged = merge_drawings(value, if conflict { &existing } else { value })?;
    let revision = if drawing_view(&merged)?.ne(drawing_view(&existing)?)? {
        revision.add(1)?
    } else {
        revision.clone()
    };
    let out = PyDict::new(raw.py());
    out.set_item("ok", true)?;
    out.set_item("value", &merged)?;
    out.set_item("drawing_revision", &revision)?;
    out.set_item("drawings_conflict", conflict)?;
    Ok((out.into_any(), encode(&merged, &revision)?))
}

#[pyfunction]
pub fn drawing_objects<'py>(
    store: &Obj<'py>,
    symbol: Option<&str>,
    period: Option<&str>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = store.py();
    if (if let Some(symbol) = symbol {
        !valid_symbol(py, symbol)?
    } else {
        false
    }) || period.is_some_and(|s| !PERIODS.contains(&s))
    {
        return Err(http_error(py, 422, Some("股票或周期无效")));
    }
    let snapshot = store.call_method1("get", (false, -1))?;
    let view = drawing_view(&snapshot.get_item("value")?)?
        .get_item("markets")?
        .unwrap()
        .downcast_into::<PyDict>()?;
    let objects = PyList::empty(py);
    let visibility = PyDict::new(py);
    for (market, values) in view {
        visibility.set_item(market, values.get_item("drawingsHidden")?)?;
        for (kind, field) in KINDS {
            for (key, rows) in values.get_item(field)?.downcast_into::<PyDict>()? {
                let pair = key.call_method1("rpartition", (":",))?;
                let code = pair.get_item(0)?;
                let interval = pair.get_item(2)?;
                if let Some(symbol) = symbol {
                    if !code.eq(symbol)? {
                        continue;
                    }
                }
                for row in rows.try_iter()? {
                    let row = row?;
                    if let Some(period) = period {
                        if !interval.eq(period)? && !row.get_item("timeframeScope")?.eq("all")? {
                            continue;
                        }
                    }
                    let item = row.downcast::<PyDict>()?.copy()?;
                    item.set_item("symbol", &code)?;
                    item.set_item("period", &interval)?;
                    item.set_item("kind", kind)?;
                    objects.append(item)?;
                }
            }
        }
    }
    let out = PyDict::new(py);
    out.set_item("revision", snapshot.get_item("drawing_revision")?)?;
    out.set_item("objects", objects)?;
    out.set_item("visibility", visibility)?;
    Ok(out)
}

enum Action {
    Create(Py<PyDict>),
    Patch { kind: String, body: Py<PyAny> },
    Delete,
    Hide(bool),
}

#[pyclass]
pub struct DrawingEdit {
    action: Action,
    market: String,
    key: String,
    field: &'static str,
    id: String,
    expected: Option<String>,
}
#[pymethods]
impl DrawingEdit {
    #[staticmethod]
    fn create(body: &Bound<'_, PyDict>, expected: Option<String>) -> PyResult<Self> {
        let py = body.py();
        for key in body.keys() {
            if !key.extract::<String>().is_ok_and(|s| {
                matches!(
                    s.as_str(),
                    "symbol"
                        | "period"
                        | "kind"
                        | "id"
                        | "price"
                        | "points"
                        | "axis"
                        | "color"
                        | "lineWidth"
                        | "lineStyle"
                        | "visible"
                        | "extend"
                        | "levels"
                        | "levelColors"
                        | "timeframeScope"
                )
            }) {
                return Err(http_error(py, 422, Some("存在不支持的画线字段")));
            }
        }
        let kind = string_field(body, "kind", "不支持的画线类型")?;
        let field = field(py, &kind)?;
        let (market, key) = scope(
            py,
            &string_field(body, "symbol", INPUT)?,
            &string_field(body, "period", INPUT)?,
        )?;
        let identifier = match body.get_item("id")? {
            Some(id) => id,
            None => format!(
                "agent-{}",
                py.import("uuid")?.call_method0("uuid4")?.getattr("hex")?
            )
            .into_bound_py_any(py)?,
        };
        if !valid_id(&identifier) {
            return Err(http_error(py, 422, Some("画线 id 格式不正确")));
        }
        let raw = body.copy()?;
        for key in ["symbol", "period", "kind"] {
            raw.del_item(key)?;
        }
        let obj = checked(&raw, &kind, &identifier)?;
        Ok(Self {
            action: Action::Create(obj.unbind()),
            market,
            key,
            field,
            id: identifier.extract()?,
            expected,
        })
    }

    #[staticmethod]
    fn change(
        symbol: &str,
        period: &str,
        kind: &str,
        id: String,
        delete: bool,
        body: &Obj<'_>,
        expected: Option<String>,
    ) -> PyResult<Self> {
        let (market, key) = scope(body.py(), symbol, period)?;
        let field = field(body.py(), kind)?;
        let action = if delete {
            Action::Delete
        } else {
            Action::Patch {
                kind: kind.to_owned(),
                body: body.clone().unbind(),
            }
        };
        Ok(Self {
            action,
            market,
            key,
            field,
            id,
            expected,
        })
    }

    #[staticmethod]
    fn visibility(body: &Bound<'_, PyDict>, expected: Option<String>) -> PyResult<Self> {
        let hidden = body.get_item("hidden")?;
        if body.len() != 3
            || !body.contains("symbol")?
            || !body.contains("period")?
            || !hidden
                .as_ref()
                .is_some_and(|v| v.is_instance_of::<PyBool>())
        {
            return Err(http_error(
                body.py(),
                422,
                Some("需要 symbol、period、hidden 布尔值"),
            ));
        }
        let (market, key) = scope(
            body.py(),
            &string_field(body, "symbol", INPUT)?,
            &string_field(body, "period", INPUT)?,
        )?;
        Ok(Self {
            action: Action::Hide(hidden.unwrap().is_truthy()?),
            market,
            key,
            field: "drawingsHidden",
            id: String::new(),
            expected,
        })
    }

    fn __call__<'py>(&self, raw: &Obj<'py>, revision: &Obj<'py>) -> PyResult<Changes<'py>> {
        let py = raw.py();
        let existing = decode(raw)?;
        if let Some(ref tag) = self.expected {
            if !revision.str()?.as_any().eq(tag.trim_matches('"'))? {
                return Err(http_error(py, 409, Some("画线已更新，请重新读取后重试")));
            }
        }
        let workspace = merge_drawings(&existing, &existing)?;
        let groups = workspace
            .as_any()
            .get_item("markets")?
            .get_item(&self.market)?
            .get_item(self.field)?;
        let out = PyDict::new(py);
        let next = revision.add(1)?;
        let mut created = false;
        match &self.action {
            Action::Hide(hidden) => {
                groups.set_item(&self.key, hidden)?;
                out.set_item("hidden", hidden)?;
                out.set_item("revision", &next)?;
            }
            action => {
                let rows = groups
                    .call_method1(
                        if matches!(action, Action::Create(_)) {
                            "setdefault"
                        } else {
                            "get"
                        },
                        (&self.key, PyList::empty(py)),
                    )?
                    .downcast_into::<PyList>()?;
                let mut index = None;
                for (i, row) in rows.iter().enumerate() {
                    if row.get_item("id")?.eq(&self.id)? {
                        index = Some(i);
                        break;
                    }
                }
                match action {
                    Action::Create(obj) => {
                        let obj = obj.bind(py);
                        out.set_item("object", obj)?;
                        if let Some(i) = index {
                            if rows.get_item(i)?.ne(obj)? {
                                return Err(http_error(
                                    py,
                                    409,
                                    Some("同名 id 已存在且内容不同，请使用修改接口"),
                                ));
                            }
                            out.set_item("revision", revision)?;
                            out.set_item("created", false)?;
                            return Ok((out.into_any(), py.None().into_bound(py)));
                        }
                        if rows.len() >= 100 {
                            return Err(http_error(py, 409, Some("该类型画线已达上限")));
                        }
                        rows.append(obj)?;
                        out.set_item("revision", &next)?;
                        out.set_item("created", true)?;
                        created = true;
                    }
                    Action::Delete | Action::Patch { .. } => {
                        let i = index.ok_or_else(|| http_error(py, 404, Some("画线不存在")))?;
                        let mut obj = rows.get_item(i)?;
                        if let Action::Patch { kind, body } = action {
                            let patch = body.bind(py);
                            if patch.is_none() || patch.contains("id")? {
                                return Err(http_error(
                                    py,
                                    422,
                                    Some("修改内容不正确，不能更改 id"),
                                ));
                            }
                            let candidate = obj.downcast::<PyDict>()?.copy()?;
                            candidate.call_method1("update", (patch,))?;
                            obj =
                                checked(&candidate, kind, &self.id.clone().into_bound_py_any(py)?)?
                                    .into_any();
                            rows.set_item(i, &obj)?;
                        } else {
                            rows.del_item(i)?;
                        }
                        out.set_item("object", obj)?;
                        out.set_item("revision", &next)?;
                        out.set_item("deleted", matches!(action, Action::Delete))?;
                    }
                    Action::Hide(_) => unreachable!(),
                }
            }
        }
        let response = if created {
            py.import("fastapi.responses")?
                .getattr("JSONResponse")?
                .call1((out, 201))?
        } else {
            out.into_any()
        };
        Ok((response, encode(&workspace, &next)?))
    }
}

/// Handles shared-memory connections and registered DB-API adapters using the same edit action.
#[pyfunction]
pub fn drawing_connection<'py>(
    factory: &Obj<'py>,
    write: bool,
    apply: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = factory.py();
    crate::python_db::with_connection(factory, |db| {
        db.call_method1(
            "execute",
            (if write { "BEGIN IMMEDIATE" } else { "BEGIN" },),
        )?;
        let read = |name: &str| -> PyResult<Obj<'py>> {
            let row = db
                .call_method1(
                    "execute",
                    ("SELECT value FROM settings WHERE key=?", (name,)),
                )?
                .call_method0("fetchone")?;
            if row.is_truthy()? {
                row.get_item(0)
            } else {
                Ok(py.None().into_bound(py))
            }
        };
        let (response, update) = apply
            .call1((read("workspace")?, read("drawing_revision")?))?
            .extract::<(Obj<'_>, Obj<'_>)>()?;
        if !update.is_none() {
            use nas_market_settings::line_watch;
            let exists=|name:&str|->PyResult<bool>{
                Ok(db.call_method1("execute",("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",(name,)))?.call_method0("fetchone")?.is_truthy()?)
            };
            if exists("scan_monitors")? {
                let watches=db.call_method1("execute",(line_watch::WATCHES,))?.call_method0("fetchall")?
                    .try_iter()?.map(|row|{let r=row?;Ok((r.get_item(0)?.extract()?,r.get_item(1)?.extract()?))}).collect::<PyResult<Vec<(String,String)>>>()?;
                let edits=line_watch::changes(&update.get_item(0)?.extract::<String>()?,watches,exists("notification_outbox")?)
                    .map_err(|_|pyo3::exceptions::PyValueError::new_err("画线提醒同步失败"))?;
                for (sql,args) in edits {db.call_method1("execute",(sql,args))?;}
            }
            let params = py
                .import("builtins")?
                .getattr("zip")?
                .call1((("workspace", "drawing_revision"), update))?;
            db.call_method1("executemany",("INSERT INTO settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params))?;
        }
        Ok(response)
    })
}
