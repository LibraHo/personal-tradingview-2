use super::{period, size, Bar, Json, Lines, Point, SumMode};
use nas_market_indicators::sixpulse::{self, LINES, PARAMS, SIGNALS};

pub(super) struct Pulse {
    periods: [usize; 19],
    confirm: Option<Confirm>,
}
struct Confirm {
    votes: Vec<usize>,
    enter: usize,
    leave: usize,
    live: bool,
}
impl Confirm {
    fn parse(p: &Json) -> Option<Self> {
        let mut votes = Vec::new();
        if let Some(labels) = p.get("enabled") {
            for label in labels.as_array()? {
                let index = LINES[..6].iter().position(|key| label == key)?;
                if votes.contains(&index) {
                    return None;
                }
                votes.push(index);
            }
        } else {
            votes.extend(0..6);
        }
        let n = votes.len();
        let enter = period(p, "enterReds", 5.min(n))?;
        let leave = period(p, "exitGreens", 3.min(n))?;
        if enter > n || leave > n || enter + leave <= n {
            return None;
        }
        let live = match p.get("confirm") {
            None => false,
            Some(v) if v == "next_bar" => false,
            Some(v) if v == "live" => true,
            _ => return None,
        };
        Some(Self {
            votes,
            enter,
            leave,
            live,
        })
    }
}
impl Pulse {
    pub fn parse(p: &Json, defaults: &Json, signal: bool) -> Option<Self> {
        let mut periods = [0; 19];
        for (field, key) in periods.iter_mut().zip(PARAMS) {
            *field = size(p.get(key).unwrap_or(&defaults[key]))?;
        }
        if periods[0] >= periods[1] || periods[6] >= periods[7] || periods[15] >= periods[17] {
            return None;
        }
        let confirm = if signal {
            Some(Confirm::parse(p)?)
        } else {
            None
        };
        Some(Self { periods, confirm })
    }

    pub fn calculate(&self, bars: &[Bar], mode: SumMode) -> Lines {
        let mut data = sixpulse::calculate(bars, &self.periods, mode);
        if let Some(confirm) = &self.confirm {
            let votes: Vec<_> = confirm
                .votes
                .iter()
                .map(|&index| data[index].clone())
                .collect();
            let signals = sixpulse::signals(
                &votes,
                confirm.enter as f64,
                confirm.leave as f64,
                confirm.live,
            );
            data[6].clone_from(&signals[0]);
            data.extend(signals);
        }
        LINES
            .into_iter()
            .chain(SIGNALS)
            .zip(data)
            .enumerate()
            .map(|(i, (name, values))| {
                let points = values
                    .into_iter()
                    .map(|v| match v {
                        Some(v) if i < 7 || i >= LINES.len() => Point::Integer(v as i32),
                        _ => Point::from(v),
                    })
                    .collect();
                (name.into(), points)
            })
            .collect()
    }
}
