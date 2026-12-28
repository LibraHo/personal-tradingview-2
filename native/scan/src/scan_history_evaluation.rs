//! Coordinate cross-period indicator history, monitor checkpoints and delayed close boundaries.
use crate::python_db::with_connection;
use pyo3::{
    exceptions::{PyAttributeError, PyValueError},
    prelude::*,
    types::{PyDict, PySet},
};

type Obj<'py> = Bound<'py, PyAny>;

pub struct ScanHistoryEvaluation {
    service: Py<PyAny>,
    app: Py<PyAny>,
    data: Py<PyAny>,
    plan: Py<PyAny>,
    symbol: Py<PyAny>,
    period: Py<PyAny>,
    requested: Py<PyDict>,
    checkpoint: Py<PyAny>,
    since: Py<PyAny>,
    monitor: bool,
    keys: Vec<Py<PyAny>>,
    revalidated: Py<PySet>,
    cursor: usize,
    trend_starts: std::collections::BTreeMap<String,f64>,
    locked_pages: std::collections::BTreeMap<String, u8>,
}

impl ScanHistoryEvaluation {
    fn new<'py>(
        service: &Obj<'py>,
        app: &Obj<'py>,
        data: &Obj<'py>,
        plan: &Obj<'py>,
        period: &Obj<'py>,
        monitor: &Obj<'py>,
        symbol: &Obj<'py>,
    ) -> PyResult<Self> {
        let py = app.py();
        let active = monitor.is_truthy()?;
        let mut checkpoint = 0_i64.into_pyobject(py)?.into_any();
        let mut since = py.None().into_bound(py);
        if active {
            let saved = with_connection(&service.getattr("db")?, |db| {
                db.call_method1("execute",("SELECT payload FROM scan_checkpoints WHERE monitor_id=? AND symbol=? AND period=?",
                                         (monitor.get_item("id")?,symbol,period)))?.call_method0("fetchone")
            })?;
            let state = if saved.is_truthy()? {
                app.getattr("json")?
                    .call_method1("loads", (saved.get_item(0)?,))?
            } else {
                PyDict::new(py).into_any()
            };
            let stored = (
                state.call_method1("get", ("plan_id",))?,
                state.call_method1("get", ("plan_version",))?,
                state.call_method1("get", ("market_feed", ""))?,
            )
                .into_pyobject(py)?;
            let current = (
                plan.get_item("id")?,
                plan.get_item("version")?,
                service.call_method0("feed_identity")?,
            )
                .into_pyobject(py)?;
            if stored.as_any().eq(current)? {
                checkpoint = state.call_method1("get", ("time", 0))?;
            }
            since = if checkpoint.is_truthy()? {
                checkpoint.clone()
            } else {
                monitor.call_method1("get", ("activated_at",))?
            };
        }
        let mut lookback = plan.call_method1("get", ("lookback", 1))?;
        if active
            && monitor.call_method1("get", ("backfill",))?.is_truthy()?
            && !checkpoint.is_truthy()?
            && lookback.lt(50)?
        {
            lookback = 50_i64.into_pyobject(py)?.into_any();
        }
        let requested = PyDict::new(py);
        requested.call_method1("update", (plan,))?;
        requested.set_item("lookback", lookback)?;
        let periods = PySet::empty(py)?;
        periods.add(period)?;
        let mut trend_starts=std::collections::BTreeMap::<String,f64>::new();
        let mut locked_pages = std::collections::BTreeMap::new();
        for rule in plan.get_item("rules")?.try_iter()? {
            let rule = rule?;
            // The same scan can cover multiple markets. Bind the symbol's
            // calendar only to this request, never mutate the saved plan.
            for key in ["left", "right"] {
                let side = rule.call_method1("get", (key,))?;
                if let Ok(op) = side.downcast::<PyDict>() {
                    if op.get_item("name")?.is_some_and(|v| v.eq("TREND").unwrap_or(false)) {
                        let selected=rule.call_method1("get",("period",))?;
                        let frame=if selected.is_truthy()? {&selected} else {period};
                        let start=side.get_item("params")?.get_item("time1")?.extract::<f64>()?;
                        trend_starts.entry(frame.extract()?).and_modify(|t| *t=t.min(start)).or_insert(start);
                    }
                    if op.get_item("name")?.is_some_and(|v| v.eq("CHANLUN").unwrap_or(false)) {
                        requested.set_item("_chan_us", symbol.extract::<String>()?.starts_with("US."))?;
                        if op.get_item("line")?.and_then(|v| v.extract::<String>().ok())
                            .is_some_and(|line| line.ends_with("_LOCKED")) {
                            let selected = rule.call_method1("get", ("period",))?;
                            let key = if selected.is_truthy()? { &selected } else { period };
                            locked_pages.insert(key.extract::<String>()?, 12);
                        }
                    }
                }
            }
            if rule.call_method1("get", ("period",))?.is_truthy()? {
                periods.add(rule.get_item("period")?)?;
            }
        }
        Ok(Self {
            service: service.clone().unbind(),
            app: app.clone().unbind(),
            data: data.clone().unbind(),
            plan: plan.clone().unbind(),
            symbol: symbol.clone().unbind(),
            period: period.clone().unbind(),
            requested: requested.unbind(),
            since: since.unbind(),
            checkpoint: checkpoint.unbind(),
            monitor: active,
            keys: periods.iter().map(Bound::unbind).collect(),
            revalidated: PySet::empty(py)?.unbind(),
            cursor: 0,
            trend_starts,
            locked_pages,
        })
    }

    /// Make at most one asynchronous refresh at a time, in the V1 set iteration order.
    fn refresh<'py>(&mut self, py: Python<'py>) -> PyResult<Option<(Obj<'py>, Obj<'py>)>> {
        let app = self.app.bind(py);
        while let Some(k) = self.keys.get(self.cursor) {
            self.cursor += 1;
            let key = k.bind(py);
            let rows = self.data.bind(py).get_item(key)?;
            if !rows.is_instance(&app.getattr("ScanBars")?)? {
                continue;
            }
            rows.call_method0("check")?;
            if !app
                .getattr("time")?
                .call_method0("time")?
                .ge(rows.getattr("valid_until")?)?
            {
                continue;
            }
            let done = self.revalidated.bind(py);
            if done.contains(key)? {
                return Err(PyValueError::new_err(format!(
                    "{key} 行情已进入下一周期，请重新检查"
                )));
            }
            done.add(key)?;
            let args = PyDict::new(py);
            args.set_item(
                "live",
                self.plan.bind(py).call_method1("get", ("live", true))?,
            )?;
            args.set_item("mode", rows.getattr("mode")?)?;
            args.set_item("session_end", rows.getattr("session_end")?)?;
            let future = self.service.bind(py).call_method(
                "load",
                (self.symbol.bind(py), key),
                Some(&args),
            )?;
            return Ok(Some((key.clone(), future)));
        }
        self.cursor = 0;
        Ok(None)
    }

    // Match the chart's preferred 639 closed bars where available. This
    // remains a soft target: a listing with only 80 bars can still be scanned.
    fn prefetch<'py>(&mut self, py: Python<'py>) -> PyResult<Option<(String, Obj<'py>)>> {
        for (period, budget) in &mut self.locked_pages {
            if *budget == 0 { continue; }
            let rows = self.data.bind(py).get_item(period.as_str())?;
            if !rows.is_instance(&self.app.bind(py).getattr("ScanBars")?)? { continue; }
            let tail_open = rows.len()? > 0 && !rows.get_item(-1)?.get_item("confirmed")?.is_truthy()?;
            let target = 639 + usize::from(tail_open);
            if rows.len()? < target {
                *budget -= 1;
                return Ok(Some((period.clone(), rows.call_method1("older", (target,))?)));
            }
        }
        Ok(None)
    }

    fn evaluate<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        let app = self.app.bind(py);
        let data = self.data.bind(py);
        // Reuse history paging until both anchors are on the actual trading grid.
        for (frame,start) in &self.trend_starts {
            let rows=data.get_item(frame.as_str())?;
            let n=rows.len()?;
            if n>0 && rows.get_item(0)?.get_item("time")?.gt(*start)? {
                return Err(PyErr::from_value(app.call_method1("HistoryShortage",(frame,n+1,n))?));
            }
        }
        let period = self.period.bind(py);
        let checkpoint = self.checkpoint.bind(py);
        if checkpoint.is_truthy()?
            && data
                .get_item(period)?
                .get_item(0)?
                .get_item("time")?
                .gt(checkpoint)?
        {
            let len = data.get_item(period)?.len()?;
            return Err(PyErr::from_value(
                app.call_method1("HistoryShortage", (period, len + 1, len))?,
            ));
        }
        let limit = if self.monitor {
            Some(data.get_item(period)?.len()?)
        } else {
            None
        };
        let opts = PyDict::new(py);
        opts.set_item("strict", true)?;
        opts.set_item("since", self.since.bind(py))?;
        app.getattr("asyncio")?.call_method(
            "to_thread",
            (
                app.getattr("evaluate")?,
                data,
                self.requested.bind(py),
                period,
                limit,
            ),
            Some(&opts),
        )
    }

    fn current(&self, py: Python<'_>) -> PyResult<bool> {
        for key in &self.keys {
            let now = self.app.bind(py).getattr("time")?.call_method0("time")?;
            let rows = self.data.bind(py).get_item(key.bind(py))?;
            let valid = match rows.getattr("valid_until") {
                Ok(t) => now.lt(t)?,
                Err(e) if e.is_instance_of::<PyAttributeError>(py) => now.lt(f64::INFINITY)?,
                Err(e) => return Err(e),
            };
            if !valid {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn older<'py>(&self, shortage: &Obj<'py>) -> PyResult<Option<Obj<'py>>> {
        let py = shortage.py();
        let rows = self.data.bind(py).get_item(shortage.getattr("period")?)?;
        if !rows.is_instance(&self.app.bind(py).getattr("ScanBars")?)? {
            return Ok(None);
        }
        Ok(Some(
            rows.call_method1("older", (shortage.getattr("needed")?,))?,
        ))
    }
}

