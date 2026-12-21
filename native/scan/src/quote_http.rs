//! Public quote endpoints. Providers own their connections and are selected at request time.
use crate::settings::http_error;
use pyo3::{
    exceptions::{PyAttributeError, PyException, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PySet, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;
fn feature<'py>(app: &Obj<'py>, symbol: &Obj<'py>, name: &str) -> PyResult<Obj<'py>> {
    app.getattr("market_data")?
        .call_method1("for_market", (symbol, name))?
        .call_method1("feature", (name,))
}
fn failure(py: Python<'_>, code: u16, message: &str) -> PyErr {
    http_error(py, code, Some(message))
}

#[pyfunction]
pub fn quote_feature<'py>(
    app: &Obj<'py>,
    name: &str,
    symbol: &Obj<'py>,
    args: &Bound<'py, PyTuple>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    let (validation, unavailable) = match name {
        "depth" => ("盘口密集线目前只支持美股", "盘口连接异常；旧盘口线已停用"),
        "ticks" => ("逐笔面板目前只支持美股", "逐笔行情连接异常"),
        "option_profile" => ("请输入美股或 ETF 代码", "期权行情连接异常"),
        "flow" => ("", "OpenD 资金流读取失败，请检查连接与行情权限"),
        "vwap" => ("", "OpenD 分类 VWAP 读取失败，请检查逐笔权限与数据存储"),
        _ => return Err(PyValueError::new_err("unknown quote request")),
    };
    let symbol = if validation.is_empty() {
        symbol.clone()
    } else {
        let upper = symbol.call_method0("upper")?;
        let text = upper.extract::<String>()?;
        let valid = text.strip_prefix("US.").is_some_and(|s| {
            (1..=12).contains(&s.len())
                && s.as_bytes()[0].is_ascii_uppercase()
                && s.bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.')
        });
        let cn_chain = name == "option_profile"
            && args.len() == 2
            && args.get_item(1)?.is_truthy()?
            && text.split_once('.').is_some_and(|(venue, code)| {
                matches!(venue, "SH" | "SZ")
                    && code.len() == 6
                    && code.bytes().all(|b| b.is_ascii_digit())
            });
        if !valid && !cn_chain {
            return Err(failure(py, 400, validation));
        }
        upper
    };
    if name == "option_profile" {
        let expiry = args.get_item(0)?;
        if expiry.is_truthy()? {
            let date = app
                .getattr("datetime")?
                .call_method1("strptime", (&expiry, "%Y-%m-%d"))
                .and_then(|v| v.call_method0("date"))
                .and_then(|v| v.call_method0("isoformat"));
            let valid = match date {
                Ok(d) => d.eq(&expiry)?,
                Err(e) if e.is_instance_of::<PyValueError>(py) => false,
                Err(e) => return Err(e),
            };
            if !valid {
                return Err(failure(py, 400, "到期日格式应为 YYYY-MM-DD"));
            }
        }
    }
    let request = || -> PyResult<Obj<'py>> {
        let reader = if validation.is_empty() {
            app.getattr("capital_service")?.getattr(name)?
        } else {
            feature(app, &symbol, name)?
        };
        let params = PyTuple::new(
            py,
            std::iter::once(symbol)
                .chain(args.iter())
                .collect::<Vec<_>>(),
        )?;
        let values = reader.call1(params)?;
        if name != "ticks" {
            return Ok(values);
        }
        let out = PyDict::new(py);
        out.set_item("ticks", values)?;
        Ok(out.into_any())
    };
    request().map_err(|e| {
        if e.is_instance_of::<PyValueError>(py) {
            failure(py, 400, &e.value(py).to_string())
        } else if e.is_instance_of::<PyException>(py) {
            failure(py, 503, unavailable)
        } else {
            e
        }
    })
}

#[pyfunction]
pub fn quote_search<'py>(
    app: &Obj<'py>,
    query: &Obj<'py>,
    market: &Obj<'py>,
    limit: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    if !market.eq("CN")? && !market.eq("US")?
        || query.len()? > 32
        || limit.lt(1)?
        || limit.gt(20)?
    {
        return Err(failure(
            py,
            400,
            "请选择沪深或美股市场，关键词最多 32 字，最多返回 20 项",
        ));
    }
    if !query.call_method0("strip")?.is_truthy()? {
        let o = PyDict::new(py);
        o.set_item("results", PyList::empty(py))?;
        o.set_item("stale", false)?;
        o.set_item("source", "nas_cache")?;
        return Ok(o.into_any());
    }
    feature(app, market, "search_symbols")
        .and_then(|reader| reader.call1((query, limit, market)))
        .map_err(|e| {
            if e.is_instance_of::<PyValueError>(py) {
                failure(py, 422, &e.value(py).to_string())
            } else {
                e
            }
        })
}

