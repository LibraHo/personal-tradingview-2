//! Choose the closest screen coordinate, resolving ties by the stable V1
//! series order (then open, high, low, close within an OHLC series).
use std::cell::RefCell;

thread_local! { static CANDIDATES: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn magnet_positions(len: usize) -> *mut f64 {
    CANDIDATES.with_borrow_mut(|values| {
        values.resize(len, 0.0);
        values.as_mut_ptr()
    })
}

fn closest(y: f64, values: &[f64]) -> f64 {
    let Some((&first, rest)) = values.split_first() else {
        return f64::NAN;
    };
    let mut best = first;
    let mut distance = (y - first).abs();
    for &value in rest {
        let next = (y - value).abs();
        if next < distance {
            distance = next;
            best = value;
        }
    }
    best
}

#[no_mangle]
pub extern "C" fn magnet_nearest(y: f64) -> f64 {
    CANDIDATES.with_borrow(|values| closest(y, values))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_across_ties() {
        assert_eq!(closest(3.0, &[12.0, 4.0, 2.0]), 4.0);
        assert!(closest(0.0, &[]).is_nan());
    }
}
