//! Position price labels relative to the center source and the visible pane.
//! Adapted from Lightweight Charts v5.2.1, Copyright TradingView, Apache-2.0.
use std::cell::RefCell;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Label {
    coordinate: f64,
    height: f64,
    first_height: f64,
    render: f64,
}

fn separate(labels: &mut [Label], order: &[usize], direction: f64, height: f64) {
    let Some(&first) = order.first() else {
        return;
    };
    let lead = labels[first];
    let mut room = if direction > 0.0 {
        height / 2.0 - (lead.render - lead.first_height / 2.0)
    } else {
        lead.render - lead.first_height / 2.0 - height / 2.0
    }
    .max(0.0);
    let mut group = 0;
    for i in 1..order.len() {
        let previous = labels[order[i - 1]];
        let index = order[i];
        let limit = previous.render - previous.height * direction;
        if direction * (labels[index].render - limit) > 0.0 {
            labels[index].render = limit;
            let edge = limit - direction * previous.height / 2.0;
            if room > 0.0 && (direction > 0.0 && edge < 0.0 || direction < 0.0 && edge > height) {
                let desired = if direction > 0.0 {
                    -1.0 - edge
                } else {
                    edge - height
                };
                let shift = desired.min(room);
                for &j in &order[group..] {
                    labels[j].render += direction * shift;
                }
                room -= shift;
            }
        } else {
            group = i;
            room = direction * (limit - labels[index].render);
        }
    }
}

fn layout(labels: &mut [Label], center: f64, height: f64) {
    let mut top: Vec<_> = (0..labels.len())
        .filter(|&i| labels[i].coordinate <= center)
        .collect();
    let mut bottom: Vec<_> = (0..labels.len())
        .filter(|&i| labels[i].coordinate > center)
        .collect();
    top.sort_by(|&a, &b| {
        labels[b]
            .coordinate
            .partial_cmp(&labels[a].coordinate)
            .unwrap()
    });
    if !top.is_empty() && !bottom.is_empty() {
        bottom.push(top[0]);
    }
    bottom.sort_by(|&a, &b| {
        labels[a]
            .coordinate
            .partial_cmp(&labels[b].coordinate)
            .unwrap()
    });
    for label in &mut *labels {
        let half = (label.height / 2.0).floor();
        if label.coordinate > -half && label.coordinate < half {
            label.render = half;
        }
        if label.coordinate > height - half && label.coordinate < height + half {
            label.render = height - half;
        }
    }
    separate(labels, &top, 1.0, height);
    separate(labels, &bottom, -1.0, height);
}

thread_local! { static LABELS: RefCell<Vec<Label>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn axis_labels(count: usize) -> *mut f64 {
    LABELS.with_borrow_mut(|labels| {
        labels.resize(count, Label::default());
        labels.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn align_price_labels(center: f64, height: f64) {
    LABELS.with_borrow_mut(|labels| layout(labels, center, height));
}

// The extreme cursor prices may require an extra digit even when no tick
// currently shows it. Probe the formatted range in either axis direction.
#[no_mangle]
pub extern "C" fn axis_cursor_probe(top: f64, bottom: f64, upper: bool) -> f64 {
    if top.is_nan() || bottom.is_nan() {
        return f64::NAN;
    }
    const FRACTION: f64 = 0.11111111111111;
    if upper {
        top.max(bottom).ceil() - FRACTION
    } else {
        top.min(bottom).floor() + FRACTION
    }
}

#[no_mangle]
pub extern "C" fn axis_cursor_width(mode: u32, line: bool, label: bool) -> bool {
    mode != 2 && line && label
}

#[no_mangle]
pub extern "C" fn axis_width_buffer(count: usize) -> *mut f64 {
    WIDTHS.with_borrow_mut(|v| {
        v.resize(count, 0.);
        v.as_mut_ptr()
    })
}

thread_local! { static WIDTHS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) }; }

#[no_mangle]
pub extern "C" fn price_axis_width(border: f64, tick: f64, inner: f64, outer: f64) -> f64 {
    WIDTHS.with_borrow(|v| {
        let measured = v.iter().copied().fold(0.0_f64, f64::max);
        let text = if measured > 0. { measured } else { 34. };
        let width = (border + tick + inner + outer + 5. + text).ceil();
        width + width % 2.
    })
}

#[no_mangle]
pub extern "C" fn time_axis_height(
    border: f64,
    tick: f64,
    font: f64,
    top: f64,
    bottom: f64,
    offset: f64,
) -> f64 {
    (border + tick + font + top + bottom + offset).ceil()
}

// Eligible labels must be reset even when collision avoidance is disabled.
// Fixed labels, including a selected drawing, stay under the owner's control.
#[no_mangle]
pub extern "C" fn axis_label_action(visible: bool, fixed: bool, first: bool, center: bool) -> u32 {
    u32::from(visible && !fixed) | (u32::from(first && center) << 1)
}