#[pyfunction]
pub fn quote_chip_summary<'py>(
    app: &Obj<'py>,
    market: &Obj<'py>,
    offset: &Obj<'py>,
    limit: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = app.py();
    if !market.eq("CN")? && !market.eq("US")? || offset.lt(0)? || limit.lt(1)? || limit.gt(100)? {
        return Err(failure(
            py,
            400,
            "筹码查询需要 US 或 CN，分页数量为 1 至 100",
        ));
    }
    let feed = app
        .getattr("market_data")?
        .call_method1("for_market", (market, "chip_summary"))?;
    let read = feed
        .call_method1("feature", ("chip_summary",))
        .map_err(|e| {
            if e.is_instance_of::<PyValueError>(py) {
                failure(py, 422, &e.value(py).to_string())
            } else {
                e
            }
        })?;
    let request = || -> PyResult<Obj<'py>> {
        let page = read.call1((market, offset, limit))?;
        let out = PyDict::new(py);
        let keys = page.call_method0("keys").map_err(|error| {
            if error.is_instance_of::<PyAttributeError>(py) {
                PyTypeError::new_err(format!(
                    "'{}' object is not a mapping",
                    page.get_type()
                        .name()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|_| "object".to_owned())
                ))
            } else {
                error
            }
        })?;
        for key in keys.try_iter()? {
            let key = key?;
            out.set_item(&key, page.get_item(&key)?)?;
        }
        out.set_item("provider", feed.getattr("provider")?.getattr("source_id")?)?;
        out.set_item("market", market)?;
        out.set_item("offset", offset)?;
        out.set_item("limit", limit)?;
        out.set_item("kind", "snapshot")?;
        Ok(out.into_any())
    };
    match request() {
        Err(e) if e.is_instance_of::<PyException>(py) => {
            let provider = feed.getattr("provider")?.getattr("source_id")?;
            Err(failure(
                py,
                502,
                &format!("{provider} 筹码查询失败：{}", e.value(py)),
            ))
        }
        res => res,
    }
}

#[pyfunction]
pub fn quote_codes<'py>(
    app: &Obj<'py>,
    symbols: &Obj<'py>,
    names: bool,
) -> PyResult<Bound<'py, PyList>> {
    let py = app.py();
    let out = PyList::empty(py);
    let seen = PySet::empty(py)?;
    for part in symbols.call_method1("split", (",",))?.try_iter()? {
        let code = part?.call_method0("strip")?;
        if !code.is_truthy()? {
            continue;
        }
        let code = code.call_method0("upper")?;
        if names {
            if seen.contains(&code)? {
                continue;
            }
            seen.add(&code)?;
        }
        out.append(code)?;
    }
    let valid = || -> PyResult<bool> {
        if out.is_empty() || out.len() > 100 {
            return Ok(false);
        }
        let pattern = app.getattr("SYMBOL_RE")?;
        for code in out.iter() {
            if !pattern.call_method1("fullmatch", (code,))?.is_truthy()? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    if !valid()? {
        return Err(failure(
            py,
            400,
            if names {
                "股票代码无效，单次最多一百只"
            } else {
                "请输入 1 至 100 个有效股票代码"
            },
        ));
    }
    Ok(out)
}

#[pyfunction]
pub fn quote_snapshot_result<'py>(
    app: &Obj<'py>,
    codes: &Bound<'py, PyList>,
    data: &Obj<'py>,
    stale: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = app.py();
    let providers = PyDict::new(py);
    for code in codes.iter() {
        let market = app.call_method1("market_of", (&code,))?;
        let source = app
            .getattr("market_data")?
            .call_method1("for_market", (&code, "snapshots"))?
            .getattr("provider")?
            .getattr("source_id")?;
        providers.set_item(market, source)?;
    }
    let ids = providers.values();
    let unique = py.get_type::<PySet>().call1((&ids,))?;
    let out = PyDict::new(py);
    out.set_item("quotes", data)?;
    out.set_item("stale", stale)?;
    out.set_item("providers", providers)?;
    if unique.len()? == 1 {
        out.set_item("provider", ids.get_item(0)?)?;
    } else {
        out.set_item("provider", "mixed")?;
    }
    out.set_item("adjustment", "none")?;
    Ok(out)
}

#[pyfunction]
pub fn snapshot_request(app: Obj<'_>, symbols: &Obj<'_>) -> PyResult<crate::scan_io::ScanRequest> {
    let codes = quote_codes(&app, symbols, false)?.unbind();
    let app = app.unbind();
    Ok(crate::scan_io::ScanRequest::new(move |io| async move {
        let request = Python::with_gil(|py| {
            let app = app.bind(py);
            let snapshots = app.getattr("market_data")?.getattr("snapshots")?;
            app.getattr("asyncio")?
                .call_method1("to_thread", (snapshots, &codes))
                .map(Bound::unbind)
        });
        let received = match request {
            Ok(request) => io.wait(request).await,
            Err(e) => Err(e),
        };
        Python::with_gil(|py| {
            let result = received.and_then(|pair| {
                let pair = pair.bind(py);
                let (data, stale) = crate::quote_status::unpack_pair(pair)?;
                quote_snapshot_result(app.bind(py), codes.bind(py), &data, &stale)
            });
            match result {
                Ok(reply) => Ok(reply.into_any().unbind()),
                Err(e) if e.is_instance_of::<PyException>(py) => Err(failure(
                    py,
                    503,
                    &format!("报价快照不可用：{}", e.value(py).str()?),
                )),
                Err(e) => Err(e),
            }
        })
    }))
}
