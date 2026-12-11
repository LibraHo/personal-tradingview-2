//! Assemble Alpaca's disjoint daytime and BOATS pages using the vendor session calendar.
use crate::{
    market_data::{optional, prices, PRICE_FIELDS},
    order_preview::get,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::collections::BTreeMap;

struct Buckets<'py, 'config> {
    calendar: Bound<'py, PyAny>,
    zone: Bound<'py, PyAny>,
    date_time: Bound<'py, PyAny>,
    one_day: Bound<'py, PyAny>,
    early: Bound<'py, PyAny>,
    late: Bound<'py, PyAny>,
    midnight: Bound<'py, PyAny>,
    anchors: Bound<'py, PyDict>,
    period: &'config str,
    mode: &'config str,
    seconds: Option<i64>,
}

impl<'py, 'config> Buckets<'py, 'config> {
    fn new(
        py: Python<'py>,
        period: &'config str,
        mode: &'config str,
        calendar: &Bound<'py, PyAny>,
        zone: &Bound<'py, PyAny>,
    ) -> PyResult<Self> {
        let api = py.import("datetime")?;
        let wall = api.getattr("time")?;
        Ok(Self {
            calendar: calendar.clone(),
            zone: zone.clone(),
            date_time: api.getattr("datetime")?,
            one_day: api.call_method1("timedelta", (1,))?,
            early: wall.call1((4,))?,
            late: wall.call1((20,))?,
            midnight: wall.getattr("min")?,
            anchors: PyDict::new(py),
            period,
            mode,
            seconds: match period {
                "1m" => Some(60),
                "5m" => Some(300),
                "15m" => Some(900),
                "30m" => Some(1800),
                "60m" => Some(3600),
                "120m" => Some(7200),
                "240m" => Some(14400),
                _ => None,
            },
        })
    }

    fn anchor(&self, day: &Bound<'py, PyAny>, wall: &Bound<'py, PyAny>) -> PyResult<i64> {
        let key = (day, wall);
        if let Some(stamp) = self.anchors.get_item(key)? {
            return stamp.extract();
        }
        let stamp = self
            .date_time
            .call_method1("combine", (day, wall, &self.zone))?
            .call_method0("timestamp")?
            .extract::<f64>()? as i64;
        self.anchors.set_item(key, stamp)?;
        Ok(stamp)
    }

    fn bucket(&self, stamp: &Bound<'py, PyAny>, boats: bool) -> PyResult<Option<i64>> {
        let day = stamp.call_method0("date")?;
        let wall = stamp.call_method0("time")?;
        let evening = wall.ge(&self.late)?;
        let night = evening || wall.lt(&self.early)?;
        if boats != night {
            return Ok(None);
        }
        let session_day = if evening {
            day.add(&self.one_day)?
        } else {
            day.clone()
        };
        let hours = self.calendar.call_method1("get", (session_day,))?;
        if !hours.is_truthy()? {
            return Ok(None);
        }
        let opening = hours.get_item(0)?;
        let closing = hours.get_item(1)?;
        let regular = opening.le(&wall)? && wall.lt(&closing)?;
        if !regular && self.mode == "regular" {
            return Ok(None);
        }
        let Some(width) = self.seconds else {
            let first = match self.period {
                "1w" => day.sub(self.one_day.mul(day.call_method0("weekday")?)?)?,
                "1mo" => {
                    let args = PyDict::new(day.py());
                    args.set_item("day", 1)?;
                    day.call_method("replace", (), Some(&args))?
                }
                "1d" => day,
                _ => {
                    return Err(pyo3::exceptions::PyKeyError::new_err(
                        self.period.to_owned(),
                    ))
                }
            };
            return self.anchor(&first, &self.midnight).map(Some);
        };
        let base = if regular {
            self.anchor(&day, &opening)?
        } else if night {
            let prior = if evening {
                day
            } else {
                day.sub(&self.one_day)?
            };
            self.anchor(&prior, &self.late)?
        } else if wall.lt(&opening)? {
            self.anchor(&day, &self.early)?
        } else {
            self.anchor(&day, &closing)?
        };
        let time = stamp.call_method0("timestamp")?.extract::<f64>()? as i64;
        Ok(Some(base + (time - base).div_euclid(width) * width))
    }
}

#[pyfunction]
pub fn alpaca_aggregate<'py>(
    provider: &Bound<'py, PyAny>,
    code: &str,
    period: &str,
    mode: &str,
    start: &Bound<'py, PyAny>,
    end: &Bound<'py, PyAny>,
    minutes: i64,
    adjustment: &str,
    calendar: &Bound<'py, PyAny>,
    zone: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = provider.py();
    let grid = Buckets::new(py, period, mode, calendar, zone)?;
    let mut feeds = vec![provider.getattr("feed")?];
    if mode == "all" {
        feeds.push("boats".into_pyobject(py)?.into_any());
    }
    let mut candles: BTreeMap<i64, ([f64; 4], Option<f64>)> = BTreeMap::new();
    for feed in feeds {
        let boats = feed.eq("boats")?;
        for pair in provider
            .call_method1("_bars", (code, start, end, minutes, adjustment, &feed))?
            .try_iter()?
        {
            let pair = pair?;
            let Some(bucket) = grid.bucket(&pair.get_item(0)?, boats)? else {
                continue;
            };
            let row = pair.get_item(1)?;
            let raw = [
                row.get_item("o")?,
                row.get_item("h")?,
                row.get_item("l")?,
                row.get_item("c")?,
            ];
            let qty = get(&row, "v")?;
            let incoming = prices(|i| Ok(raw[i].clone()))?;
            if !(1..10_000_000_000).contains(&bucket) {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "K 线时间须为 UTC Unix 秒",
                ));
            }
            let volume = optional(Some(qty), true)?;
            if let Some((current, total)) = candles.get_mut(&bucket) {
                if incoming[1] > current[1] {
                    current[1] = incoming[1];
                }
                if incoming[2] < current[2] {
                    current[2] = incoming[2];
                }
                current[3] = incoming[3];
                *total = total.zip(volume).map(|(a, b)| a + b);
            } else {
                candles.insert(bucket, (incoming, volume));
            }
        }
    }
    let result = PyList::empty(py);
    for (bucket, (values, volume)) in candles {
        let row = PyDict::new(py);
        for (field, price) in PRICE_FIELDS.into_iter().zip(values) {
            row.set_item(field, price)?;
        }
        row.set_item("time", bucket)?;
        row.set_item("fields", PyDict::new(py))?;
        row.set_item("volume", volume)?;
        row.set_item("turnover", py.None())?;
        result.append(row)?;
    }
    Ok(result)
}

