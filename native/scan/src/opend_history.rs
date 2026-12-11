use chrono::{Datelike, NaiveDateTime, Timelike};
use nas_market_opend::{history, snapshot::Security};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyBytes, PyDict, PyList},
};

#[pyfunction]
#[pyo3(signature=(market,code,adjustment,period,start,end,count,fields,next,extended,session,firm))]
pub fn opend_history_request<'py>(
    py: Python<'py>,
    market: i32,
    code: String,
    adjustment: i32,
    period: i32,
    start: String,
    end: String,
    count: i32,
    fields: i64,
    next: Option<Vec<u8>>,
    extended: bool,
    session: i32,
    firm: Option<i32>,
) -> Bound<'py, PyBytes> {
    let query = history::Query::new(
        Security { market, code },
        adjustment,
        period,
        start,
        end,
        count,
        fields,
        next,
        extended,
        session,
        firm,
    );
    PyBytes::new(py, &history::request(query))
}

#[pyclass(frozen)]
pub(super) struct HistoryPage(history::Page);

#[pymethods]
impl HistoryPage {
    fn __len__(&self) -> usize {
        self.0.rows.len()
    }
    #[getter]
    fn next_key<'py>(&self, py: Python<'py>) -> Option<Bound<'py, PyBytes>> {
        self.0.next.as_ref().map(|key| PyBytes::new(py, key))
    }
    fn bars<'py>(
        &self,
        py: Python<'py>,
        us: bool,
        parse: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let bars = PyList::empty(py);
        for bar in &self.0.rows {
            let row = normalized_bar(
                py,
                us,
                parse,
                &bar.time,
                bar.prices,
                bar.volume,
                bar.turnover,
            )?;
            bars.append(row)?;
        }
        Ok(bars)
    }
}

pub(crate) fn normalized_bar<'py>(
    py: Python<'py>,
    us: bool,
    parse: &Bound<'py, PyAny>,
    text: &str,
    prices: [f64; 4],
    volume: Option<f64>,
    turnover: Option<f64>,
) -> PyResult<Bound<'py, PyDict>> {
    let zone = if us {
        chrono_tz::America::New_York
    } else {
        chrono_tz::Asia::Shanghai
    };
    // Keep strptime's error diagnostics and accepted alternative spellings
    // on the exceptional path. The common OpenD timestamp has fixed width.
    let canonical = text.len() == 19
        && text.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            10 => c == b' ',
            13 | 16 => c == b':',
            _ => c.is_ascii_digit(),
        });
    let stamp = if canonical {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
            .ok()
            .filter(|d| d.year() > 0 && d.nanosecond() == 0)
            .and_then(|d| crate::calendar::wall_timestamp(zone, d))
    } else {
        None
    };
    let stamp = match stamp {
        Some(v) => v,
        None => parse.call1((text, us))?.extract()?,
    };
    if !prices.iter().all(|p| p.is_finite()) {
        return Err(PyValueError::new_err("行情源返回了无效 OHLC 价格"));
    }
    if !(1..10_000_000_000i64).contains(&stamp) {
        return Err(PyValueError::new_err("K 线时间须为 UTC Unix 秒"));
    }
    let row = PyDict::new(py);
    for (field, v) in ["open", "high", "low", "close"].into_iter().zip(prices) {
        row.set_item(field, v)?;
    }
    row.set_item("time", stamp)?;
    row.set_item("fields", PyDict::new(py))?;
    for (k, v) in [("volume", volume), ("turnover", turnover)] {
        row.set_item(k, v.filter(|n| n.is_finite() && *n >= 0.))?;
    }
    Ok(row)
}

#[pyfunction]
pub fn opend_history_page<'py>(
    py: Python<'py>,
    data: &[u8],
) -> PyResult<(i32, String, Option<Py<HistoryPage>>)> {
    match history::decode(data).map_err(|e| PyValueError::new_err(e.to_string()))? {
        Ok(page) => Ok((0, String::new(), Some(Py::new(py, HistoryPage(page))?))),
        Err(msg) => Ok((-1, msg, None)),
    }
}
