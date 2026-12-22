use chrono::{Duration, NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::America::New_York;
use pyo3::{exceptions::PyValueError, prelude::*};
use std::collections::{BTreeMap, HashMap};

type Bucket = ([f64; 4], bool);
type Bar = (i64, [f64; 4], bool);

#[derive(PartialEq)]
struct Print {
    millis: i64,
    price: f64,
    qty: f64,
    side: usize,
    kind: String,
    sign: Option<i32>,
}

#[pyclass]
#[derive(Default)]
pub struct PressureTape {
    day: Option<NaiveDate>,
    seen: HashMap<i64, Print>,
    minutes: BTreeMap<i64, Bucket>,
    first: i64,
    last: i64,
}

#[pymethods]
impl PressureTape {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    #[pyo3(signature=(sequence, stamp, price, qty, direction, kind, sign=None))]
    fn add(
        &mut self,
        sequence: i64,
        stamp: &str,
        price: f64,
        qty: f64,
        direction: &str,
        kind: &str,
        sign: Option<i32>,
    ) -> PyResult<()> {
        let local = NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S%.f")
            .map_err(|_| PyValueError::new_err("无效美东成交时间"))?;
        let instant = New_York
            .from_local_datetime(&local)
            .single()
            .ok_or_else(|| PyValueError::new_err("美东时间存在夏令时歧义"))?;
        let day = (local + Duration::hours(4)).date();
        if self.day.is_some_and(|current| day < current) {
            return Ok(());
        }
        let millis = instant.timestamp_millis();
        if self.day != Some(day) {
            *self = Self {
                day: Some(day),
                first: millis,
                last: millis,
                ..Self::default()
            };
        }
        self.first = self.first.min(millis);
        self.last = self.last.max(millis);
        let minute = instant.timestamp().div_euclid(60) * 60;
        let side = match direction {
            "BUY" => 0,
            "SELL" => 1,
            "NEUTRAL" => 2,
            _ => 3,
        };
        let print = Print {
            millis,
            price,
            qty,
            side,
            kind: kind.to_owned(),
            sign,
        };
        // The published wire type has no original-trade reference or action enum.
        // Conflicting identities cannot safely be resolved by arrival order.
        if let Some(old) = self.seen.get(&sequence) {
            if old != &print {
                self.minutes
                    .entry(old.millis.div_euclid(60000) * 60)
                    .or_default()
                    .1 = true;
                self.minutes.entry(minute).or_default().1 = true;
            }
            return Ok(());
        }
        let bucket = self.minutes.entry(minute).or_default();
        if !qty.is_finite()
            || qty <= 0.
            || !price.is_finite()
            || price <= 0.
            || matches!(
                kind,
                "UNKNOWN" | "N/A" | "CANCEL" | "CORRECTION" | "CORRECT"
            )
        {
            bucket.1 = true;
        } else {
            bucket.0[side] += qty;
        }
        self.seen.insert(sequence, print);
        Ok(())
    }

    fn coverage(&self) -> Option<(i64, i64)> {
        self.day.map(|_| (self.first, self.last))
    }

    fn bars(&self, minutes: i64) -> PyResult<Vec<Bar>> {
        if !matches!(minutes, 1 | 5) {
            return Err(PyValueError::new_err("周期必须为 1 或 5"));
        }
        let width = minutes * 60;
        let mut grouped = BTreeMap::<i64, Bucket>::new();
        for (minute, (values, uncertain)) in &self.minutes {
            let group = grouped.entry(minute.div_euclid(width) * width).or_default();
            for (sum, value) in group.0.iter_mut().zip(values) {
                *sum += value;
            }
            group.1 |= uncertain;
        }
        Ok(grouped
            .into_iter()
            .map(|(t, (values, uncertain))| (t, values, uncertain))
            .collect())
    }
}
