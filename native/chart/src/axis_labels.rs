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