use crate::scan_io::{Io, ScanRequest};

#[pyfunction]
pub fn scan_evaluate_history<'py>(
    service: &Obj<'py>,
    app: &Obj<'py>,
    data: &Obj<'py>,
    plan: &Obj<'py>,
    period: &Obj<'py>,
    monitor: &Obj<'py>,
    symbol: &Obj<'py>,
) -> PyResult<ScanRequest> {
    let request = ScanHistoryEvaluation::new(service, app, data, plan, period, monitor, symbol)?;
    Ok(ScanRequest::new(move |io| request.run(io)))
}

impl ScanHistoryEvaluation {
    async fn run(mut self, io: Io) -> PyResult<Py<PyAny>> {
        loop {
            while let Some((key, pending)) = Python::with_gil(|py| {
                self.refresh(py)
                    .map(|v| v.map(|(k, v)| (k.unbind(), v.unbind())))
            })? {
                let fresh = io.wait(pending).await?;
                Python::with_gil(|py| self.data.bind(py).set_item(key, fresh))?;
            }
            if let Some((key, pending)) = Python::with_gil(|py| {
                self.prefetch(py).map(|v| v.map(|(k, page)| (k, page.unbind())))
            })? {
                let more = io.wait(pending).await?;
                if !Python::with_gil(|py| more.bind(py).is_truthy())? {
                    self.locked_pages.remove(&key);
                }
                continue;
            }
            // A checkpoint can predate the window before the evaluator even runs.
            let result = match Python::with_gil(|py| self.evaluate(py).map(Bound::unbind)) {
                Ok(pending) => io.wait(pending).await,
                Err(error) => Err(error),
            };
            match result {
                Ok(result) => {
                    if Python::with_gil(|py| self.current(py))? {
                        return Ok(result);
                    }
                }
                Err(error) => {
                    let shortage = Python::with_gil(|py| {
                        error
                            .value(py)
                            .is_instance(&self.app.bind(py).getattr("HistoryShortage")?)
                    })?;
                    if !shortage {
                        return Err(error);
                    }
                    let page = Python::with_gil(|py| {
                        self.older(error.value(py)).map(|v| v.map(Bound::unbind))
                    })?;
                    if let Some(page) = page {
                        let more = io.wait(page).await?;
                        if Python::with_gil(|py| more.bind(py).is_truthy())? {
                            continue;
                        }
                    }
                    return Python::with_gil(|py| {
                        let boundary =
                            PyValueError::new_err(format!("{}；可用历史已到边界", error.value(py)));
                        boundary.set_cause(py, Some(error));
                        Err(boundary)
                    });
                }
            }
        }
    }
}
