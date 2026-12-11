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
