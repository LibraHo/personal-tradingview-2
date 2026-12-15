//! Mainland one-minute chart adaptations. Rows use OpenD shares and yuan.
//! Only completed prior sessions may supply a reference close.
// Build with rustc --edition 2021 --crate-type cdylib --target wasm32-unknown-unknown -C opt-level=s -C panic=abort -C strip=symbols native/intraday.rs -o web/src/wasm/intraday.wasm
use std::cell::RefCell;
thread_local! {
    static INPUT: RefCell<Vec<[f64;11]>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<[f64;2]>> = const { RefCell::new(Vec::new()) };
}
#[no_mangle]
pub extern "C" fn tdx_rows(n: usize) -> *mut [f64; 11] {
    INPUT.with_borrow_mut(|v| {
        v.resize(n, [0.; 11]);
        v.as_mut_ptr()
    })
}
type Line<'a> = &'a mut [[f64; 2]];

fn update(last: &mut f64, value: f64, alpha: f64) {
    *last += alpha * (value - *last);
}
fn clock(t: f64) -> i64 {
    ((t as i64 + 28800) % 86400) / 60
}

#[no_mangle]
pub extern "C" fn intraday_six(plan: usize) -> *const f64 {
    let Some(&width) = [2, 1, 5, 3, 3, 3].get(plan) else {
        return std::ptr::null();
    };
    INPUT.with_borrow(|rows| {
        OUTPUT.with_borrow_mut(|output| {
            output.clear();
            output.resize(rows.len() * width, [0.; 2]);
            let mut lines: Vec<_> = output.chunks_mut(rows.len().max(1)).collect();
            let mut start = 0;
            while start < rows.len() {
                let day = |i: usize| (rows[i][9] as i64 + 28800) / 86400;
                let mut end = start + 1;
                while end < rows.len() && day(end) == day(start) {
                    end += 1
                }
                let prior = start
                    .checked_sub(1)
                    .map(|i| &rows[i])
                    .filter(|r| clock(r[9]) == 900 && r[3] > 0.)
                    .map(|r| r[3]);
                session(&rows[start..end], prior, plan, &mut lines, start);
                start = end;
            }
            output.as_ptr().cast()
        })
    })
}

