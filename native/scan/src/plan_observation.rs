//! Intraday and daily trading-plan observations. Quotes retain their original scalar
//! types, including integer prices. No order placement or account access is involved.
use crate::{order_preview::get, plan_defense::section};
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList},
};

fn change<'py>(
    start: &Bound<'py, PyAny>,
    finish: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if start.is_none() || finish.is_none() {
        Ok(start.py().None().into_bound(start.py()))
    } else {
        finish.sub(start)?.call_method1("__round__", (8,))
    }
}

type Prices<'py> = [Bound<'py, PyAny>; 3];

fn prices<'py>(candle: &Bound<'py, PyAny>, intraday: bool) -> PyResult<Option<Prices<'py>>> {
    if intraday {
        if !candle.is_truthy()? {
            return Ok(None);
        }
        for key in ["high", "low", "close"] {
            let v = get(candle, key)?;
            if !(v.is_instance_of::<PyFloat>() || v.is_instance_of::<PyInt>())
                || !v.extract::<f64>()?.is_finite()
                || !v.gt(0)?
            {
                return Ok(None);
            }
        }
    }
    let low = candle.get_item("low")?;
    let high = candle.get_item("high")?;
    let close = candle.get_item("close")?;
    if intraday && (!low.le(&close)? || !close.le(&high)?) {
        return Ok(None);
    }
    Ok(Some([low, high, close]))
}

type Outcome<'py> = (
    Prices<'py>,
    Bound<'py, PyAny>,
    Option<bool>,
    Option<bool>,
    Option<&'static str>,
);

#[pyfunction]
#[pyo3(signature=(candle,side,full,stop,finish,target,dynamic,intraday))]
#[allow(clippy::too_many_arguments)]
pub fn plan_outcome<'py>(
    candle: &Bound<'py, PyAny>,
    side: &str,
    full: bool,
    stop: &Bound<'py, PyAny>,
    finish: &Bound<'py, PyAny>,
    target: &Bound<'py, PyAny>,
    dynamic: bool,
    intraday: bool,
) -> PyResult<Outcome<'py>> {
    let found = prices(candle, intraday)?;
    let mut stop_hit = None;
    let mut profit_hit = None;
    let error = if found.is_none() {
        Some("缺少已收盘的有效行情")
    } else if intraday && dynamic && (finish.is_none() || (full && stop.is_none())) {
        Some("跟随点位数据不足")
    } else {
        None
    };
    if let Some([low, high, _]) = &found {
        if full && !stop.is_none() {
            stop_hit = Some(if side == "BUY" {
                low.le(stop)?
            } else {
                high.ge(stop)?
            });
        }
        if full && !target.is_none() {
            profit_hit = Some(if side == "BUY" {
                high.ge(target)?
            } else {
                low.le(target)?
            });
        }
    }
    let py = candle.py();
    let result = found.unwrap_or_else(|| std::array::from_fn(|_| py.None().into_bound(py)));
    Ok((result, change(stop, finish)?, stop_hit, profit_hit, error))
}

#[derive(Default)]
struct Hits {
    yes: bool,
    unknown: bool,
}

impl Hits {
    fn add(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.yes |= value.eq(true)?;
        self.unknown |= value.is_none();
        Ok(())
    }
    fn value(&self) -> Option<bool> {
        if self.yes {
            Some(true)
        } else if self.unknown {
            None
        } else {
            Some(false)
        }
    }
}

#[pyfunction]
pub fn plan_summary<'py>(rows: &Bound<'py, PyList>) -> PyResult<Bound<'py, PyDict>> {
    let py = rows.py();
    let options = PyDict::new(py);
    options.set_item(
        "key",
        py.import("operator")?
            .call_method1("itemgetter", ("close_time",))?,
    )?;
    rows.call_method("sort", (), Some(&options))?;
    let first = rows.get_item(0)?;
    let last = rows.as_any().get_item(-1)?;
    let output = PyDict::new(py);
    output.call_method1("update", (&last,))?;
    let mut stop = Hits::default();
    let mut profit = Hits::default();
    let (mut high, mut low): (Option<Bound<PyAny>>, Option<Bound<PyAny>>) = (None, None);
    let mut incomplete = 0;
    let mut full = true;
    for row in rows.iter() {
        incomplete += usize::from(row.get_item("error")?.is_truthy()?);
        full &= row.get_item("full_session")?.is_truthy()?;
        stop.add(&row.get_item("stop_hit")?)?;
        profit.add(&row.get_item("profit_hit")?)?;
        if !row.get_item("close")?.is_none() {
            let h = row.get_item("high")?;
            if match &high {
                None => true,
                Some(x) => h.gt(x)?,
            } {
                high = Some(h);
            }
            let l = row.get_item("low")?;
            if match &low {
                None => true,
                Some(x) => l.lt(x)?,
            } {
                low = Some(l);
            }
        }
    }
    let start = first.as_any().get_item("open_stop")?;
    output.set_item("bar_count", rows.len())?;
    output.set_item("incomplete_count", incomplete)?;
    output.set_item("full_session", full)?;
    output.set_item("stop_hit", stop.value())?;
    output.set_item("profit_hit", profit.value())?;
    output.set_item("open_stop", &start)?;
    output.set_item(
        "change",
        change(&start, &last.as_any().get_item("close_stop")?)?,
    )?;
    output.set_item("high", high)?;
    output.set_item("low", low)?;
    Ok(output)
}

type Obj<'py> = Bound<'py, PyAny>;

struct Observation<'py> {
    revision: Obj<'py>,
    symbol: Obj<'py>,
    side: Obj<'py>,
    effective: Obj<'py>,
    rule: Obj<'py>,
    target: Obj<'py>,
    initial: Obj<'py>,
    final_stop: Obj<'py>,
}

