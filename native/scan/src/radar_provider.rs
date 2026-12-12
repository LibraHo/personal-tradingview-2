//! Lazy OpenD radar reads. A cache hit must not import the SDK, consume
//! a rate-limit slot, or require a live OpenD context.
use crate::radar::{radar_breadth, radar_rows};
use chrono::Days;
use nas_market_storage::{
    monitor_clock::{local, market_zone},
    radar::*,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("radar_sectors", PyTuple::new(module.py(), US_SECTORS)?)?;
    module.add_function(wrap_pyfunction!(radar_select_feed, module)?)?;
    module.add_function(wrap_pyfunction!(radar_market, module)?)?;
    module.add_function(wrap_pyfunction!(radar_request, module)?)?;
    module.add_function(wrap_pyfunction!(radar_trading_days, module)?)?;
    module.add_function(wrap_pyfunction!(radar_call, module)?)?;
    Ok(())
}

/// Embedded services may expose a single feed instead of a capability router.
#[pyfunction]
fn radar_select_feed<'py>(
    feed: &Obj<'py>,
    market: &Obj<'py>,
    capability: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    match crate::market_routes::attr(feed, "for_market")? {
        Some(route) => route.call1((market, capability)),
        None => Ok(feed.clone()),
    }
}

#[pyfunction]
fn radar_market<'py>(market: &Obj<'py>, sdk: &Obj<'py>) -> PyResult<Obj<'py>> {
    if market.eq("CN")? {
        sdk.getattr("SH")
    } else if market.eq("US")? {
        sdk.getattr("US")
    } else {
        Err(PyValueError::new_err("市场须为 CN 或 US"))
    }
}

#[pyfunction]
fn radar_call<'py>(
    service: &Obj<'py>,
    method: &str,
    kwargs: &Bound<'py, PyDict>,
    clock: &Obj<'py>,
    ok: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let now = clock.call_method0("monotonic")?.extract::<f64>()?;
    let delay = 3.1 - (now - service.getattr("last_call")?.extract::<f64>()?);
    if delay > 0. {
        clock.call_method1("sleep", (delay,))?;
    }
    let bridge = service.getattr("bridge")?;
    bridge.call_method0("rate_limit")?;
    service.setattr("last_call", clock.call_method0("monotonic")?)?;
    let ctx = bridge.call_method0("ensure")?;
    let callback = crate::market_routes::attr(&ctx, method)?
        .filter(|f| !f.is_none())
        .ok_or_else(|| {
            PyValueError::new_err(format!(
                "当前 OpenD SDK 不提供 {method}，需升级 SDK 和 OpenD 后使用"
            ))
        })?;
    let result = callback.call((), Some(kwargs))?;
    if result.get_item(0)?.ne(ok)? {
        return Err(PyValueError::new_err(
            result.get_item(1)?.str()?.to_string(),
        ));
    }
    let py = service.py();
    result.get_item(
        py.get_type::<pyo3::types::PySlice>()
            .call1((1, py.None()))?,
    )
}

enum Read {
    Catalog(String, String),
    Members(String),
    Heatmap(String, String, String),
    Emotion(String, String),
    Calendar(&'static str, String, String),
}

#[pyclass(frozen)]
struct Fetch {
    service: Py<PyAny>,
    read: Read,
}

#[pymethods]
impl Fetch {
    fn __call__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let client = self.service.bind(py);
        let args = PyDict::new(py);
        let sdk = |name: &str, kind: &str| {
            py.import("importlib")?
                .call_method1("import_module", ("moomoo",))?
                .getattr(name)?
                .getattr(kind.to_ascii_uppercase())
        };
        let call = |method: &str| client.call_method("call", (method,), Some(&args));
        let market = |name: &str| args.set_item("market", client.call_method1("market", (name,))?);
        let out = PyDict::new(py);
        let (method, mode, kind, source) = match &self.read {
            Read::Catalog(m, kind) => {
                let plate = sdk("Plate", kind)?;
                market(m)?;
                args.set_item("plate_class", plate)?;
                ("get_plate_list", "catalog", kind.as_str(), "OpenD 板块目录")
            }
            Read::Members(symbol) => {
                args.set_item("plate_code", symbol)?;
                ("get_plate_stock", "members", "", "OpenD 板块成分")
            }
            Read::Heatmap(m, kind, page) => {
                let plate = sdk("HeatMapPlateType", kind)?;
                market(m)?;
                args.set_item("plate_type", plate)?;
                args.set_item("count", 100)?;
                args.set_item("page", (!page.is_empty()).then_some(page))?;
                (
                    "get_heat_map_data",
                    "heatmap",
                    kind.as_str(),
                    "OpenD 板块热力图",
                )
            }
            Read::Emotion(m, symbol) => {
                if symbol.is_empty() {
                    market(m)?;
                } else {
                    args.set_item("security", symbol)?;
                }
                let (data,): (Obj,) = call("get_rise_fall_distribution")?.extract()?;
                let out = radar_breadth(py, &data)?;
                out.set_item("source", "OpenD 涨跌分布")?;
                out.set_item("definition","非涨跌停分布区间求和；涨跌停单列，不再次相加。平盘可能包含停牌及无成交标的，上游未区分。")?;
                out.set_item("coverage", py.None())?;
                out.set_item("coverage_note","上游未返回独立应有标的总数，无法核实覆盖率；美股包含数据源全市场证券，非仅普通股。")?;
                out.set_item("trade_date", py.None())?;
                out.set_item("data_time", py.None())?;
                out.set_item(
                    "time_note",
                    "上游未提供行情时间戳；updated 仅为成功抓取时间，不能视为交易日期",
                )?;
                return Ok(out);
            }
            Read::Calendar(m, start, end) => {
                args.set_item("market", m)?;
                args.set_item("start", start)?;
                args.set_item("end", end)?;
                let (rows,): (Obj,) = call("request_trading_days")?.extract()?;
                let days = PyDict::new(py);
                for row in rows.try_iter()? {
                    let row = row?;
                    days.set_item(row.get_item("time")?, row.get_item("trade_date_type")?)?;
                }
                out.set_item("days", days)?;
                return Ok(out);
            }
        };
        let reply = call(method)?;
        let records = reply.get_item(0)?.call_method1("to_dict", ("records",))?;
        out.set_item("rows", radar_rows(py, mode, kind, &records)?)?;
        if mode == "heatmap" {
            let next = reply.get_item(1)?;
            if next.is_truthy()? {
                out.set_item("next_page", next.str()?)?;
            } else {
                out.set_item("next_page", "")?;
            }
            out.set_item(
                "total",
                py.get_type::<pyo3::types::PyInt>()
                    .call1((reply.get_item(2)?,))?,
            )?;
        }
        out.set_item("source", source)?;
        Ok(out)
    }
}

