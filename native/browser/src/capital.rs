//! Align official flow and classified VWAP to the chart's candle intervals.
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Default)]
struct Projection {
    input: Vec<f64>,
    // Each result has a presence flag so zero remains distinct from missing.
    output: Vec<f64>,
    last: i32,
}

thread_local! { static STATE: RefCell<Projection> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn capital_buffer(length: usize) -> *mut f64 {
    STATE.with_borrow_mut(|s| {
        s.input.resize(length, 0.0);
        s.input.as_mut_ptr()
    })
}

#[derive(Default)]
struct PeriodGroup<'a> {
    points: Vec<&'a [f64]>,
    values: Vec<Option<f64>>,
}

fn period_values(points: &[&[f64]], labels: usize, vwap: bool) -> Vec<Option<f64>> {
    (0..labels)
        .map(|label| {
            let field = 3 + 4 * label;
            if vwap {
                let (mut amount, mut volume) = (0.0, 0.0);
                for p in points {
                    amount += p[field + 2];
                    volume += p[field + 3];
                }
                return (volume != 0.0 && !volume.is_nan()).then(|| amount / volume);
            }
            let mut total = 0.0;
            for p in points {
                if p[field] == 0.0 {
                    return None;
                }
                total += p[field + 1];
            }
            Some(total)
        })
        .collect()
}

#[no_mangle]
pub extern "C" fn capital_project(
    bars: usize,
    labels: usize,
    seconds: f64,
    long: bool,
    vwap: bool,
    delta: bool,
    shift: bool,
) -> *const f64 {
    STATE.with_borrow_mut(|s| {
        let (candles, rows) = s.input.split_at(3 * bars);
        let mut groups = BTreeMap::<u32, PeriodGroup<'_>>::new();
        let mut points: Vec<_> = rows.chunks_exact(3 + 4 * labels).collect();
        points.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
        let truncated = points
            .first()
            .filter(|p| long && !vwap && p[2] != 0.0)
            .map(|p| p[1] as u32);
        for p in points {
            groups.entry(p[1] as u32).or_default().points.push(p);
        }
        if long {
            for group in groups.values_mut() {
                group.values = period_values(&group.points, labels, vwap);
            }
        }
        s.last = -1;
        s.output.clear();
        s.output.resize(2 * labels * bars, 0.0);
        for (i, candle) in candles.chunks_exact(3).enumerate() {
            let key = candle[1] as u32;
            let Some(group) = groups.get(&key) else {
                continue;
            };
            let mut save = |label: usize, value: f64| {
                let k = 2 * (i * labels + label);
                s.last = i as i32;
                s.output[k] = 1.0;
                s.output[k + 1] = value;
            };
            if long {
                if truncated != Some(key) {
                    for (l, value) in group.values.iter().enumerate() {
                        if let Some(value) = value {
                            save(l, *value);
                        }
                    }
                }
                continue;
            }
            if candle[2] == 0.0 {
                continue;
            }
            let end_label = candle[2] == 2.0;
            let (start, end) = if end_label {
                (candle[0] - seconds, candle[0])
            } else {
                (candle[0], candle[0] + seconds)
            };
            let boundary = |t| {
                group.points.partition_point(|p| {
                    let stamp = if shift { p[0] + 60.0 } else { p[0] };
                    if end_label {
                        stamp <= t
                    } else {
                        stamp < t
                    }
                })
            };
            let begin = boundary(start);
            let stop = boundary(end);
            if begin >= stop {
                continue;
            }
            let last = group.points[stop - 1];
            for label in 0..labels {
                let field = 3 + 4 * label;
                if last[field] == 0.0 {
                    continue;
                }
                let mut value = last[field + 1];
                if delta && begin > 0 {
                    let before = group.points[begin - 1];
                    if before[field] == 0.0 {
                        continue;
                    }
                    value -= before[field + 1];
                }
                save(label, value);
            }
        }
        s.output.as_ptr()
    })
}

/// Most recent candle with at least one selected non-gap sample, including zero.
#[no_mangle]
pub extern "C" fn capital_last_sample() -> i32 {
    STATE.with_borrow(|s| s.last)
}
