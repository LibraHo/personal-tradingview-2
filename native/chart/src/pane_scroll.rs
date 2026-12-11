//! Pane drag admission and the weighted four-sample inertia used at pointer release.
use std::cell::RefCell;

#[no_mangle]
pub extern "C" fn pane_scroll_enabled(
    touch: bool,
    mouse: bool,
    horizontal: bool,
    vertical: bool,
) -> bool {
    if touch {
        horizontal || vertical
    } else {
        mouse
    }
}

// 0 ignore, 1 remember first pointer, 2 start & move, 3 start with inertia & move, 4 continue.
#[no_mangle]
pub extern "C" fn pane_scroll_move(
    stage: u32,
    blocked: bool,
    origin_x: f64,
    origin_y: f64,
    x: f64,
    y: f64,
    inertia: bool,
) -> u32 {
    match stage {
        0 if !blocked => 1,
        1 if origin_x != x || origin_y != y => {
            if inertia {
                3
            } else {
                2
            }
        }
        2 => 4,
        _ => 0,
    }
}

// The host saves this small record per animation, so removed panes and cancelled
// animations release their state through normal browser object lifetimes.
thread_local! {static SAMPLES:RefCell<[f64;10]>=const{RefCell::new([0.;10])};}

#[no_mangle]
pub extern "C" fn kinetic_samples() -> *mut f64 {
    SAMPLES.with_borrow_mut(|s| s.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn kinetic_add(spacing: f64, position: f64, time: f64) {
    SAMPLES.with_borrow_mut(|s| {
        if s[0] > 0. {
            if s[1] == time {
                s[2] = position;
                return;
            }
            if (s[2] - position).abs() < 15. / spacing {
                return;
            }
        }
        s.copy_within(1..7, 3);
        s[0] = (s[0] + 1.).min(4.);
        s[1] = time;
        s[2] = position;
    });
}

fn sign(value: f64) -> f64 {
    if value == 0. || value.is_nan() {
        value
    } else {
        value.signum()
    }
}

#[no_mangle]
pub extern "C" fn kinetic_release(spacing: f64, time: f64) -> bool {
    SAMPLES.with_borrow_mut(|s| {
        let n = s[0] as usize;
        if n < 2 || time - s[1] > 50. {
            return false;
        }
        let mut segments = [(0., 0.); 3];
        let mut count = 0;
        let mut total = 0.;
        for i in 0..(n - 1).min(3) {
            let offset = 1 + 2 * i;
            let distance = s[offset + 1] - s[offset + 3];
            let speed = distance / (s[offset] - s[offset + 2]);
            let limited = sign(speed) * speed.abs().min(7. / spacing);
            if i > 0 && sign(limited) != sign(segments[0].1) {
                break;
            }
            total += distance;
            segments[i] = (distance, limited);
            count += 1;
        }
        let speed = segments[..count]
            .iter()
            .fold(0., |sum, (distance, speed)| sum + distance / total * speed);
        if speed.abs() < 0.2 / spacing {
            return false;
        }
        s[9] = speed;
        true
    })
}

#[no_mangle]
pub extern "C" fn kinetic_position(start: f64, speed: f64, decay: f64, log: f64) -> f64 {
    start + speed * (decay - 1.) / log
}
#[no_mangle]
pub extern "C" fn kinetic_finished(time: f64, start: f64, duration: f64) -> bool {
    let elapsed = time - start;
    !elapsed.is_nan() && elapsed.min(duration) == duration
}
