//! Pane membership edits, selection of target scales, and teardown rules.
#[no_mangle]
pub extern "C" fn pane_edit(op: u8, count: usize, from: f64, to: f64) -> i32 {
    if op == 0 && count == 1 {
        return 0;
    }
    let valid = |n: f64| n >= 0. && n < (count as f64);
    if !valid(from) || (op != 0 && !valid(to)) {
        return -1;
    }
    match op {
        0 => 1,
        1 => 2,
        2 if from == to => 0,
        2 => 3,
        _ => -1,
    }
}
#[no_mangle]
pub extern "C" fn pane_target(index: f64, count: usize) -> f64 {
    if index.is_nan() || index < 0. {
        -1.
    } else {
        index.min(count as f64)
    }
}
#[no_mangle]
pub extern "C" fn pane_prune(preserve: bool, source_count: usize, count: usize) -> bool {
    !preserve && source_count == 0 && count > 1
}
#[no_mangle]
pub extern "C" fn pane_default_scale(left: bool, right: bool) -> i32 {
    match (left, right) {
        (true, false) => 0,
        (false, true) => 1,
        _ => -1,
    }
}

/// Actions refer to host objects held only for this call. Every callback can re-enter the model.
#[repr(u8)]
#[derive(Clone, Copy)]
enum Action {
    Done = 0,
    Target = 1,
    Attach = 2,
    Insert = 3,
    ClearVisible = 4,
    Full = 5,
    Light = 6,
    Find = 7,
    Erase = 8,
    Detach = 9,
    Destroy = 10,
    Reindex = 11,
    Prune = 12,
    MoveCheck = 13,
    Empty = 14,
    DetachScale = 15,
    AttachScale = 16,
}
#[no_mangle]
pub extern "C" fn pane_series_next(operation: u8, previous: u8, answer: bool) -> u8 {
    use Action::*;
    let next = match (operation, previous) {
        (0, 0) => Target,
        (0, 1) => Attach,
        (0, 2) => Insert,
        (0, 3) => ClearVisible,
        (0, 4) if answer => Full,
        (0, 4) => Light,
        (1, 0) => Find,
        (1, 7) => Erase,
        (1, 8) => Detach,
        (1, 9) => Destroy,
        (1, 10) => ClearVisible,
        (1, 4) => Reindex,
        (1, 11) => Prune,
        (2, 0) => MoveCheck,
        (2, 13) if !answer => Find,
        (2, 7) => Detach,
        (2, 9) => Target,
        (2, 1) => Attach,
        (2, 2) => Empty,
        (2, 14) if answer => Prune,
        (2, 14) => Full,
        (2, 12) if !answer => Full,
        (3, 0) => Find,
        (3, 7) => DetachScale,
        (3, 15) => AttachScale,
        _ => Done,
    };
    next as u8
}