// Request the next page only after every row on the current page was consumed.
// A malformed candle must not advance the vendor cursor or fetch another page.
#[pyclass]
pub struct AlpacaPages {
    provider: Py<PyAny>,
    code: String,
    start: Py<PyAny>,
    end: Py<PyAny>,
    params: Py<PyDict>,
    tokens: Py<pyo3::types::PySet>,
    response: Option<Py<PyAny>>,
    rows: Option<Py<pyo3::types::PyIterator>>,
    last: Option<Py<PyAny>>,
    closed: bool,
    local_time: Py<PyAny>,
}

#[pyfunction]
pub fn alpaca_pages(
    provider: &Bound<'_, PyAny>,
    code: &str,
    start: &Bound<'_, PyAny>,
    end: &Bound<'_, PyAny>,
    minutes: i64,
    basis: &str,
    feed: &str,
    local_time: Py<PyAny>,
) -> PyResult<AlpacaPages> {
    let py = provider.py();
    let params = PyDict::new(py);
    params.set_item("symbols", code)?;
    params.set_item("start", start.call_method0("isoformat")?)?;
    params.set_item("end", end.call_method0("isoformat")?)?;
    params.set_item("timeframe", format!("{minutes}Min"))?;
    params.set_item("feed", feed)?;
    params.set_item(
        "adjustment",
        match basis {
            "none" => "raw",
            "qfq" => "all",
            _ => return Err(pyo3::exceptions::PyKeyError::new_err(basis.to_owned())),
        },
    )?;
    params.set_item("limit", 10000)?;
    params.set_item("sort", "asc")?;
    Ok(AlpacaPages {
        provider: provider.clone().unbind(),
        code: code.to_owned(),
        start: start.clone().unbind(),
        end: end.clone().unbind(),
        params: params.unbind(),
        tokens: pyo3::types::PySet::empty(py)?.unbind(),
        response: None,
        rows: None,
        last: None,
        closed: false,
        local_time,
    })
}