impl<'py> Observation<'py> {
    fn new(version: &Obj<'py>) -> PyResult<Self> {
        let details = section(version, "details")?;
        let initial = get(version, "stop")?;
        Ok(Self {
            revision: version.get_item("revision")?,
            symbol: version.get_item("symbol")?,
            side: version.get_item("side")?,
            effective: version
                .py()
                .import("datetime")?
                .getattr("datetime")?
                .call_method1("fromisoformat", (version.get_item("updated_at")?,))?
                .call_method0("timestamp")?,
            rule: get(&section(&details, "risk")?, "defense_reference")?,
            target: get(&section(&details, "levels")?, "take_profit")?,
            final_stop: initial.clone(),
            initial,
        })
    }

    fn record(
        self,
        day: &Obj<'py>,
        start: &Obj<'py>,
        end: &Obj<'py>,
        period: Option<&Obj<'py>>,
        candle: &Obj<'py>,
        now: &Obj<'py>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = day.py();
        let dynamic = self.rule.is_truthy()?;
        let full = self.effective.le(start)?;
        let stop = if full {
            self.initial
        } else {
            py.None().into_bound(py)
        };
        let ([low, high, close], delta, stop_hit, profit_hit, error) = plan_outcome(
            candle,
            &self.side.extract::<String>()?,
            full,
            &stop,
            &self.final_stop,
            &self.target,
            dynamic,
            period.is_some(),
        )?;
        // Intraday and daily records retain their respective field order for existing exports.
        let row = PyDict::new(py);
        row.set_item("day", day)?;
        if let Some(period) = period {
            row.set_item("period", period)?;
        }
        row.set_item("revision", self.revision)?;
        row.set_item("symbol", self.symbol)?;
        row.set_item("side", self.side)?;
        if period.is_some() {
            row.set_item("open_time", start)?;
            row.set_item("close_time", end)?;
            row.set_item("session", "regular")?;
            row.set_item("full_session", full)?;
            row.set_item("dynamic", dynamic)?;
            row.set_item("reference", self.rule)?;
            row.set_item("low", low)?;
            row.set_item("high", high)?;
            row.set_item("close", close)?;
            row.set_item("open_stop", stop)?;
            row.set_item("close_stop", self.final_stop)?;
            row.set_item("take_profit", self.target)?;
            row.set_item("change", delta)?;
            row.set_item("stop_hit", stop_hit)?;
            row.set_item("profit_hit", profit_hit)?;
            row.set_item("error", error)?;
        } else {
            row.set_item("session", "regular")?;
            row.set_item("close_time", py.get_type::<PyInt>().call1((end,))?)?;
            row.set_item("open_stop", stop)?;
            row.set_item("close_stop", self.final_stop)?;
            row.set_item("take_profit", self.target)?;
            row.set_item("low", low)?;
            row.set_item("high", high)?;
            row.set_item("close", close)?;
            row.set_item("stop_hit", stop_hit)?;
            row.set_item("profit_hit", profit_hit)?;
            row.set_item("full_session", full)?;
            row.set_item("dynamic", dynamic)?;
            row.set_item("change", delta)?;
            row.set_item("reference", self.rule)?;
        }
        row.set_item("updated_at", now.call0()?)?;
        Ok(row)
    }
}

#[pyfunction]
pub fn plan_observe_bar<'py>(
    version: &Obj<'py>,
    slot: &Obj<'py>,
    period: &Obj<'py>,
    series: &Obj<'py>,
    reference: &Obj<'py>,
    previous: &Obj<'py>,
    now: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = version.py();
    let start = slot.get_item(0)?;
    let end = slot.get_item(1)?;
    let mut observation = Observation::new(version)?;
    let candle = if series.is_truthy()? {
        series.getattr("by_end")?.call_method1("get", (&end,))?
    } else {
        py.None().into_bound(py)
    };
    if observation.rule.is_truthy()? {
        let level = |stamp: &Obj<'py>| {
            if reference.is_truthy()? {
                reference.call_method1("level", (version, stamp))
            } else {
                Ok(py.None().into_bound(py))
            }
        };
        observation.final_stop = level(&end)?;
        if observation.effective.le(&start)?
            && previous.is_truthy()?
            && previous.ge(&observation.effective)?
        {
            observation.initial = level(&start)?;
        }
    }
    observation.record(&slot.get_item(2)?, &start, &end, Some(period), &candle, now)
}

#[pyfunction]
pub fn plan_observe_day<'py>(
    plan: &Obj<'py>,
    market: &Obj<'py>,
    day: &Obj<'py>,
    days: &Obj<'py>,
    candle: &Obj<'py>,
    refs: &Obj<'py>,
    previous: &Obj<'py>,
    prior: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let session =
        |date: &Obj<'py>| module.call_method1("session", (market, date, days.get_item(date)?));
    let hours = session(day)?;
    let mut observation = Observation::new(plan)?;
    if observation.rule.is_truthy()? {
        let period = observation.rule.get_item("period")?;
        let level = |date: &Obj<'py>| {
            let bars =
                module.call_method1("reference_slice", (refs, &period, market, days, date))?;
            module.call_method1("defense_value", (plan, bars))
        };
        observation.final_stop = level(day)?;
        if previous.is_truthy()? && observation.effective.le(session(previous)?.get_item(1)?)? {
            observation.initial = if prior.is_truthy()?
                && prior.get_item("revision")?.eq(&observation.revision)?
                && !prior.get_item("close_stop")?.is_none()
            {
                prior.get_item("close_stop")?
            } else {
                level(previous)?
            };
        }
    }
    observation.record(
        day,
        &hours.get_item(0)?,
        &hours.get_item(1)?,
        None,
        candle,
        &module.getattr("ledger")?.getattr("now")?,
    )
}
