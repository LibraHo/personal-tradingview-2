//! SDK transport bindings and the quota shared by chip requests for both markets.
use nas_market_opend::stock_screen;
use pyo3::{
    exceptions::{PyKeyError, PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};
use std::collections::VecDeque;

#[pyfunction]
pub fn stock_screen_request<'py>(
    py: Python<'py>,
    market: &str,
    offset: i32,
    limit: i32,
) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = stock_screen::request(market, offset, limit)
        .ok_or_else(|| PyKeyError::new_err(market.to_owned()))?;
    Ok(PyBytes::new(py, &bytes))
}

#[pyfunction]
pub fn stock_screen_page<'py>(
    py: Python<'py>,
    data: &[u8],
    market: &str,
) -> PyResult<(i32, String, Option<Bound<'py, PyDict>>)> {
    let decoded =
        stock_screen::response(data, market).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let page = match decoded {
        Ok(page) => page,
        Err(detail) => return Ok((-1, detail, None)),
    };
    let stocks = PyList::empty(py);
    for stock in page.stocks {
        let row = PyDict::new(py);
        row.set_item("symbol", stock.symbol)?;
        row.set_item("profit_ratio", stock.profit)?;
        row.set_item("interval_overlap", stock.overlap)?;
        stocks.append(row)?;
    }
    let result = PyDict::new(py);
    result.set_item("rows", stocks)?;
    result.set_item("total", page.total)?;
    Ok((0, String::new(), Some(result)))
}

type Key = (String, i32, i32);
#[pyclass]
pub struct StockScreenCache {
    pages: VecDeque<(Key, f64, Py<PyAny>)>,
    requests: VecDeque<f64>,
}

#[pymethods]
impl StockScreenCache {
    #[new]
    fn new() -> Self {
        Self {
            pages: VecDeque::new(),
            requests: VecDeque::new(),
        }
    }

    fn get<'py>(
        &mut self,
        py: Python<'py>,
        market: String,
        offset: i32,
        limit: i32,
        clock: &Bound<'py, PyAny>,
        fetch: &Bound<'py, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let key = (market, offset, limit);
        let now: f64 = clock.call0()?.extract()?;
        if let Some(i) = self
            .pages
            .iter()
            .position(|(k, stamp, _)| *k == key && now - stamp < 60.)
        {
            let page = self.pages.remove(i).unwrap();
            let result = page.2.clone_ref(py);
            self.pages.push_back(page);
            return Ok(result);
        }
        while self
            .requests
            .front()
            .is_some_and(|start| now - start >= 30.)
        {
            self.requests.pop_front();
        }
        if self.requests.len() >= 10 {
            return Err(PyRuntimeError::new_err(
                "OpenD 筹码筛选已达到每 30 秒 10 次的限额，请稍后重试",
            ));
        }
        self.requests.push_back(now);
        let result = fetch.call1((&key.0, offset, limit))?.unbind();
        let stamp = clock.call0()?.extract()?;
        self.pages.retain(|(k, _, _)| *k != key);
        self.pages.push_back((key, stamp, result.clone_ref(py)));
        if self.pages.len() > 64 {
            self.pages.pop_front();
        }
        Ok(result)
    }
}

/// Some embedded callers supply descriptor-shaped objects without a serializer.
#[pyfunction]
pub fn stock_screen_fill(
    req: &Bound<'_, PyAny>,
    market: &str,
    offset: &Bound<'_, PyAny>,
    limit: &Bound<'_, PyAny>,
) -> PyResult<()> {
    use stock_screen::{CODE, MARKET_CAP, OVERLAP, PROFIT};
    let query = req.getattr("c2s")?;
    query.setattr("pageFrom", offset)?;
    query.setattr("pageCount", limit)?;
    let field = query
        .getattr("filterList")?
        .call_method0("add")?
        .getattr("simpleFieldQuery")?;
    field.setattr("simpleField", 1)?;
    let code = match market {
        "CN" => 3,
        "US" => 2,
        _ => return Err(PyKeyError::new_err(market.to_owned())),
    };
    field
        .getattr("screenValueList")?
        .call_method1("append", (code,))?;
    let sort = query.getattr("sort")?;
    sort.setattr("direction", 2)?;
    sort.getattr("simpleProperty")?
        .setattr("name", MARKET_CAP)?;
    let list = query.getattr("retrieveList")?;
    for (field, id) in [
        ("basicProperty", CODE),
        ("featuredProperty", PROFIT),
        ("featuredProperty", OVERLAP),
    ] {
        list.call_method0("add")?
            .getattr(field)?
            .setattr("name", id)?;
    }
    Ok(())
}

