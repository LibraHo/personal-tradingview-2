use crate::{calendar, job_store::cell};
use chrono::NaiveDate;
use nas_market_history::{Table, Value};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString},
};
use std::collections::HashMap;

type Key = (&'static str, NaiveDate, NaiveDate);
type Labels<'py> = [Bound<'py, PyString>; 4];

struct Projection<'py> {
    py: Python<'py>,
    include_observation: bool,
    default_provider: &'py Bound<'py, PyAny>,
    adjustment: &'py Bound<'py, PyAny>,
    time_label: &'py Bound<'py, PyAny>,
    session_fields: &'py Bound<'py, PyAny>,
    native_sessions: bool,
    json: Option<Bound<'py, PyAny>>,
    labels: Bound<'py, PyDict>,
    sessions: HashMap<Key, Labels<'py>>,
}

impl<'py> Projection<'py> {
    fn new(
        py: Python<'py>,
        include_observation: bool,
        default_provider: &'py Bound<'py, PyAny>,
        adjustment: &'py Bound<'py, PyAny>,
        time_label: &'py Bound<'py, PyAny>,
        session_fields: &'py Bound<'py, PyAny>,
        native_sessions: bool,
    ) -> Self {
        Self {
            py,
            include_observation,
            default_provider,
            adjustment,
            time_label,
            session_fields,
            native_sessions,
            json: None,
            labels: PyDict::new(py),
            sessions: HashMap::new(),
        }
    }
    fn fields(&mut self, d: &Bound<'py, PyDict>, extra: Option<Bound<'py, PyAny>>) -> PyResult<()> {
        let py = self.py;
        let Some(extra) = extra else { return Ok(()) };
        if !extra.is_truthy()? {
            return Ok(());
        }
        if self.json.is_none() {
            self.json = Some(py.import("json")?.getattr("loads")?);
        }
        let fields = self.json.as_ref().unwrap().call1((extra,))?;
        let observed = fields.call_method1("pop", ("_observed_at", py.None()))?;
        if self.include_observation && !observed.is_none() {
            d.set_item(pyo3::intern!(py, "observed_at"), observed)?;
        }
        if fields.is_truthy()? {
            d.set_item(pyo3::intern!(py, "fields"), fields)?;
        }
        Ok(())
    }
    fn provider(
        &mut self,
        d: &Bound<'py, PyDict>,
        origin: Option<Bound<'py, PyAny>>,
        cache: bool,
    ) -> PyResult<bool> {
        let py = self.py;
        d.set_item(pyo3::intern!(py, "adjustment"), self.adjustment)?;
        let provider = match origin {
            Some(v) if v.is_truthy()? => v,
            _ => match d.get_item(pyo3::intern!(py, "provider"))? {
                Some(v) if v.is_truthy()? => v,
                _ => self.default_provider.clone(),
            },
        };
        d.set_item(pyo3::intern!(py, "provider"), &provider)?;
        let label = if !cache {
            self.time_label.call1((&provider,))?
        } else if let Some(v) = self.labels.get_item(&provider)? {
            v
        } else {
            let v = self.time_label.call1((&provider,))?;
            self.labels.set_item(provider, &v)?;
            v
        };
        d.set_item(pyo3::intern!(py, "bar_label"), &label)?;
        label.eq("end")
    }
    fn session(
        &mut self,
        d: &Bound<'py, PyDict>,
        end: bool,
        known: Option<(bool, bool, i64)>,
    ) -> PyResult<()> {
        let py = self.py;
        if self.native_sessions {
            if let Some((us, long, stamp)) = known {
                if let Some((kind, day, trade)) = stamp
                    .checked_sub(i64::from(end))
                    .and_then(|s| calendar::session_parts(s, us))
                {
                    let key = (if long { "regular" } else { kind }, day, trade);
                    let labels = self.sessions.entry(key).or_insert_with(|| {
                        let trade = trade.to_string();
                        [
                            PyString::new(py, key.0),
                            PyString::new(py, &day.to_string()),
                            PyString::new(py, &trade),
                            PyString::new(py, &format!("{trade}:{}", key.0)),
                        ]
                    });
                    return Self::write_labels(py, d, labels);
                }
            }
        }
        let stamp = d
            .as_any()
            .get_item(pyo3::intern!(py, "time"))?
            .sub(i64::from(end))?;
        let fields = self
            .session_fields
            .call1((stamp, d.as_any().get_item(pyo3::intern!(py, "symbol"))?))?;
        let mut kind = fields.get_item(0)?;
        let period = d.as_any().get_item(pyo3::intern!(py, "period"))?;
        let long = if let Ok(s) = period.downcast_exact::<PyString>() {
            matches!(s.to_cow()?.as_ref(), "1d" | "1w" | "1mo")
        } else {
            py.import("app.main")?
                .getattr("LONG_PERIODS")?
                .contains(period)?
        };
        if long {
            kind = pyo3::intern!(py, "regular").clone().into_any();
        }
        let trade = fields.get_item(2)?;
        d.set_item(pyo3::intern!(py, "session"), &kind)?;
        d.set_item(pyo3::intern!(py, "calendar_date"), fields.get_item(1)?)?;
        d.set_item(pyo3::intern!(py, "trade_date"), &trade)?;
        d.set_item(
            pyo3::intern!(py, "session_date"),
            trade.add(":")?.add(kind)?,
        )?;
        Ok(())
    }
    fn write_labels(py: Python<'py>, d: &Bound<'py, PyDict>, labels: &Labels<'py>) -> PyResult<()> {
        d.set_item(pyo3::intern!(py, "session"), &labels[0])?;
        d.set_item(pyo3::intern!(py, "calendar_date"), &labels[1])?;
        d.set_item(pyo3::intern!(py, "trade_date"), &labels[2])?;
        d.set_item(pyo3::intern!(py, "session_date"), &labels[3])
    }
}