impl AlpacaPages {
    fn advance<'py>(
        &mut self,
        py: Python<'py>,
    ) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
        use pyo3::exceptions::PyValueError;
        loop {
            if let Some(iterator) = &self.rows {
                if let Some(row) = iterator.bind(py).clone().next().transpose()? {
                    let stamp = self.local_time.bind(py).call1((row.get_item("t")?,))?;
                    if let Some(previous) = &self.last {
                        if stamp.le(previous.bind(py))? {
                            return Err(PyValueError::new_err("Alpaca K 线时间重复或乱序"));
                        }
                    }
                    if !self.start.bind(py).le(&stamp)? || !stamp.le(self.end.bind(py))? {
                        return Err(PyValueError::new_err("Alpaca K 线超出请求范围"));
                    }
                    self.last = Some(stamp.clone().unbind());
                    return Ok(Some((stamp, row)));
                }
            }
            self.rows = None;
            if let Some(response) = self.response.take() {
                let token = get(response.bind(py), "next_page_token")?;
                if !token.is_truthy()? {
                    return Ok(None);
                }
                let tokens = self.tokens.bind(py);
                if tokens.contains(&token)? {
                    return Err(PyValueError::new_err("Alpaca 返回了重复的分页令牌"));
                }
                tokens.add(&token)?;
                self.params.bind(py).set_item("page_token", token)?;
            }
            let provider = self.provider.bind(py);
            let response = provider.call_method1(
                "_get",
                (
                    provider.getattr("data_url")?,
                    "/v2/stocks/bars",
                    self.params.bind(py),
                ),
            )?;
            let bars = response.get_item("bars")?;
            let rows = if bars.is_truthy()? {
                if !bars.is_instance_of::<PyDict>() {
                    return Err(PyValueError::new_err("Alpaca K 线响应证券不符"));
                }
                for symbol in bars.try_iter()? {
                    if !symbol?.eq(&self.code)? {
                        return Err(PyValueError::new_err("Alpaca K 线响应证券不符"));
                    }
                }
                bars.call_method1("get", (&self.code, PyList::empty(py)))?
            } else {
                PyList::empty(py).into_any()
            };
            self.rows = Some(rows.try_iter()?.unbind());
            self.response = Some(response.unbind());
        }
    }
}

#[pymethods]
impl AlpacaPages {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__<'py>(
        &mut self,
        py: Python<'py>,
    ) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
        if self.closed {
            return Ok(None);
        }
        let result = self.advance(py);
        if !matches!(result, Ok(Some(_))) {
            self.closed = true;
            self.rows = None;
            self.response = None;
        }
        result
    }
}

#[pyfunction]
pub fn alpaca_bucket<'py>(
    stamp: &Bound<'py, PyAny>,
    period: &str,
    mode: &str,
    sessions: &Bound<'py, PyAny>,
    overnight_feed: bool,
    zone: &Bound<'py, PyAny>,
) -> PyResult<Option<i64>> {
    Buckets::new(stamp.py(), period, mode, sessions, zone)?.bucket(stamp, overnight_feed)
}

#[pyfunction]
pub fn alpaca_snapshots<'py>(
    data: &Bound<'py, PyAny>,
    codes: &Bound<'py, PyDict>,
    local_time: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = data.py();
    let result = PyList::empty(py);
    for entry in data.call_method0("items")?.try_iter()? {
        let entry = entry?;
        let code = entry.get_item(0)?;
        let Some(symbol) = codes.get_item(code)? else {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "Alpaca 报价返回了未请求的证券",
            ));
        };
        let snapshot = entry.get_item(1)?;
        let nonempty = |field| -> PyResult<Bound<'py, PyAny>> {
            let v = get(&snapshot, field)?;
            Ok(if v.is_truthy()? {
                v
            } else {
                PyDict::new(py).into_any()
            })
        };
        let trade = nonempty("latestTrade")?;
        let time = get(&trade, "t")?;
        let stamp = if time.is_truthy()? {
            Some(local_time.call1((time,))?)
        } else {
            None
        };
        let condition = get(&trade, "u")?;
        let price = if condition.eq("incorrect")? || condition.eq("canceled")? {
            None
        } else {
            optional(Some(get(&trade, "p")?), false)?
        };
        let mut previous: Option<(Bound<'py, PyAny>, f64)> = None;
        for field in ["dailyBar", "prevDailyBar"] {
            let bar = nonempty(field)?;
            let Some(close) = optional(Some(get(&bar, "c")?), false)? else {
                continue;
            };
            let Some(stamp) = &stamp else { continue };
            if close == 0. {
                continue;
            }
            let time = get(&bar, "t")?;
            if !time.is_truthy()? {
                continue;
            }
            let day = local_time.call1((time,))?.call_method0("date")?;
            if day.lt(stamp.call_method0("date")?)? {
                let replace = match &previous {
                    None => true,
                    Some((date, price)) => day.gt(date)? || (day.eq(date)? && close > *price),
                };
                if replace {
                    previous = Some((day, close));
                }
            }
        }
        let row = PyDict::new(py);
        row.set_item("symbol", symbol)?;
        row.set_item("price", price)?;
        row.set_item(
            "change_percent",
            price
                .zip(previous)
                .map(|(p, (_, close))| 100. * (p / close - 1.)),
        )?;
        row.set_item(
            "update_time",
            stamp.map(|t| t.call_method0("isoformat")).transpose()?,
        )?;
        result.append(row)?;
    }
    Ok(result)
}
