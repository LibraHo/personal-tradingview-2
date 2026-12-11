//! Text at the crosshair wins collisions. At other timestamps, newer labels
//! get priority; labels on the same bar are stacked vertically by the chart.
use std::cell::RefCell;

#[derive(Default, Clone, Copy)]
#[repr(C)]
struct Label {
    x: f64,
    half: f64,
    group: f64,
}

#[derive(Default)]
struct Labels {
    input: Vec<Label>,
    selected: Vec<u8>,
}
impl Labels {
    fn choose(&mut self, width: f64, focus: f64) {
        self.selected.clear();
        self.selected.resize(self.input.len(), 0);
        let visible = |x: f64| (0.0..=width).contains(&x);
        let (mut focus_left, mut focus_right) = (f64::INFINITY, f64::NEG_INFINITY);
        for (i, label) in self.input.iter().enumerate() {
            if visible(label.x) && label.group == focus {
                self.selected[i] = 1;
                focus_left = focus_left.min(label.x - label.half);
                focus_right = focus_right.max(label.x + label.half);
            }
        }
        let mut next = f64::INFINITY;
        let mut group = f64::NAN;
        let mut limit = f64::INFINITY;
        for (i, label) in self.input.iter().enumerate().rev() {
            if !visible(label.x) || label.group == focus {
                continue;
            }
            if group != label.group {
                group = label.group;
                limit = next;
            }
            let (left, right) = (label.x - label.half, label.x + label.half);
            if right <= limit && !(right > focus_left && left < focus_right) {
                self.selected[i] = 1;
                next = next.min(left);
            }
        }
    }
}

thread_local! { static LABELS: RefCell<Labels> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn signal_labels(count: usize) -> *mut f64 {
    LABELS.with_borrow_mut(|s| {
        s.input.resize(count, Label::default());
        s.input.as_mut_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn select_signal_labels(width: f64, focus: f64) -> *const u8 {
    LABELS.with_borrow_mut(|s| {
        s.choose(width, focus);
        s.selected.as_ptr()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_stacked_labels_and_reserves_hover_text() {
        let mut s = Labels::default();
        for (group, x, half) in [
            (0., -1., 40.),
            (1., 10., 5.),
            (2., 21., 9.),
            (2., 21., 3.),
            (3., 30., 5.),
        ] {
            s.input.push(Label { x, half, group });
        }
        s.choose(100., -1.);
        assert_eq!(s.selected, [0, 1, 0, 1, 1]);
        s.choose(100., 2.);
        assert_eq!(s.selected, [0, 0, 1, 1, 0]);
    }
}
