//! Assemble one scan decision with aligned operand values and evidence.
use crate::rule_timeline::RuleTimeline;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList},
};

struct Operand {
    values: Py<PyAny>,
    offset: isize,
    name: String,
}

impl Operand {
    fn new(spec: &Bound<'_, PyAny>, values: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            values: values.clone().unbind(),
            offset: spec.call_method1("get", ("offset", 0))?.extract()?,
            name: spec.get_item("name")?.extract()?,
        })
    }

    fn value<'py>(&self, py: Python<'py>, i: isize) -> PyResult<Bound<'py, PyAny>> {
        if i < 0 {
            return Ok(py.None().into_bound(py));
        }
        self.values.bind(py).get_item(i)
    }
}

struct Rule {
    period: String,
    cross_period: bool,
    offset: usize,
    temporal: String,
    name: Py<PyAny>,
    rows: Py<PyAny>,
    left: Operand,
    right: Operand,
    needed: isize,
    timeline: Py<RuleTimeline>,
    clocks: Option<(Py<PyAny>, Py<PyAny>, bool)>,
}

impl Rule {
    fn stamp<'py>(&self, py: Python<'py>, i: isize) -> PyResult<Bound<'py, PyAny>> {
        if i < 0 {
            return Ok(py.None().into_bound(py));
        }
        self.rows
            .bind(py)
            .get_item(i)?
            .get_item(pyo3::intern!(py, "time"))
    }
    fn shortage(
        &self,
        py: Python<'_>,
        exception: &Bound<'_, PyAny>,
        extra: isize,
    ) -> PyResult<PyErr> {
        let n = self.rows.bind(py).len()?;
        Ok(PyErr::from_value(exception.call1((
            &self.period,
            n as isize + extra,
            n,
        ))?))
    }
}

#[pyclass]
pub struct ScanRules {
    rules: Vec<Rule>,
    join_all: bool,
    shortage: Py<PyAny>,
}

#[pymethods]
impl ScanRules {
    #[new]
    fn new(join_all: bool, shortage: Py<PyAny>) -> Self {
        Self {
            rules: Vec::new(),
            join_all,
            shortage,
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature=(rule,needed,period,cross_period,rows,left,right,timeline,clocks=None))]
    fn add(
        &mut self,
        rule: &Bound<'_, PyDict>,
        needed: isize,
        period: String,
        cross_period: bool,
        rows: Py<PyAny>,
        left: &Bound<'_, PyAny>,
        right: &Bound<'_, PyAny>,
        timeline: Py<RuleTimeline>,
        clocks: Option<(Py<PyAny>, Py<PyAny>, bool)>,
    ) -> PyResult<()> {
        let spec = rule.as_any();
        self.rules.push(Rule {
            period,
            cross_period,
            rows,
            needed,
            timeline,
            clocks,
            temporal: spec
                .call_method1("get", ("temporal", "current"))?
                .extract()?,
            offset: spec.call_method1("get", ("offset", 0))?.extract()?,
            name: spec.call_method1("get", ("name", ""))?.unbind(),
            left: Operand::new(&spec.get_item("left")?, left)?,
            right: Operand::new(&spec.get_item("right")?, right)?,
        });
        Ok(())
    }

    fn check<'py>(
        &self,
        py: Python<'py>,
        idx: usize,
        cutoff: &Bound<'py, PyAny>,
        preview: bool,
        required: bool,
    ) -> PyResult<(bool, bool, Bound<'py, PyList>)> {
        let checks = PyList::empty(py);
        let mut matched = self.join_all;
        let mut all_valid = true;
        let numeric = crate::scan_evaluate::ordinary_clock(cutoff, true);
        for r in &self.rules {
            let timeline = r.timeline.borrow(py);
            let (j, ok, valid, evidence) = match &r.clocks {
                Some((ends, starts, fast)) if r.cross_period && (!fast || numeric.is_none()) => {
                    let pos = crate::scan_evaluate::aligned(
                        r.rows.bind(py),
                        ends.bind(py),
                        starts.bind(py),
                        cutoff,
                        preview,
                    )?;
                    timeline.check_position(py, pos)?
                }
                _ => timeline.check(
                    py,
                    idx,
                    r.cross_period,
                    match numeric {
                        Some(n) => n,
                        None => cutoff.extract::<f64>()?,
                    },
                    preview,
                )?,
            };
            if required && j + 1 < r.needed {
                return Err(r.shortage(py, self.shortage.bind(py), r.needed - j - 1)?);
            }
            if required && !valid {
                if r.temporal == "streak"
                    && timeline.state(j) == Some(true)
                    && !evidence
                        .get_item("streak_exact")?
                        .is_some_and(|v| v.is_truthy().unwrap_or(false))
                {
                    return Err(r.shortage(py, self.shortage.bind(py), 1)?);
                }
                return Err(PyValueError::new_err(format!(
                    "{} 指标数据缺失：{} / {}，无法判断本次条件",
                    r.period, r.left.name, r.right.name
                )));
            }
            let check = PyDict::new(py);
            check.set_item(pyo3::intern!(py, "ok"), ok)?;
            check.set_item(pyo3::intern!(py, "valid"), valid)?;
            check.set_item(pyo3::intern!(py, "left"), r.left.value(py, j)?)?;
            check.set_item(pyo3::intern!(py, "right"), r.right.value(py, j)?)?;
            check.set_item(pyo3::intern!(py, "previous_left"), r.left.value(py, j - 1)?)?;
            check.set_item(
                pyo3::intern!(py, "previous_right"),
                r.right.value(py, j - 1)?,
            )?;
            check.set_item(pyo3::intern!(py, "period"), &r.period)?;
            let stamp = r.stamp(py, j)?;
            check.set_item(pyo3::intern!(py, "time"), &stamp)?;
            check.set_item(pyo3::intern!(py, "offset"), r.offset)?;
            check.set_item(pyo3::intern!(py, "temporal"), &r.temporal)?;
            check.set_item(pyo3::intern!(py, "name"), r.name.bind(py))?;
            let shifted = |offset| {
                if offset == 0 {
                    Ok(stamp.clone())
                } else {
                    r.stamp(py, j - offset)
                }
            };
            let left_time = shifted(r.left.offset)?;
            let right_time = if r.left.offset == r.right.offset {
                left_time.clone()
            } else {
                shifted(r.right.offset)?
            };
            check.set_item(pyo3::intern!(py, "left_time"), left_time)?;
            check.set_item(pyo3::intern!(py, "right_time"), right_time)?;
            check.update(evidence.as_mapping())?;
            checks.append(check)?;
            all_valid &= valid;
            if self.join_all {
                matched &= ok;
            } else {
                matched |= ok;
            }
        }
        Ok((all_valid && matched, all_valid, checks))
    }
}
