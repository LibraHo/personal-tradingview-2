//! Classify the newest OpenD tick snapshot and compute cumulative trade-weighted VWAP.
use crate::{calendar::market_zone, market_data::optional};
use chrono::{NaiveDate, TimeZone};
use chrono_tz::Tz;
use pyo3::{
    exceptions::{PyKeyError, PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};
use std::collections::BTreeMap;

const SIZES: [&str; 5] = ["全部", "小单", "中单", "大单", "特大单"];

struct TradeTime {
    stamp: f64,
    minute: u32,
    second: u32,
    micro: u32,
}

// OpenD supplies exchange-local wall time. Offset-bearing and other legacy forms
// retain datetime.fromisoformat(...).replace(tzinfo=zone) semantics.
struct LocalClock<'py> {
    zone: Option<Tz>,
    parse: Bound<'py, PyAny>,
    kwargs: Bound<'py, PyDict>,
}

impl<'py> LocalClock<'py> {
    fn new(zone: &Bound<'py, PyAny>) -> PyResult<Self> {
        let py = zone.py();
        let kwargs = PyDict::new(py);
        kwargs.set_item("tzinfo", zone)?;
        Ok(Self {
            zone: match zone.str()?.to_cow()?.as_ref() {
                "America/New_York" => Some(market_zone(true)),
                "Asia/Shanghai" => Some(market_zone(false)),
                _ => None,
            },
            parse: py
                .import("datetime")?
                .getattr("datetime")?
                .getattr("fromisoformat")?,
            kwargs,
        })
    }

    fn canonical(s: &str, zone: Tz) -> Option<(String, TradeTime)> {
        let b = s.as_bytes();
        if !(19..=26).contains(&b.len())
            || !s.is_ascii()
            || b[4] != b'-'
            || b[7] != b'-'
            || !matches!(b[10], b' ' | b'T')
            || b[13] != b':'
            || b[16] != b':'
        {
            return None;
        }
        let digits = |v: &str| {
            v.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| v.parse::<u32>().ok())
                .flatten()
        };
        let year = digits(&s[..4])?;
        if !(1970..=2037).contains(&year) {
            return None;
        }
        let date = NaiveDate::from_ymd_opt(year as i32, digits(&s[5..7])?, digits(&s[8..10])?)?;
        let hour = digits(&s[11..13])?;
        let minute = digits(&s[14..16])?;
        let second = digits(&s[17..19])?;
        let micro = if b.len() == 19 {
            0
        } else {
            if b[19] != b'.' {
                return None;
            }
            digits(&s[20..])? * 10u32.pow(26 - b.len() as u32)
        };
        let local = date.and_hms_micro_opt(hour, minute, second, micro)?;
        let instant = zone.from_local_datetime(&local).earliest()?;
        Some((
            s[..10].to_owned(),
            TradeTime {
                stamp: instant.timestamp_micros() as f64 / 1e6,
                minute: hour * 60 + minute,
                second,
                micro,
            },
        ))
    }

    fn read(&self, value: &Bound<'py, PyAny>) -> PyResult<(String, TradeTime)> {
        let s = value.str()?;
        if let Some(t) = self
            .zone
            .and_then(|z| Self::canonical(&s.to_cow().ok()?, z))
        {
            return Ok(t);
        }
        let time = self
            .parse
            .call1((s,))?
            .call_method("replace", (), Some(&self.kwargs))?;
        Ok((
            time.call_method0("date")?.str()?.extract()?,
            TradeTime {
                stamp: time.call_method0("timestamp")?.extract()?,
                minute: time.getattr("hour")?.extract::<u32>()? * 60
                    + time.getattr("minute")?.extract::<u32>()?,
                second: time.getattr("second")?.extract()?,
                micro: time.getattr("microsecond")?.extract()?,
            },
        ))
    }
}

struct Trade {
    time: TradeTime,
    row: Py<PyAny>,
}

#[pyclass(frozen)]
pub struct VwapBatch {
    #[pyo3(get)]
    pub(crate) day: Option<String>,
    // Canonical integer magnitude sorts by digit count, then lexicographically.
    trades: BTreeMap<(usize, String), Trade>,
}

fn read_trade<'py>(
    row: &Bound<'py, PyAny>,
    clock: &LocalClock<'py>,
) -> PyResult<Option<(String, String, Trade)>> {
    let py = row.py();
    let sequence = row.get_item("sequence")?.str()?;
    let digits = match sequence.to_cow() {
        Ok(s) if (1..=640).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) => {
            let digits = s.trim_start_matches('0');
            if digits.is_empty() {
                "0".to_owned()
            } else {
                digits.to_owned()
            }
        }
        _ => {
            if !sequence.call_method0("isdigit")?.is_truthy()? {
                return Ok(None);
            }
            py.get_type::<PyInt>()
                .call1((sequence,))?
                .str()?
                .extract()?
        }
    };
    let (day, time) = clock.read(&row.get_item("time")?)?;
    Ok(Some((
        day,
        digits,
        Trade {
            time,
            row: row.clone().unbind(),
        },
    )))
}

