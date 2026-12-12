//! Classify main-pane signals before the chart applies indicator-specific styles.
use std::cell::RefCell;

pub(crate) fn crossing(before: f64, after: f64, previous_d: f64, d: f64) -> Option<(bool, f64)> {
    if (before <= 0. && after > 0.) || (before >= 0. && after < 0.) {
        Some((
            after > 0.,
            previous_d + (before / (before - after)) * (d - previous_d),
        ))
    } else {
        None
    }
}

#[derive(Default)]
pub(crate) struct Kdj {
    prior: Option<(f64, f64)>,
    low: usize,
    high: usize,
    armed: u8,
}

impl Kdj {
    fn observe(&mut self, k: f64, d: f64) -> Option<(bool, f64)> {
        self.low = if k <= 25. && d <= 25. {
            self.low + 1
        } else {
            0
        };
        self.high = if k >= 75. && d >= 75. {
            self.high + 1
        } else {
            0
        };
        let after = k - d;
        self.prior
            .replace((after, d))
            .and_then(|(before, prior)| crossing(before, after, prior, d))
    }

    pub(crate) fn candle(&mut self, k: f64, d: f64) -> [bool; 3] {
        let cross = self.observe(k, d);
        let golden = cross.is_some_and(|(up, height)| up && height <= 25.);
        let dead = cross.is_some_and(|(up, height)| !up && height >= 75.);
        [
            golden,
            dead,
            !golden && !dead && self.low.max(self.high) >= 3,
        ]
    }

    fn marks(&mut self, k: f64, d: f64, below: f64, above: f64, limits: u32) -> u32 {
        let cross = self.observe(k, d);
        let mut flags = 0;
        if self.low >= 3 {
            flags |= 1;
            if self.low == 3 {
                self.armed = 1;
            }
        }
        if self.high >= 3 {
            flags |= 2;
            if self.high == 3 {
                self.armed = 2;
            }
        }
        if let Some((up, height)) = cross {
            if self.armed == if up { 1 } else { 2 } {
                flags |= if up { 4 } else { 8 };
                self.armed = 0;
            }
            if up && (limits & 1 == 0 || height < below) {
                flags |= 16;
            }
            if !up && (limits & 2 == 0 || height > above) {
                flags |= 32;
            }
        }
        flags
    }
}

#[derive(Default)]
struct Buffer {
    values: Vec<f64>,
    mask: Vec<u8>,
}
thread_local! { static DATA: RefCell<Buffer> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn mark_rows(count: usize, width: usize) -> *mut f64 {
    DATA.with_borrow_mut(|b| {
        b.values.resize(count * width, 0.);
        b.values.as_mut_ptr()
    })
}

/// Both the crosshair and main-candle signals use crossings from or
/// through zero. A gap (NaN at the boundary) breaks the pair.
#[no_mangle]
pub extern "C" fn macd_cross(before: f64, after: f64) -> u32 {
    if before <= 0. && after > 0. {
        1
    } else if before >= 0. && after < 0. {
        2
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn mark_scan(kind: u32, below: f64, above: f64, limits: u32) -> *const u8 {
    DATA.with_borrow_mut(|buffer| {
        let Buffer { values, mask } = buffer;
        let width = match kind {
            0 | 1 => 3,
            2 => 9,
            3 => 2,
            4 => 1,
            _ => return std::ptr::null(),
        };
        let mut kdj = Kdj::default();
        let mut previous = None;
        mask.clear();
        for row in values.chunks_exact(width) {
            let flags = match kind {
                0 | 1 if row[2] == 0. => {
                    kdj = Kdj::default();
                    0
                }
                0 => kdj.marks(row[0], row[1], below, above, limits),
                1 => {
                    let [g, d, e] = kdj.candle(row[0], row[1]);
                    g as u32 | (d as u32) << 1 | (e as u32) << 2
                }
                2 => {
                    let reds = (row[8] != 0.).then(|| row[..6].iter().sum::<f64>());
                    let transition = match reds {
                        Some(6.) if previous != Some(6.) => 1,
                        Some(0.) if previous != Some(0.) => 2,
                        Some(3.) if previous.is_some() && previous != Some(3.) => {
                            if previous.is_some_and(|v| v > 3.) {
                                4
                            } else {
                                8
                            }
                        }
                        _ => 0,
                    };
                    previous = reds;
                    transition | ((row[6] == 1.) as u32) << 4 | ((row[7] == 1.) as u32) << 5
                }
                3 => ((row[0] == 1.) as u32) | ((row[1] == 1.) as u32) << 1,
                _ => {
                    let prior = previous.replace(row[0]).unwrap_or(f64::NAN);
                    macd_cross(prior, row[0])
                }
            };
            mask.push(flags as u8);
        }
        mask.as_ptr()
    })
}

thread_local! { static CROSS: RefCell<[f64;2]> = const { RefCell::new([0.;2]) }; }
#[no_mangle]
pub extern "C" fn kdj_cross(previous_k: f64, previous_d: f64, k: f64, d: f64) -> *const f64 {
    let Some((up, height)) = crossing(previous_k - previous_d, k - d, previous_d, d) else {
        return std::ptr::null();
    };
    CROSS.with_borrow_mut(|out| {
        *out = [f64::from(up), height];
        out.as_ptr()
    })
}
