//! SixPulse ticks stay at the quoted price. Only their labels may move.
//! One reusable numeric buffer spans both passes around Canvas text measurement.
use std::cell::RefCell;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Label {
    index: f64,
    y: f64,
    label_y: f64,
    text_width: f64,
    tick_start: f64,
    tick_end: f64,
    text_x: f64,
    anchor: f64,
}

thread_local! {
    static LABELS: RefCell<Vec<Label>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn six_label_rows(count: usize) -> *mut f64 {
    LABELS.with_borrow_mut(|rows| {
        rows.resize(count, Label::default());
        rows.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn six_label_layout(height: f64) -> usize {
    const GAP: f64 = 16.;
    LABELS.with_borrow_mut(|rows| {
        for (i, row) in rows.iter_mut().enumerate() {
            row.index = i as f64;
            row.label_y = row.y;
        }
        rows.retain(|row| row.y >= 8. && row.y <= height - 8.);
        // Equal screen coordinates keep the indicator's original level order.
        rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
        let count = rows.len();
        if count == 0 {
            return 0;
        }
        for i in 1..count {
            rows[i].label_y = rows[i].y.max(rows[i - 1].label_y + GAP);
        }
        let shift = rows.iter().fold(0., |sum, row| sum + row.label_y - row.y) / count as f64;
        for row in rows.iter_mut() {
            row.label_y -= shift;
        }
        let overflow = (rows[count - 1].label_y - (height - 10.)).max(0.);
        for row in rows.iter_mut() {
            row.label_y -= overflow;
        }
        for i in (1..count).rev() {
            rows[i - 1].label_y = rows[i - 1].label_y.min(rows[i].label_y - GAP);
        }
        let underflow = (10. - rows[0].label_y).max(0.);
        for row in rows {
            row.label_y += underflow;
        }
        count
    })
}

#[no_mangle]
pub extern "C" fn six_label_offsets(x: f64, width: f64, bar_spacing: f64) {
    let clearance = (bar_spacing / 2.).ceil() + 3.;
    let offset = clearance + 16.;
    LABELS.with_borrow_mut(|rows| {
        for row in rows {
            let right = width - x >= offset + row.text_width + 4. || width - x >= x;
            let direction = if right { 1. } else { -1. };
            row.tick_start = x + direction * clearance;
            row.tick_end = row.tick_start + direction * 12.;
            row.text_x = if right {
                x + offset
            } else {
                x - offset - row.text_width
            };
            row.anchor = if right {
                row.text_x - 3.
            } else {
                row.text_x + row.text_width + 3.
            };
        }
    });
}
