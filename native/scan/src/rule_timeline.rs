//! Align scan rules without future bars and retain evidence for incomplete streaks.
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

enum Temporal {
    Current,
    All,
    Any,
    Count,
    Streak,
}

#[pyclass(frozen)]
pub struct RuleTimeline {
    ends: Vec<f64>,
    starts: Vec<f64>,
    previous_confirmed: Vec<Option<usize>>,
    confirmed: Vec<bool>,
    states: Vec<Option<bool>>,
    mode: Temporal,
    offset: usize,
    window: usize,
    minimum: usize,
    maximum: Option<usize>,
}

type Checked<'py> = (isize, bool, bool, Bound<'py, PyDict>);

#[pymethods]
impl RuleTimeline {
    #[new]
    #[pyo3(signature = (ends, starts, confirmed, states, mode, offset, window, minimum, maximum))]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        ends: Vec<f64>,
        starts: Vec<f64>,
        confirmed: Vec<bool>,
        states: Vec<Option<bool>>,
        mode: &str,
        offset: usize,
        window: usize,
        minimum: usize,
        maximum: Option<usize>,
    ) -> PyResult<Self> {
        let mode = match mode {
            "current" => Temporal::Current,
            "all" => Temporal::All,
            "any" => Temporal::Any,
            "count" => Temporal::Count,
            "streak" => Temporal::Streak,
            _ => return Err(PyValueError::new_err("unknown temporal mode")),
        };
        // Same-period decisions pass empty clocks and address their source directly.
        if ends.len() != starts.len()
            || ends.len() != confirmed.len()
            || (!ends.is_empty() && ends.len() != states.len())
            || window == 0
        {
            return Err(PyValueError::new_err("inconsistent scan rule timeline"));
        }
        let mut last = None;
        let previous_confirmed = confirmed
            .iter()
            .enumerate()
            .map(|(i, flag)| {
                if *flag {
                    last = Some(i);
                }
                last
            })
            .collect();

        Ok(Self {
            ends,
            starts,
            previous_confirmed,
            confirmed,
            states,
            mode,
            offset,
            window,
            minimum,
            maximum,
        })
    }

    pub(super) fn check<'py>(
        &self,
        py: Python<'py>,
        index: usize,
        cross_period: bool,
        cutoff: f64,
        preview: bool,
    ) -> PyResult<Checked<'py>> {
        let pos = if cross_period {
            self.aligned_index(cutoff, preview)
        } else {
            Some(index)
        };
        self.check_position(py, pos)
    }
}

impl RuleTimeline {
    pub(super) fn check_position<'py>(
        &self,
        py: Python<'py>,
        pos: Option<usize>,
    ) -> PyResult<Checked<'py>> {
        // Negative positions retain their distance: the history-shortage response uses it.
        let j = pos.map_or(-1, |i| i as isize) - self.offset as isize;
        let evidence = PyDict::new(py);
        let Some(i) = usize::try_from(j).ok() else {
            return Ok((j, false, false, evidence));
        };
        let state = self
            .states
            .get(i)
            .ok_or_else(|| PyValueError::new_err("scan index out of bounds"))?;
        let Some(current) = *state else {
            return Ok((j, false, false, evidence));
        };
        let (ok, valid) = match self.mode {
            Temporal::Current => (current, true),
            Temporal::Streak => {
                let run = self.states[..=i]
                    .iter()
                    .rev()
                    .take_while(|x| **x == Some(true))
                    .count();
                let exact = i
                    .checked_sub(run)
                    .is_some_and(|k| self.states[k] == Some(false));
                evidence.set_item("streak", run)?;
                evidence.set_item("streak_exact", exact)?;
                let valid =
                    exact || (run >= self.minimum && !self.maximum.is_some_and(|max| run <= max));
                (valid && self.in_range(run), valid)
            }
            _ => {
                let slice = &self.states[(i + 1).saturating_sub(self.window)..=i];
                if slice.len() < self.window || slice.contains(&None) {
                    evidence.set_item("window", self.window)?;
                    (false, false)
                } else {
                    let count = slice.iter().filter(|x| **x == Some(true)).count();
                    evidence.set_item("count", count)?;
                    evidence.set_item("window", self.window)?;
                    (
                        match self.mode {
                            Temporal::All => count == self.window,
                            Temporal::Any => count > 0,
                            _ => self.in_range(count),
                        },
                        true,
                    )
                }
            }
        };
        Ok((j, ok, valid, evidence))
    }
    pub(super) fn state(&self, index: isize) -> Option<bool> {
        self.states
            .get(usize::try_from(index).ok()?)
            .copied()
            .flatten()
    }

    fn in_range(&self, n: usize) -> bool {
        n >= self.minimum && self.maximum.is_none_or(|max| n <= max)
    }

    fn aligned_index(&self, cutoff: f64, preview: bool) -> Option<usize> {
        if preview {
            if let Some(i) = self.starts.partition_point(|t| *t <= cutoff).checked_sub(1) {
                if !self.confirmed[i] {
                    return Some(i);
                }
            }
        }
        let i = self.ends.partition_point(|t| *t <= cutoff).checked_sub(1)?;
        self.previous_confirmed[i]
    }
}
