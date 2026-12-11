use crate::{
    extra::{self, Bar, Indicator, Point},
    SumMode,
};
use std::cell::RefCell;

thread_local! {
    static BARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn reserve_bars(count: usize) -> *mut Bar {
    BARS.with_borrow_mut(|bars| {
        bars.resize(count, Bar::default());
        bars.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn calculate_extra(operation: usize, n: usize, k: usize, d: usize) -> *const f64 {
    let Some(&(_, indicator)) = Indicator::ALL.get(operation) else {
        return std::ptr::null();
    };
    if [n, k, d].iter().any(|&v| !(1..=2000).contains(&v)) {
        return std::ptr::null();
    }
    BARS.with_borrow(|bars| {
        let lines = extra::calculate(bars, indicator, n, k, d, SumMode::Browser);
        pack(lines)
    })
}

#[no_mangle]
pub extern "C" fn calculate_directional(dmi: bool, period: f64, multiplier: f64) -> *const f64 {
    BARS.with_borrow(|bars| {
        pack(crate::directional::calculate(
            bars,
            dmi,
            period,
            multiplier,
            crate::EmaFormula::Delta,
        ))
    })
}

pub(super) fn pack(lines: Vec<extra::Line>) -> *const f64 {
    OUTPUT.with_borrow_mut(|out| {
        out.clear();
        for line in lines {
            for value in line.1 {
                let pair = match value {
                    Point::Gap => [0.0, 0.0],
                    Point::Number(n) => [n, 1.0],
                    Point::IntegerZero => [0.0, 1.0],
                };
                out.extend_from_slice(&pair);
            }
        }
        out.as_ptr()
    })
}

thread_local! {
    static SIX_PARAMS: RefCell<[u32;19]> = const { RefCell::new([0;19]) };
    static SIX_VOTES: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn six_params() -> *mut u32 {
    SIX_PARAMS.with_borrow_mut(|p| p.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn calculate_sixpulse() -> *const f64 {
    let p = SIX_PARAMS.with_borrow(|p| p.map(|n| n as usize));
    if p.contains(&0) {
        return std::ptr::null();
    }
    BARS.with_borrow(|bars| {
        let result = crate::sixpulse::calculate(bars, &p, SumMode::Plain);
        pack_series(&crate::sixpulse::LINES, result)
    })
}

fn pack_series(
    names: &[&'static str],
    result: impl IntoIterator<Item = crate::sixpulse::Series>,
) -> *const f64 {
    pack(
        names
            .iter()
            .zip(result)
            .map(|(name, line)| extra::Line(name, line.into_iter().map(Point::from).collect()))
            .collect(),
    )
}

#[no_mangle]
pub extern "C" fn six_votes(len: usize) -> *mut f64 {
    SIX_VOTES.with_borrow_mut(|v| {
        v.resize(len, 0.0);
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn six_signals(
    rows: usize,
    size: usize,
    enter: f64,
    leave: f64,
    live: bool,
) -> *const f64 {
    SIX_VOTES.with_borrow(|values| {
        let votes: Vec<_> = (0..rows)
            .map(|row| {
                values[row * size..(row + 1) * size]
                    .iter()
                    .map(|v| if v.is_nan() { None } else { Some(*v) })
                    .collect()
            })
            .collect();
        pack_series(
            &crate::sixpulse::SIGNALS,
            crate::sixpulse::signals(&votes, enter, leave, live),
        )
    })
}