fn excluded(kind: &str) -> bool {
    matches!(
        kind,
        "AUCTION"
            | "AVERAGE_PRICE"
            | "DERIVATIVELY_PRICED"
            | "DELAY"
            | "EXTENDED_TRADING_HOURS"
            | "LATE"
            | "NEXT_DAY"
            | "CRASH"
            | "T"
            | "MARKET_CENTER_CLOSE_PRICE"
            | "MARKET_CENTER_OPEN_PRICE"
            | "MARKET_CENTER_OPENING"
            | "PRIOR_REFERENCE_PRICE"
            | "CONTINGENT"
            | "REOPENINGP_RICED"
            | "CLOSING_PRICED"
            | "COMPREHENSIVE_DELAY_PRICE"
    )
}

#[pymethods]
impl VwapBatch {
    #[new]
    pub(crate) fn new(rows: &Bound<'_, PyAny>, zone: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = rows.py();
        let clock = LocalClock::new(zone)?;
        let mut batch = Self {
            day: None,
            trades: BTreeMap::new(),
        };
        for row in rows.try_iter()? {
            let item = row?;
            let next = match read_trade(&item, &clock) {
                Ok(Some(trade)) => trade,
                Ok(None) => continue,
                Err(e)
                    if e.is_instance_of::<PyKeyError>(py)
                        || e.is_instance_of::<PyValueError>(py)
                        || e.is_instance_of::<PyTypeError>(py) =>
                {
                    continue
                }
                Err(e) => return Err(e),
            };
            let (day, digits, trade) = next;
            if batch.day.as_ref().is_some_and(|latest| day < *latest) {
                continue;
            }
            if batch.day.as_ref() != Some(&day) {
                batch.trades.clear();
                batch.day = Some(day);
            }
            batch.trades.insert((digits.len(), digits), trade);
        }
        Ok(batch)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn classify<'py>(
        &self,
        state: &Bound<'py, PyDict>,
        exists: bool,
        symbol: &str,
        config: &str,
        limits: [f64; 3],
        close: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let py = state.py();
        let writes = PyList::empty(py);
        let Some(day) = &self.day else {
            return Ok(writes);
        };
        let state = state.as_any();
        let prior = py.get_type::<PyInt>().call1((state.get_item("seq")?,))?;
        let digits: String = prior.str()?.extract()?;
        let old_key = (digits.len(), digits);
        let fresh = if old_key.1.starts_with('-') {
            self.trades.range(..)
        } else {
            self.trades.range((
                std::ops::Bound::Excluded(&old_key),
                std::ops::Bound::Unbounded,
            ))
        };
        let mut fresh = fresh.peekable();
        if fresh.peek().is_none() {
            return Ok(writes);
        }
        if exists && !self.trades.contains_key(&old_key) {
            state.set_item("segment", state.get_item("segment")?.add(1)?)?;
            for key in ["start", "end"] {
                state.set_item(key, py.None())?;
            }
            state.set_item("gap", 1)?;
            state.set_item("samples", 0)?;
            state.set_item("excluded", 0)?;
        }
        let us = symbol.starts_with("US.");
        let segment = state.get_item("segment")?;
        let numeric_close =
            if close.is_exact_instance_of::<PyInt>() || close.is_exact_instance_of::<PyFloat>() {
                close.extract::<f64>().ok()
            } else {
                None
            };
        for ((_, digits), t) in fresh {
            state.set_item("seq", digits)?;
            let TradeTime {
                minute,
                second: seconds,
                micro,
                stamp,
            } = t.time;
            let row = t.row.bind(py);
            let field = |key| optional(Some(row.call_method1("get", (key,))?), false);
            let price = field("price")?;
            let volume = field("volume")?;
            let amount = field("turnover")?;
            let kind: String = row
                .call_method1("get", ("type", "UNKNOWN"))?
                .str()?
                .call_method0("upper")?
                .downcast_into::<PyString>()?
                .to_string_lossy()
                .into_owned();
            let clock = f64::from(minute * 60 + seconds) + f64::from(micro) / 1e6;
            let regular = if us {
                if let Some(end) = numeric_close {
                    (34200.0..=end * 60.0).contains(&clock)
                } else {
                    clock >= 34200.0 && PyFloat::new(py, clock).le(close.mul(60)?)?
                }
            } else {
                (34200.0..=41400.0).contains(&clock) || (46800.0..=54000.0).contains(&clock)
            };
            let values = price
                .zip(volume)
                .zip(amount)
                .filter(|((p, v), a)| *p > 0.0 && *v > 0.0 && *a > 0.0);
            let Some(((_, volume), amount)) = values.filter(|_| regular && !excluded(&kind)) else {
                state.set_item("excluded", state.get_item("excluded")?.add(1)?)?;
                continue;
            };
            let start = state.get_item("start")?;
            if start.is_none() || start.gt(stamp)? {
                state.set_item("start", stamp)?;
            }
            let end = state.get_item("end")?;
            if end.is_none() || end.lt(stamp)? {
                state.set_item("end", stamp)?;
            }
            state.set_item("samples", state.get_item("samples")?.add(1)?)?;
            let side: String = row
                .call_method1("get", ("direction", "NONE"))?
                .str()?
                .call_method0("upper")?
                .downcast_into::<PyString>()?
                .to_string_lossy()
                .into_owned();
            let side = match side.as_str() {
                "BUY" => "BUY",
                "SELL" => "SELL",
                _ => "NEUTRAL",
            };
            let size = SIZES[1 + limits.partition_point(|v| amount >= *v)];
            let closing = if us {
                if let Some(end) = numeric_close {
                    f64::from(minute) == end
                } else {
                    close.hash()?;
                    close.eq(minute)?
                }
            } else {
                minute == 690 || minute == 900
            };
            let bucket = if closing && seconds == 0 && micro == 0 {
                stamp - 1.0
            } else {
                stamp
            };
            let bucket = (bucket as i64).div_euclid(60) * 60;
            writes.append((
                symbol, config, day, &segment, bucket, size, side, amount, volume,
            ))?;
        }
        Ok(writes)
    }
}

