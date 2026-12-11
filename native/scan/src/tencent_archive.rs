//! Sorted daily unadjusted candles from overlapping Tencent JSON archive pages.
use crate::market_data::number;
use chrono::{Datelike, NaiveDate};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};
use std::collections::BTreeMap;

#[derive(Copy, Clone, PartialEq)]
struct Candle {
    prices: [f64; 4],
    volume: Option<f64>,
}

#[pyclass(frozen)]
pub struct TencentHistory {
    days: Vec<(i32, Candle)>,
}

fn ordinal(day: &Bound<'_, PyAny>) -> PyResult<i32> {
    day.call_method0("toordinal")?.extract()
}

fn day_number(date: &Bound<'_, PyAny>, raw: &Bound<'_, PyAny>) -> PyResult<i32> {
    if let Ok(s) = raw.extract::<String>() {
        let b = s.as_bytes();
        if b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        {
            if let Ok(d) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
                if d.year() > 0 {
                    return Ok(d.num_days_from_ce());
                }
            }
        }
    }
    ordinal(&date.call_method1("fromisoformat", (raw,))?)
}

#[pymethods]
impl TencentHistory {
    #[new]
    fn new(payload: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = payload.py();
        let invalid = || PyValueError::new_err("腾讯归档缺少 raw 不复权日线");
        if !payload.is_instance_of::<PyDict>() {
            return Err(invalid());
        }
        let pages = payload.call_method1("get", ("raw",))?;
        if !pages.is_instance_of::<PyList>() {
            return Err(invalid());
        }
        let date = py.import("datetime")?.getattr("date")?;
        let mut days = BTreeMap::new();
        for page in pages.try_iter()? {
            let page = page?;
            if !page.is_instance_of::<PyList>() {
                return Err(PyValueError::new_err("腾讯归档日线分页格式无效"));
            }
            for row in page.try_iter()? {
                let row = row?;
                if !row.is_instance_of::<PyList>() || row.len()? < 6 {
                    return Err(PyValueError::new_err("腾讯归档日线字段不完整"));
                }
                let day = day_number(&date, &row.get_item(0)?)?;
                let error = |message: &str| {
                    PyValueError::new_err(format!(
                        "腾讯归档 {} {message}",
                        NaiveDate::from_num_days_from_ce_opt(day).unwrap()
                    ))
                };
                let open = number(&row.get_item(1)?)?;
                let close = number(&row.get_item(2)?)?;
                let high = number(&row.get_item(3)?)?;
                let low = number(&row.get_item(4)?)?;
                let prices = [open, high, low, close];
                if !prices.iter().all(|v| v.is_finite())
                    || !(low > 0. && low <= open.min(close) && open.max(close) <= high)
                {
                    return Err(error("价格无效"));
                }
                let raw = row.get_item(5)?;
                let volume = if raw.is_none() || raw.eq("")? {
                    None
                } else {
                    Some(number(&raw)?)
                };
                if volume.is_some_and(|v| !v.is_finite() || v < 0.) {
                    return Err(error("成交量无效"));
                }
                let candle = Candle { prices, volume };
                if days.insert(day, candle).is_some_and(|v| v != candle) {
                    return Err(error("分页重叠的日线不一致"));
                }
            }
        }
        if days.is_empty() {
            return Err(PyValueError::new_err("腾讯归档缺少不复权日线记录"));
        }
        Ok(Self {
            days: days.into_iter().collect(),
        })
    }

    fn last_day(&self) -> String {
        NaiveDate::from_num_days_from_ce_opt(self.days.last().unwrap().0)
            .unwrap()
            .to_string()
    }

    fn rows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let date = py.import("datetime")?.getattr("date")?;
        let mut rows = Vec::with_capacity(self.days.len());
        for (ordinal, c) in &self.days {
            let [o, h, l, close] = c.prices;
            rows.push((
                date.call_method1("fromordinal", (*ordinal,))?,
                (o, h, l, close, c.volume),
            ));
        }
        PyTuple::new(py, rows)
    }

    fn bars<'py>(
        &self,
        symbol: &str,
        start: &Bound<'py, PyAny>,
        end: &Bound<'py, PyAny>,
        zone: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = start.py();
        let lo = ordinal(start)?;
        let hi = ordinal(end)?;
        let rows = PyList::empty(py);
        let mult = if symbol.starts_with("SH.688") {
            1.
        } else {
            100.
        };
        let dates = py.import("datetime")?;
        let midnight = dates.getattr("time")?.getattr("min")?;
        let first = self.days.partition_point(|(d, _)| *d < lo);
        for (n, candle) in self.days[first..].iter().take_while(|(d, _)| *d <= hi) {
            let d = NaiveDate::from_num_days_from_ce_opt(*n).unwrap();
            let stamp = if (1970..=2037).contains(&d.year()) {
                crate::calendar::wall_timestamp(
                    chrono_tz::Asia::Shanghai,
                    d.and_hms_opt(0, 0, 0).unwrap(),
                )
            } else {
                None
            };
            let stamp = match stamp {
                Some(t) => t,
                None => {
                    let day = dates.getattr("date")?.call_method1("fromordinal", (*n,))?;
                    dates
                        .getattr("datetime")?
                        .call_method1("combine", (day, &midnight, zone))?
                        .call_method0("timestamp")?
                        .extract::<f64>()? as i64
                }
            };
            let r = PyDict::new(py);
            r.set_item("time", stamp)?;
            for (k, v) in ["open", "high", "low", "close"]
                .into_iter()
                .zip(candle.prices)
            {
                r.set_item(k, v)?;
            }
            r.set_item("volume", candle.volume.map(|v| v * mult))?;
            r.set_item("turnover", py.None())?;
            rows.append(r)?;
        }
        Ok(rows)
    }
}
