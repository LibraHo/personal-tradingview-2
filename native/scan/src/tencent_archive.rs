//! Sorted daily unadjusted candles from overlapping Tencent JSON archive pages.
use crate::market_data::number;
use chrono::{Datelike, NaiveDate};
use nas_market_storage::tencent::{self, Days, Error};
use pyo3::exceptions::{
    PyFileNotFoundError, PyIndexError, PyKeyError, PyOSError, PyOverflowError, PyTypeError,
};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

#[pyclass(frozen)]
pub struct TencentHistory {
    days: Arc<Days>,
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
                let open = number(&row.get_item(1)?)?;
                let close = number(&row.get_item(2)?)?;
                let high = number(&row.get_item(3)?)?;
                let low = number(&row.get_item(4)?)?;
                let prices = [open, high, low, close];
                let day = NaiveDate::from_num_days_from_ce_opt(day).unwrap();
                tencent::check_prices(day, prices).map_err(PyValueError::new_err)?;
                let raw = row.get_item(5)?;
                let volume = if raw.is_none() || raw.eq("")? {
                    None
                } else {
                    Some(number(&raw)?)
                };
                let candle = tencent::candle(day, prices, volume).map_err(PyValueError::new_err)?;
                tencent::insert(&mut days, day, candle).map_err(PyValueError::new_err)?;
            }
        }
        if days.is_empty() {
            return Err(PyValueError::new_err("腾讯归档缺少不复权日线记录"));
        }
        Ok(Self {
            days: Arc::new(days.into_iter().collect()),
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
        for (ordinal, c) in self.days.iter() {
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

#[pyclass(subclass, frozen)]
pub struct TencentFiles {
    directory: PathBuf,
}

impl TencentFiles {
    fn load<'py>(&self, py: Python<'py>, symbol: &str) -> PyResult<Bound<'py, TencentHistory>> {
        match py.allow_threads(|| tencent::read(&self.directory, symbol)) {
            Ok(archive) => Bound::new(py, TencentHistory { days: archive.days }),
            Err(Error::Invalid(msg)) => Err(PyValueError::new_err(msg)),
            Err(Error::Compatibility(path)) => {
                // V1 also accepts ISO week dates, compact dates and numeric
                // spellings supported by Python float(). Keep its diagnostics.
                let decode = || -> PyResult<Bound<'py, TencentHistory>> {
                    let file = py.import("pathlib")?.getattr("Path")?.call1((path,))?;
                    let info = file.call_method0("stat")?;
                    Ok(py
                        .import("app.tencent_archive")?
                        .call_method1(
                            "_read",
                            (file, info.getattr("st_mtime_ns")?, info.getattr("st_size")?),
                        )?
                        .downcast_into()?)
                };
                decode().map_err(|err| {
                    if err.is_instance_of::<PyFileNotFoundError>(py) {
                        PyValueError::new_err(format!("腾讯归档中没有 {symbol} 的日线文件"))
                    } else if err.is_instance_of::<PyOSError>(py) {
                        PyValueError::new_err(format!("腾讯归档无法读取 {symbol} 的日线文件"))
                    } else if err.is_instance_of::<PyTypeError>(py)
                        || err.is_instance_of::<PyOverflowError>(py)
                        || err.is_instance_of::<PyIndexError>(py)
                        || err.is_instance_of::<PyKeyError>(py)
                    {
                        PyValueError::new_err(format!("腾讯归档 {symbol} 日线格式无效"))
                    } else {
                        err
                    }
                })
            }
        }
    }
}

#[pymethods]
impl TencentFiles {
    #[new]
    fn new(directory: PathBuf) -> Self {
        Self { directory }
    }
    #[getter]
    fn directory<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        py.import("pathlib")?
            .getattr("Path")?
            .call1((&self.directory,))
    }
    fn _history<'py>(&self, py: Python<'py>, symbol: &str) -> PyResult<Bound<'py, TencentHistory>> {
        self.load(py, symbol)
    }
    fn _rows<'py>(&self, py: Python<'py>, symbol: &str) -> PyResult<Bound<'py, PyTuple>> {
        self.load(py, symbol)?.get().rows(py)
    }
    fn history_status<'py>(&self, py: Python<'py>, symbol: &str) -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        result.set_item("stale", true)?;
        match self.load(py, symbol) {
            Ok(history) => {
                let day = history.get().last_day();
                result.set_item("archive_as_of", &day)?;
                result.set_item("history_notice", tencent::notice(&day))?;
            }
            Err(e) if e.is_instance_of::<PyValueError>(py) => {
                result.set_item("archive_as_of", py.None())?;
                result.set_item("history_notice", e.value(py).str()?)?;
            }
            Err(e) => return Err(e),
        }
        Ok(result)
    }
    fn fetch_bars<'py>(
        &self,
        key: (String, String, String),
        days: &Bound<'py, PyAny>,
        end_date: &Bound<'py, PyAny>,
        adjustment: &str,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = days.py();
        if adjustment != "none" {
            return Err(PyValueError::new_err("腾讯归档仅提供不复权日线"));
        }
        let (symbol, period, mode) = key;
        if period != "1d" || mode != "regular" {
            return Err(PyValueError::new_err("腾讯归档仅提供常规时段日线"));
        }
        let zone = py.import("app.tencent_archive")?.getattr("CN")?;
        let dates = py.import("datetime")?;
        let end = if end_date.is_truthy()? {
            end_date.clone()
        } else {
            dates
                .getattr("datetime")?
                .call_method1("now", (&zone,))?
                .call_method0("date")?
        };
        let start = end.sub(dates.getattr("timedelta")?.call1((days,))?)?;
        self.load(py, &symbol)?
            .get()
            .bars(&symbol, &start, &end, &zone)
    }
}