#[derive(Default)]
struct Totals([[f64; 2]; 5]);

impl Totals {
    fn add(&mut self, row: &Bound<'_, PyAny>, direction: &str) -> PyResult<()> {
        if direction != "all"
            && !row
                .get_item("direction")?
                .eq(if direction == "buy" { "BUY" } else { "SELL" })?
        {
            return Ok(());
        }
        let size: String = row.get_item("size")?.extract()?;
        let which = SIZES
            .iter()
            .position(|v| *v == size)
            .ok_or_else(|| PyKeyError::new_err(size))?;
        let amount: f64 = row.get_item("amount")?.extract()?;
        let volume: f64 = row.get_item("volume")?.extract()?;
        for i in [0, which] {
            self.0[i][0] += amount;
            self.0[i][1] += volume;
        }
        Ok(())
    }
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        for (size, [a, v]) in SIZES.iter().zip(self.0) {
            result.set_item(size, if v != 0.0 { Some(a / v) } else { None })?;
        }
        Ok(result)
    }
}

#[pyfunction]
pub fn vwap_minutes<'py>(
    rows: &Bound<'py, PyList>,
    day: &str,
    direction: &str,
) -> PyResult<Bound<'py, PyList>> {
    let py = rows.py();
    let points = PyList::empty(py);
    let mut totals = Totals::default();
    let point = |stamp: i64, totals: &Totals| -> PyResult<()> {
        let row = PyDict::new(py);
        row.set_item("time", stamp)?;
        row.set_item("trade_date", day)?;
        row.set_item("values", totals.values(py)?)?;
        points.append(row)
    };
    let mut current = None;
    for row in rows.iter() {
        let stamp = row.get_item("time")?.extract::<i64>()?;
        if let Some(old) = current.filter(|old| *old != stamp) {
            point(old, &totals)?;
        }
        totals.add(&row, direction)?;
        current = Some(stamp);
    }
    if let Some(stamp) = current {
        point(stamp, &totals)?;
    }
    Ok(points)
}

#[pyfunction]
pub fn vwap_daily<'py>(
    rows: &Bound<'py, PyList>,
    direction: &str,
) -> PyResult<Bound<'py, PyTuple>> {
    let py = rows.py();
    let mut totals = Totals::default();
    for row in rows.iter() {
        totals.add(&row, direction)?;
    }
    let weights = PyDict::new(py);
    for (size, [amount, volume]) in SIZES.iter().zip(totals.0) {
        let w = PyDict::new(py);
        w.set_item("amount", amount)?;
        w.set_item("volume", volume)?;
        weights.set_item(size, w)?;
    }
    PyTuple::new(py, [totals.values(py)?, weights])
}

#[pyfunction]
pub fn capital_flow_points<'py>(
    rows: &Bound<'py, PyAny>,
    zone: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = rows.py();
    let clock = LocalClock::new(zone)?;
    let mut points = BTreeMap::new();
    for row in rows.try_iter()? {
        let row = row?;
        let (day, time) = match row
            .get_item("capital_flow_item_time")
            .and_then(|v| clock.read(&v))
        {
            Ok(t) => t,
            Err(e)
                if e.is_instance_of::<PyKeyError>(py) || e.is_instance_of::<PyValueError>(py) =>
            {
                continue
            }
            Err(e) => return Err(e),
        };
        let field = |key| optional(Some(row.call_method1("get", (key,))?), false);
        let all = field("in_flow")?;
        let main = field("main_in_flow")?;
        let large = field("super_in_flow")?;
        let big = field("big_in_flow")?;
        let values = PyDict::new(py);
        values.set_item("整体", all)?;
        values.set_item("主力", main.or_else(|| Some(large? + big?)))?;
        values.set_item("特大单", large)?;
        values.set_item("大单", big)?;
        values.set_item("中单", field("mid_in_flow")?)?;
        values.set_item("小单", field("sml_in_flow")?)?;
        let stamp = time.stamp as i64;
        let point = PyDict::new(py);
        point.set_item("time", stamp)?;
        point.set_item("trade_date", day)?;
        point.set_item("values", values)?;
        points.insert(stamp, point);
    }
    PyList::new(py, points.into_values())
}