fn cached<'py>(service: &Obj<'py>, key: String, ttl: i64, read: Read) -> PyResult<Obj<'py>> {
    let fetch = Py::new(
        service.py(),
        Fetch {
            service: service.clone().unbind(),
            read,
        },
    )?;
    service.call_method1("cached", (key, ttl, fetch))
}

#[pyfunction(signature=(service,feature,scope,kind="",page=""))]
fn radar_request<'py>(
    service: &Obj<'py>,
    feature: &str,
    scope: &Obj<'py>,
    kind: &str,
    page: &str,
) -> PyResult<Obj<'py>> {
    let py = service.py();
    if feature == "members" {
        if !py
            .import("app.radar")?
            .getattr("BOARD")?
            .call_method1("fullmatch", (scope,))?
            .is_truthy()?
        {
            return Err(PyValueError::new_err("请选择板块指数查看成分股"));
        }
        let symbol = scope.extract::<String>()?;
        return cached(
            service,
            format!("members:{symbol}"),
            DIRECTORY_TTL,
            Read::Members(symbol),
        );
    }
    let m = scope.extract::<String>()?;
    match feature {
        "catalog" if kind == "etf" => {
            if m != "US" {
                return Err(PyValueError::new_err("行业 ETF 列表适用于美股"));
            }
            let rows = PyList::empty(py);
            for (code, name) in US_SECTORS {
                let row = PyDict::new(py);
                row.set_item("symbol", format!("US.{code}"))?;
                row.set_item("name", name)?;
                row.set_item("kind", "etf")?;
                row.set_item("instrument", "行业 ETF")?;
                rows.append(row)?;
            }
            let out = PyDict::new(py);
            out.set_item("rows", rows)?;
            out.set_item("source", "State Street 行业 ETF / OpenD 行情")?;
            out.set_item("updated", py.None())?;
            out.set_item("stale", false)?;
            Ok(out.into_any())
        }
        "catalog" => {
            if !matches!(kind, "industry" | "concept" | "other") {
                return Err(PyValueError::new_err("不支持的板块分类"));
            }
            cached(
                service,
                format!("catalog:{m}:{kind}"),
                DIRECTORY_TTL,
                Read::Catalog(m, kind.into()),
            )
        }
        "heatmap" => {
            if !matches!(kind, "industry" | "concept" | "theme") || page.chars().count() > 2048 {
                return Err(PyValueError::new_err("热力图参数无效"));
            }
            cached(
                service,
                format!("heatmap:{m}:{kind}:{page}"),
                MARKET_TTL,
                Read::Heatmap(m, kind.into(), page.into()),
            )
        }
        "emotion" => {
            if !matches!(m.as_str(), "CN" | "US") {
                return Err(PyValueError::new_err("市场须为 CN 或 US"));
            }
            if !kind.is_empty() && !nas_market_storage::scan_scope::radar_symbol(kind, false) {
                return Err(PyValueError::new_err("板块代码无效"));
            }
            cached(
                service,
                format!("emotion:{m}:{kind}"),
                MARKET_TTL,
                Read::Emotion(m, kind.into()),
            )
        }
        _ => Err(PyValueError::new_err("不支持的板块查询")),
    }
}

#[pyfunction(signature=(service,symbol,start=None,end=None))]
fn radar_trading_days<'py>(
    service: &Obj<'py>,
    symbol: &str,
    start: Option<&Obj<'py>>,
    end: Option<&Obj<'py>>,
) -> PyResult<Obj<'py>> {
    let us = symbol.starts_with("US.");
    let market = if us { "US" } else { "CN" };
    let (start, end) = if let (Some(a), Some(b)) = (start, end) {
        (a.str()?.to_string(), b.str()?.to_string())
    } else {
        let now = service
            .py()
            .import("time")?
            .call_method0("time")?
            .extract()?;
        let today = local(now, market_zone(us))
            .ok_or_else(|| PyValueError::new_err("日期超出可查询范围"))?
            .date_naive();
        (
            (today - Days::new(100)).to_string(),
            (today + Days::new(40)).to_string(),
        )
    };
    let result = cached(
        service,
        calendar_key(market, &start, &end),
        DIRECTORY_TTL,
        Read::Calendar(market, start, end),
    )?;
    if result.call_method1("get", ("stale",))?.is_truthy()? {
        return Err(PyValueError::new_err(format!(
            "交易日历失效：{}",
            result.call_method1("get", ("error", ""))?.str()?
        )));
    }
    result.get_item("days")
}
