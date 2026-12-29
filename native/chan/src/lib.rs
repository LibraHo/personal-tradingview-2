//! Shared analysis of closed, ordered OHLCV bars. The caller owns market
//! calendars and the cutoff. All times are original bar labels, including
//! known_bar, which can only be used *after* that bar has closed.
use serde_json::{json, Value};

mod centers;
pub use centers::entry_touch;
mod pens;
mod segments;
mod signals;
mod previews;
mod pen_div;
mod force;
pub use pen_div::reference_pen_divergences;

pub const ENGINE_VERSION: &str = "nas-chan-2.0.1";
pub const PROFILE: &str = "locked-new-pen-v2";
pub type Row = (i64, f64, f64, f64, f64, Option<f64>);

#[derive(Clone, Copy)]
struct Pivot {
    bar: usize,
    price: f64,
    top: bool,
    block: usize,
    observed: usize,
}
#[derive(Clone, Copy)]
struct Leg {
    a: Pivot,
    b: Pivot,
    known: usize,
}
impl Leg {
    fn low(self) -> f64 {
        self.a.price.min(self.b.price)
    }
    fn high(self) -> f64 {
        self.a.price.max(self.b.price)
    }
    fn json(self, r: &[Row]) -> Value {
        json!({"from":r[self.a.bar].0,"to":r[self.b.bar].0,"p0":self.a.price,"p1":self.b.price,
            "known_bar":r[self.known].0,"lag_bars":self.known-self.b.bar,
            "first_seen_at":r[self.b.observed].0})
    }
}

/// One history at a time. Append-only updates advance the inclusion, pivot,
/// pen and MACD machines. Corrections, truncation or changed left boundaries
/// replay the exact supplied history. All derived levels use the same cutoff.
#[derive(Default)]
pub struct Session {
    rows: Vec<Row>,
    pens: pens::Pens,
    momentum: signals::Momentum,
}

impl Session {
    fn sync(&mut self, rows: &[Row]) -> bool {
        if !rows.starts_with(&self.rows) {
            *self = Self::default();
        }
        for &row in &rows[self.rows.len()..] {
            if self.rows.last().is_some_and(|x| x.0 >= row.0)
                || ![row.1, row.2, row.3, row.4].iter().all(|v| v.is_finite())
                || row.2 < row.1.max(row.4)
                || row.3 > row.1.min(row.4)
                || row.5.is_some_and(|v| !v.is_finite() || v < 0.)
            {
                *self = Self::default();
                return false;
            }
            self.rows.push(row);
            self.pens.push(&self.rows);
            self.momentum.push(row.4);
        }
        true
    }

    /// Scanner path without chart or higher-level serialization.
    pub fn signals(&mut self, rows: &[Row]) -> Vec<Value> {
        self.watch_events(rows).0
    }

    /// Structural signals and divergences from the same locked pens as the chart.
    pub fn watch_events(&mut self, rows: &[Row]) -> (Vec<Value>, Vec<Value>) {
        if !self.sync(rows) {
            return (vec![], vec![]);
        }
        let legs = &self.pens.legs;
        self.momentum.signals(rows, legs, &centers::find(legs))
    }

    pub fn update(&mut self, rows: &[Row]) -> Value {
        self.update_evidence(rows, true)
    }

    fn update_evidence(&mut self, rows: &[Row], include_blocks: bool) -> Value {
        let valid = self.sync(rows);
        let rows = &self.rows;
        let mut out = self.pens.evidence(rows, include_blocks);
        out["engine_version"] = json!(ENGINE_VERSION);
        if !valid {
            out["error"] = json!("invalid_bars")
        }
        let pens = &self.pens.legs;
        let zones = centers::find(pens);
        self.annotate(&mut out, &zones);
        let (signals, divs) = self.momentum.signals(rows, pens, &zones);
        out["centers"] = Value::Array(centers::describe(rows, pens, &zones));
        out["swing_candidates"] = Value::Array(self.swing_candidates(&zones, &signals));
        out["previews"] = Value::Array(self.previews(&zones, &signals));
        out["signals"] = Value::Array(signals);
        out["pen_divergences"] = Value::Array(self.locked_pen_divergences());
        out["divergences"] = Value::Array(divs);
        let mut levels = vec![];
        let (mut legs, mut detail) = segments::build(rows, pens);
        out["segments"] = Value::Array(detail.clone());
        // Each parent uses at least three contiguous completed children.
        // Level numbers are structural depth, never chart periods.
        while !legs.is_empty() {
            let centers = centers::describe(rows, &legs, &centers::find(&legs));
            let mut item = json!({"level":levels.len()+1});
            item["segments"] = Value::Array(detail);
            item["centers"] = Value::Array(centers);
            levels.push(item);
            (legs, detail) = segments::build(rows, &legs);
        }
        out["levels"] = Value::Array(levels);
        out
    }
}

pub fn analyze(rows: &[Row]) -> Value {
    Session::default().update(rows)
}

/// The service exposes the reference inclusion path separately. Keep the
/// merged blocks for internal analysis, but omit their per-bar JSON objects.
pub fn analyze_for_report(rows: &[Row]) -> Value {
    Session::default().update_evidence(rows, false)
}

#[cfg(test)]
mod tests;