fn session(rows: &[[f64; 11]], prior: Option<f64>, plan: usize, out: &mut [Line], offset: usize) {
    let mut fast = rows[0][3];
    let mut slow = fast;
    let mut dea = 0.;
    let mut previous_diff = 0.;
    let mut last_cross = [None, None];
    let (mut volume, mut weighted, mut max_v, mut max_c, mut max_amount) =
        (0., 0., 0_f64, 0_f64, 0_f64);
    let (mut net, mut large_net, mut total, mut sell_peak) = (0., 0., 0., 0_f64);
    let (mut abs, mut up, mut pressure, mut eye) = (0., 0., 0., 0_f64);
    let mut peaks = std::collections::VecDeque::<f64>::new();
    let mut amounts = std::collections::VecDeque::<f64>::new();
    let mut last_attack = None;
    let mut valid_volume = true;
    let mut valid_amount = true;
    let mut continuous = matches!(clock(rows[0][9]), 570 | 571);
    for (i, r) in rows.iter().enumerate() {
        let put = |line: &mut Line, x: f64| {
            if x.is_finite() {
                line[offset + i] = [x, 1.]
            }
        };
        let (low, c, v, amount) = (r[2], r[3], r[4], r[5]);
        let previous = &rows[i.saturating_sub(1)];
        let prev = previous[3];
        let now = clock(r[9]);
        if i > 0
            && r[9] - previous[9] != 60.
            && !(clock(previous[9]) == 690 && matches!(now, 780 | 781))
        {
            continuous = false
        }
        valid_volume &= r[8] as u32 & 16 != 0 && v.is_finite() && v >= 0.;
        let has_amount = r[8] as u32 & 32 != 0 || (valid_volume && v == 0.);
        valid_amount &= has_amount;
        let direction = if c > prev {
            1.
        } else if c < prev {
            -1.
        } else {
            0.
        };
        match plan {
            0 | 4 if valid_volume => {
                volume += v;
                weighted += c * v;
                let average = weighted / volume;
                let rising = i >= 6 && v > rows[i - 5][4] && previous[4] > rows[i - 6][4];
                let threshold = if plan == 0 { 1. } else { 1.1 };
                let burst = continuous
                    && rising
                    && c >= prev
                    && prev > rows[i - 2][3]
                    && c > average
                    && v * 5. > rows[i - 4..=i].iter().map(|b| b[4]).sum::<f64>()
                    && v >= previous[4] * threshold
                    && c >= max_c
                    && v >= max_v
                    && prior.is_some_and(|p| c <= p * 1.025 + 1e-10);
                max_c = max_c.max(c);
                max_v = max_v.max(v);
                if plan == 0 {
                    put(&mut out[0], average);
                    if burst {
                        put(&mut out[1], 1.)
                    }
                } else {
                    // Convert shares to lots before applying the original VOL/C/3 threshold.
                    let q = v / 300. / c;
                    if direction != 0. && q != 100. {
                        total += q
                    }
                    if q > 100. {
                        large_net += direction * q
                    }
                    put(&mut out[0], 100. * large_net / total);
                    if burst {
                        put(&mut out[1], 1.)
                    }
                    let prior_buy = if i >= 2 && prev > rows[i - 2][3] {
                        previous[4]
                    } else {
                        0.
                    };
                    if direction < 0. {
                        sell_peak = sell_peak.max(v)
                    }
                    if continuous
                        && sell_peak > 0.
                        && direction > 0.
                        && v > sell_peak
                        && prior_buy <= sell_peak
                        && last_attack.is_none_or(|j| i > j + 30)
                    {
                        last_attack = Some(i);
                        if has_amount && amount > 12_000_000. {
                            put(&mut out[2], 1.)
                        }
                    }
                }
            }
            1 => {
                let delta = low - previous[2];
                update(&mut abs, delta.abs(), 1. / 3.);
                update(&mut up, delta.max(0.), 1. / 3.);
                if up > 0. {
                    update(&mut pressure, 1000. * abs / up, 0.5)
                }
                peaks.push_back(pressure);
                if peaks.len() > 38 {
                    peaks.pop_front();
                }
                let trough = rows[i.saturating_sub(37)..=i].iter().all(|b| low <= b[2]);
                let impulse = if trough && up > 0. {
                    pressure * 0.5 + peaks.iter().copied().fold(0., f64::max)
                } else {
                    0.
                };
                update(&mut eye, impulse, 0.5);
                if up > 0. {
                    put(&mut out[0], eye / 618.)
                }
            }
            2 => {
                update(&mut fast, c, 2. / 13.);
                update(&mut slow, c, 2. / 27.);
                let diff = fast - slow;
                let old_dea = dea;
                update(&mut dea, diff, 0.2);
                put(&mut out[0], 2. * (diff - dea));
                put(&mut out[1], diff);
                put(&mut out[2], dea);
                let bull = diff > dea;
                if (bull && previous_diff <= old_dea) || (diff < dea && previous_diff >= old_dea) {
                    let slot = &mut last_cross[usize::from(bull)];
                    if let Some((price, d)) = *slot {
                        if bull && dea < 0. && c < price && diff > d {
                            put(&mut out[3], 1.)
                        }
                        if !bull && dea > 0. && c > price && diff < d {
                            put(&mut out[4], 1.)
                        }
                    }
                    *slot = Some((c, diff));
                }
                previous_diff = diff;
            }
            3 if valid_amount => {
                net += direction * amount;
                max_c = max_c.max(c);
                put(&mut out[0], c);
                put(&mut out[1], max_c);
                put(&mut out[2], net / 10000.);
            }
            5 if has_amount => {
                let a = amount / 10000.;
                max_amount = max_amount.max(a);
                amounts.push_back(a);
                if amounts.len() > 60 {
                    amounts.pop_front();
                }
                put(&mut out[0], a);
                if valid_amount {
                    put(&mut out[1], max_amount);
                    put(&mut out[2], amounts.iter().copied().fold(0., f64::max));
                }
            }
            _ => (),
        }
    }
}
