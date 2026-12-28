//! Line prices on the chart's compressed time axis. Each actual bar takes one slot.
#[derive(Clone, Copy)]
pub struct Trend {
    end: f64,
    last: f64,
    slope: f64,
}
impl Trend {
    pub fn project(times: &[f64], [a, p, b, q]: [f64; 4]) -> Option<Self> {
        if !(a < b && p > 0. && q > 0.) || times.windows(2).any(|w| w[1] <= w[0]) {
            return None;
        }
        let slot = |time| {
            let i = times.partition_point(|&t| t < time);
            let next = *times.get(i)?;
            if next == time {
                return Some(i as f64);
            }
            let prev = times[i.checked_sub(1)?];
            Some((i - 1) as f64 + (time - prev) / (next - prev))
        };
        let start = slot(a)?;
        let end = slot(b)?;
        let slope = (q - p) / (end - start);
        slope.is_finite().then_some(Self {
            end,
            last: q,
            slope,
        })
    }
    pub fn at(&self, i: usize) -> Option<f64> {
        let offset = i as f64 - self.end;
        let price = self.last + offset * self.slope;
        (offset >= 0. && price.is_finite() && price > 0.).then_some(price)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_gaps_and_anchor_visibility() {
        for gap in [300., 5700., 63300., 236100.] {
            let t = [100., 400., 400. + gap];
            let line = Trend::project(&t, [100., 100., 400., 101.]).unwrap();
            assert_eq!(line.at(0), None);
            assert_eq!(line.at(1), Some(101.));
            assert_eq!(line.at(2), Some(102.));
            assert!(Trend::project(&t[1..], [100., 100., 400., 101.]).is_none());
        }
    }
}