fn take<'py>(
    row: &Bound<'py, PyDict>,
    key: &Bound<'py, PyString>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let value = row.get_item(key)?;
    if value.is_some() {
        row.del_item(key)?;
    }
    Ok(value)
}

#[pyfunction]
pub fn decode_history<'py>(
    py: Python<'py>,
    rows: Bound<'py, PyList>,
    include_observation: bool,
    default_provider: &'py Bound<'py, PyAny>,
    adjustment: &'py Bound<'py, PyAny>,
    time_label: &'py Bound<'py, PyAny>,
    session_fields: &'py Bound<'py, PyAny>,
    native_sessions: bool,
) -> PyResult<Bound<'py, PyList>> {
    let mut projection = Projection::new(
        py,
        include_observation,
        default_provider,
        adjustment,
        time_label,
        session_fields,
        native_sessions,
    );
    for row in rows.iter() {
        let d = row.downcast::<PyDict>()?;
        projection.fields(d, take(d, pyo3::intern!(py, "extra_fields"))?)?;
        take(d, pyo3::intern!(py, "scope"))?;
        let end = projection.provider(d, take(d, pyo3::intern!(py, "origin"))?, rows.len() > 1)?;
        // Exact integer timestamps share the SQLite session path. Custom
        // numbers and float timestamps keep their host datetime conversion.
        let known = if native_sessions {
            let stamp = d.as_any().get_item(pyo3::intern!(py, "time"))?;
            let symbol = d.as_any().get_item(pyo3::intern!(py, "symbol"))?;
            let period = d.as_any().get_item(pyo3::intern!(py, "period"))?;
            match (
                stamp.downcast_exact::<pyo3::types::PyInt>(),
                symbol.downcast_exact::<PyString>(),
                period.downcast_exact::<PyString>(),
            ) {
                (Ok(time), Ok(symbol), Ok(period)) => Some((
                    symbol.to_cow()?.starts_with("US."),
                    matches!(period.to_cow()?.as_ref(), "1d" | "1w" | "1mo"),
                    time.extract::<i64>()?,
                )),
                _ => None,
            }
        } else {
            None
        };
        projection.session(d, end, known)?;
    }
    Ok(rows)
}

#[pyclass]
pub struct HistoryBatch {
    pub table: Option<Table>,
}
#[pymethods]
impl HistoryBatch {
    fn __len__(&self) -> usize {
        self.table.as_ref().map_or(0, |t| t.rows.len())
    }

    fn project<'py>(
        &mut self,
        py: Python<'py>,
        include_observation: bool,
        default_provider: &'py Bound<'py, PyAny>,
        adjustment: &'py Bound<'py, PyAny>,
        time_label: &'py Bound<'py, PyAny>,
        session_fields: &'py Bound<'py, PyAny>,
        native_sessions: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        let mut projection = Projection::new(
            py,
            include_observation,
            default_provider,
            adjustment,
            time_label,
            session_fields,
            native_sessions,
        );
        let table = self.table.take().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err("history batch already consumed")
        })?;
        let columns: Vec<_> = table.columns.iter().map(|s| PyString::new(py, s)).collect();
        let rows = PyList::empty(py);
        // These columns usually repeat across an entire history window. Reuse the
        // strings actually returned by SQLite, including old case-insensitive tables.
        let mut strings = HashMap::<String, Bound<'py, PyString>>::new();
        for values in table.rows {
            let d = PyDict::new(py);
            let mut origin = None;
            let mut extra = None;
            let mut stamp = None;
            let mut us = None;
            let mut long = None;
            for ((column, name), value) in table.columns.iter().zip(&columns).zip(values) {
                match (column.as_str(), value) {
                    ("scope", _) | ("extra_fields" | "origin", Value::Null) => {}
                    ("extra_fields", v) => extra = Some(cell(py, v)?.into_bound(py)),
                    ("origin", Value::Text(s)) => {
                        origin = Some(
                            strings
                                .entry(s)
                                .or_insert_with_key(|s| PyString::new(py, s))
                                .clone()
                                .into_any(),
                        )
                    }
                    ("origin", v) => origin = Some(cell(py, v)?.into_bound(py)),
                    ("symbol" | "period" | "mode", Value::Text(s)) => {
                        if column == "symbol" {
                            us = Some(s.starts_with("US."));
                        }
                        if column == "period" {
                            long = Some(matches!(s.as_str(), "1d" | "1w" | "1mo"));
                        }
                        d.set_item(
                            name,
                            &*strings
                                .entry(s)
                                .or_insert_with_key(|s| PyString::new(py, s)),
                        )?;
                    }
                    ("time", Value::Integer(t)) => {
                        stamp = Some(t);
                        d.set_item(name, t)?;
                    }
                    (_, v) => d.set_item(name, cell(py, v)?)?,
                }
            }
            projection.fields(&d, extra)?;
            let end = projection.provider(&d, origin, true)?;
            projection.session(
                &d,
                end,
                us.zip(long).zip(stamp).map(|((u, l), t)| (u, l, t)),
            )?;
            rows.append(d)?;
        }
        Ok(rows)
    }
}
