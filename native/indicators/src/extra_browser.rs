use crate::{
    extra::{self, Bar, Indicator, Point},
    SumMode,
};
use std::cell::RefCell;

thread_local! {
    static BARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    static ADVANCED_PARAMS: RefCell<[f64; 13]> = const { RefCell::new([1.; 13]) };
    static HISTOGRAM: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static OPENS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    static VWAP_RESETS: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn vwap_resets(n: usize) -> *mut u8 {
    VWAP_RESETS.with_borrow_mut(|r| {
        r.resize(n, 0);
        r.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn vwap() -> *const f64 {
    BARS.with_borrow(|bars| {
        VWAP_RESETS.with_borrow(|r| {
            if r.len() != bars.len() {
                return std::ptr::null();
            }
            pack_series(&["main"], [crate::averages::vwap(bars, r, true)])
        })
    })
}

#[no_mangle]
pub extern "C" fn advanced_params() -> *mut f64 {
    ADVANCED_PARAMS.with_borrow_mut(|p| p.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn advanced_opens(count: usize) -> *mut f64 {
    OPENS.with_borrow_mut(|v| {
        v.resize(count, 0.);
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn msigm8_histogram(n: usize) -> *mut f64 {
    HISTOGRAM.with_borrow_mut(|v| {
        v.resize(n, 0.);
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn msigm8_lines(
    fast: usize,
    slow: usize,
    signal: usize,
    valid: usize,
    buffer: f64,
) -> *const f64 {
    BARS.with_borrow(|bars| {
        crate::msigm8::calculate(bars, fast, slow, signal, valid, buffer)
            .map(pack)
            .unwrap_or(std::ptr::null())
    })
}

#[no_mangle]
pub extern "C" fn msigm8_signals(valid: usize, buffer: f64) -> *const f64 {
    BARS.with_borrow(|bars| {
        HISTOGRAM.with_borrow(|hist| {
            crate::msigm8::signals(bars, hist, valid, buffer)
                .map(pack)
                .unwrap_or(std::ptr::null())
        })
    })
}

#[no_mangle]
pub extern "C" fn calculate_advanced(operation: usize) -> *const f64 {
    use crate::advanced::{calculate, Indicator, Params};
    let Some(&(_, indicator)) = Indicator::ALL.get(operation) else {
        return std::ptr::null();
    };
    let Some(params) = ADVANCED_PARAMS.with_borrow(|v| Params::from_fields(*v)) else {
        return std::ptr::null();
    };
    BARS.with_borrow(|bars| {
        OPENS.with_borrow(|opens| {
            calculate(bars, opens, indicator, params, SumMode::Browser, |v| v * v)
                .map(pack)
                .unwrap_or(std::ptr::null())
        })
    })
}

#[no_mangle]
pub extern "C" fn reserve_bars(count: usize) -> *mut Bar {
    BARS.with_borrow_mut(|bars| {
        bars.resize(count, Bar::default());
        bars.as_mut_ptr()
    })
}

// Derive projection order from the same kernels that fill OUTPUT. A new line
// in an indicator must not shift the browser's interpretation of its neighbors.
fn indicator_catalog() -> Vec<u8> {
    use crate::advanced::{calculate, Indicator, Params};
    use crate::{msigm8, sixpulse};
    let params = Params::from_fields([1.; 13]).expect("valid unit periods");
    let advanced: Vec<_> = Indicator::ALL
        .into_iter()
        .map(|(name, indicator)| {
            let lines: Vec<_> = calculate(&[], &[], indicator, params, SumMode::Browser, |v| v * v)
                .expect("empty series")
                .into_iter()
                .map(|line| line.0)
                .collect();
            serde_json::json!({
                "name": name, "lines": lines, "needsOpen": indicator == Indicator::Bop,
                "periodNames": indicator == Indicator::Expma,
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "advancedOutputs": advanced, "advancedFields": Params::FIELDS,
        "sixPeriods": sixpulse::PARAMS, "sixNames": sixpulse::LINES,
        "sixSignals": sixpulse::SIGNALS,
        "msigm8Names": msigm8::SIGNALS, "msigm8Oscillator": msigm8::OSCILLATOR,
    }))
    .expect("indicator catalog")
}

thread_local! { static INDICATOR_CATALOG: Vec<u8> = indicator_catalog(); }

#[no_mangle]
pub extern "C" fn indicator_catalog_ptr() -> *const u8 {
    INDICATOR_CATALOG.with(|data| data.as_ptr())
}

#[no_mangle]
pub extern "C" fn indicator_catalog_len() -> usize {
    INDICATOR_CATALOG.with(|data| data.len())
}

// Use the kernel's operation numbers and actual line order. The editor lists
// Vortex first and hides OBV's unused period, as in V1.
fn extra_catalog() -> Vec<u8> {
    let mut items = Vec::new();
    for (index, (name, indicator)) in Indicator::ALL.into_iter().enumerate() {
        let period = indicator.default_period();
        let mut fields = vec![("period", period)];
        match indicator {
            Indicator::Stoch => fields.extend([
                ("smoothK", Indicator::SMOOTHING),
                ("smoothD", Indicator::SMOOTHING),
            ]),
            Indicator::Obv => fields.clear(),
            _ => {}
        }
        let lines: Vec<_> = extra::calculate(
            &[],
            indicator,
            period,
            Indicator::SMOOTHING,
            Indicator::SMOOTHING,
            SumMode::Browser,
        )
        .into_iter()
        .map(|line| line.0)
        .collect();
        items.push((name, index, lines, period, fields));
    }
    items.sort_by_key(|item| item.0 != "VORTEX");
    serde_json::to_vec(&items).expect("static indicator definitions")
}

thread_local! { static EXTRA_CATALOG: Vec<u8> = extra_catalog(); }

#[no_mangle]
pub extern "C" fn extra_catalog_ptr() -> *const u8 {
    EXTRA_CATALOG.with(|data| data.as_ptr())
}

#[no_mangle]
pub extern "C" fn extra_catalog_len() -> usize {
    EXTRA_CATALOG.with(Vec::len)
}

#[no_mangle]
pub extern "C" fn valid_extra_period(value: f64) -> bool {
    value.fract() == 0.0 && (1.0..=2000.0).contains(&value)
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
                    Point::Integer(n) => [n as f64, 1.0],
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

use crate::sixpulse_price::Forecast;
thread_local! {
    static FORECAST: RefCell<Forecast> = RefCell::default();
    static PRICE_OUTPUT: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
}
// Forecast is a C-layout record containing only f64 scalars and arrays. Callers
// can copy its bytes to retain independent snapshots for simultaneously open charts.
#[no_mangle]
pub extern "C" fn six_forecast() -> *mut Forecast {
    FORECAST.with_borrow_mut(|f| f as *mut Forecast)
}
#[no_mangle]
pub extern "C" fn six_forecast_size() -> usize {
    std::mem::size_of::<Forecast>()
}
#[no_mangle]
pub extern "C" fn six_prepare() -> usize {
    let p = SIX_PARAMS.with_borrow(|p| p.map(|v| v as usize));
    if p.contains(&0) {
        return 0;
    }
    BARS.with_borrow(|bars| {
        let Some(forecast) = Forecast::new(bars, &p, true, SumMode::Plain) else {
            return 0;
        };
        let points = forecast.breakpoints();
        let len = points.len();
        PRICE_OUTPUT.replace(points);
        FORECAST.replace(forecast);
        len
    })
}
#[no_mangle]
pub extern "C" fn six_price_output() -> *const f64 {
    PRICE_OUTPUT.with_borrow(|v| v.as_ptr())
}
#[no_mangle]
pub extern "C" fn six_price(price: f64) -> *const f64 {
    let (votes, margins) = FORECAST.with_borrow(|f| f.evaluate(price, SumMode::Plain));
    PRICE_OUTPUT.with_borrow_mut(|v| {
        v.clear();
        v.extend(votes);
        v.extend(margins);
        v.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn six_grid(tick: f64) -> usize {
    let indices = FORECAST.with_borrow(|f| f.chart_indices(tick));
    let len = indices.len();
    PRICE_OUTPUT.replace(indices);
    len
}
thread_local! {
    static GRID:RefCell<Vec<[f64;3]>>=const {RefCell::new(Vec::new())};
    static TARGETS:RefCell<Vec<[f64;2]>>=const {RefCell::new(Vec::new())};
}
#[no_mangle]
pub extern "C" fn six_grid_prices(n: usize) -> *mut [f64; 3] {
    GRID.with_borrow_mut(|v| {
        v.resize(n, [0.0; 3]);
        v.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn six_targets(n: usize) -> *mut [f64; 2] {
    TARGETS.with_borrow_mut(|v| {
        v.resize(n, [0.0; 2]);
        v.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn six_levels() -> usize {
    let levels = FORECAST.with_borrow(|f| {
        GRID.with_borrow(|grid| TARGETS.with_borrow(|targets| f.chart_levels(grid, targets)))
    });
    PRICE_OUTPUT.with_borrow_mut(|out| {
        out.clear();
        for level in levels {
            out.extend_from_slice(&[
                level.price,
                level.red as u8 as f64,
                level.names.len() as f64,
                level.targets.len() as f64,
            ]);
            out.extend(level.names.into_iter().map(|v| v as f64));
            out.extend(level.targets.into_iter().map(|v| v as f64));
        }
        out.len()
    })
}
