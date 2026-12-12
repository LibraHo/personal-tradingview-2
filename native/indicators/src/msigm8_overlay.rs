//! Project MACD breakout rows into the main pane in bar order, sell before buy.
//! Keep the numeric buffers between redraws. Presence bits distinguish gaps
//! from valid zero prices and preserve the original floating point values.
use std::cell::RefCell;

#[derive(Default)]
struct Buffers {
    // Timestamp, then [signal, start index, level, marker price, presence] per side.
    rows: Vec<[f64; 11]>,
    // [kind, side, pivot timestamp or marker index, signal timestamp, price].
    shapes: Vec<[f64; 5]>,
}
thread_local! { static DATA: RefCell<Buffers> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn msigm8_overlay_rows(count: usize) -> *mut f64 {
    DATA.with_borrow_mut(|buffer| {
        buffer.rows.resize(count, [0.; 11]);
        buffer.rows.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn msigm8_project(sell_arrows: bool, buy_arrows: bool) -> *const f64 {
    DATA.with_borrow_mut(|buffer| {
        let Buffers { rows, shapes } = buffer;
        shapes.clear();
        let arrows = [sell_arrows, buy_arrows];
        for (index, row) in rows.iter().enumerate() {
            for (side, fields) in row[1..].chunks_exact(5).enumerate() {
                if fields[0] != 1. {
                    continue;
                }
                let start = fields[1];
                let present = fields[4] as u8;
                if present & 1 != 0 && start >= 0. && start < index as f64 && start.fract() == 0. {
                    shapes.push([0., side as f64, rows[start as usize][0], row[0], fields[2]]);
                }
                // A missing or invalid pivot only suppresses the line.
                if arrows[side] && present & 2 != 0 {
                    shapes.push([1., side as f64, index as f64, row[0], fields[3]]);
                }
            }
        }
        shapes.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn msigm8_shape_count() -> usize {
    DATA.with_borrow(|buffer| buffer.shapes.len())
}