#[pyfunction]
pub fn stock_screen_object<'py>(
    response: &Bound<'py, PyAny>,
    market: &str,
) -> PyResult<(i32, Bound<'py, PyAny>, Option<Bound<'py, PyDict>>)> {
    use stock_screen::{CODE, OVERLAP, PROFIT};
    let py = response.py();
    let has = |object: &Bound<'py, PyAny>, field: &str| {
        object.call_method1("HasField", (field,))?.is_truthy()
    };
    if response.getattr("retType")?.is_truthy()? {
        return Ok((-1, response.getattr("retMsg")?, None));
    }
    let incomplete = || {
        (
            -1,
            pyo3::types::PyString::new(py, "OpenD 筹码分页缺少证券总数").into_any(),
            None,
        )
    };
    if !has(response, "s2c")? {
        return Ok(incomplete());
    }
    let results = response.getattr("s2c")?;
    if !has(&results, "allCount")? || results.getattr("allCount")?.lt(0)? {
        return Ok(incomplete());
    }
    let rows = PyList::empty(py);
    for item in results.getattr("dataList")?.try_iter()? {
        let mut code = String::new();
        let mut profit = None;
        let mut overlap = None;
        for field in item?.getattr("results")?.try_iter()? {
            let field = field?;
            if has(&field, "basicPropertyResult")? {
                let value = field.getattr("basicPropertyResult")?;
                if value.getattr("property")?.getattr("name")?.eq(CODE)?
                    && value.getattr("valueType")?.eq(1)?
                    && has(&value, "sval")?
                {
                    code = value.getattr("sval")?.extract()?;
                }
            } else if has(&field, "featuredPropertyResult")? {
                let value = field.getattr("featuredPropertyResult")?;
                let property = value.getattr("property")?.getattr("name")?;
                let dest = if property.eq(PROFIT)? {
                    &mut profit
                } else if property.eq(OVERLAP)? {
                    &mut overlap
                } else {
                    continue;
                };
                if value.getattr("valueType")?.eq(4)? && has(&value, "dval")? {
                    let ratio = value.getattr("dval")?;
                    if ratio.extract::<f64>()?.is_finite() && ratio.ge(0)? && ratio.le(1)? {
                        *dest = Some(ratio);
                    }
                }
            }
        }
        if let Some(symbol) = stock_screen::stock_symbol(market, &code) {
            let row = PyDict::new(py);
            row.set_item("symbol", symbol)?;
            row.set_item("profit_ratio", profit)?;
            row.set_item("interval_overlap", overlap)?;
            rows.append(row)?;
        }
    }
    let page = PyDict::new(py);
    page.set_item("rows", rows)?;
    page.set_item("total", results.getattr("allCount")?)?;
    Ok((0, pyo3::types::PyString::new(py, "").into_any(), Some(page)))
}

#[pyfunction]
pub fn stock_screen_key(
    market: &Bound<'_, PyAny>,
    offset: &Bound<'_, PyAny>,
    limit: &Bound<'_, PyAny>,
) -> PyResult<(String, i32, i32)> {
    use pyo3::types::PyInt;
    // As in a Python dict lookup, reject unhashable market selectors.
    market.hash()?;
    let num = |v: &Bound<'_, PyAny>| {
        v.downcast_exact::<PyInt>()
            .ok()
            .and_then(|n| n.extract::<i32>().ok())
    };
    let offset = num(offset);
    if !(market.eq("CN")? || market.eq("US")?) || offset.is_none_or(|n| n < 0) {
        return Err(PyValueError::new_err(
            "筹码查询需要 CN 或 US 市场及有效分页起点",
        ));
    }
    let Some(limit) = num(limit).filter(|n| (1..=200).contains(n)) else {
        return Err(PyValueError::new_err("筹码单页证券数须在 1 至 200 之间"));
    };
    Ok((market.extract()?, offset.unwrap(), limit))
}
