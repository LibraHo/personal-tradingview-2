//! One small state machine per pointer capture. DOM ownership stays in the host.
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap};

#[derive(Default)]
struct Drag {
    pointer: i32,
    x: f64,
    y: f64,
    moved: bool,
    px: f64,
    py: f64,
}
thread_local! {
    static DRAGS:RefCell<HashMap<u32,Drag>>=RefCell::new(HashMap::new());
}

#[no_mangle]
pub extern "C" fn drag_begin(pointer: i32, x: f64, y: f64) -> u32 {
    DRAGS.with(|pool| {
        let mut pool = pool.borrow_mut();
        let id = (1..).find(|id| !pool.contains_key(id)).unwrap();
        pool.insert(
            id,
            Drag {
                pointer,
                x,
                y,
                ..Drag::default()
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn inside_chart(x: f64, y: f64, w: f64, h: f64) -> bool {
    x >= 0. && y >= 0. && x < w && y < h
}
#[no_mangle]
pub extern "C" fn drawing_tap(dx: f64, dy: f64) -> bool {
    dx * dx + dy * dy <= 25.
}
#[no_mangle]
pub extern "C" fn drag_move(id: u32, pointer: i32, x: f64, y: f64, w: f64, h: f64) -> bool {
    DRAGS.with(|pool| {
        let mut pool = pool.borrow_mut();
        let Some(d) = pool.get_mut(&id) else {
            return false;
        };
        if d.pointer != pointer || w < 1. || h < 1. || ![x, y, w, h].iter().all(|v| v.is_finite()) {
            return false;
        }
        d.moved |= (d.x - x).powi(2) + (d.y - y).powi(2) > 4.;
        d.px = x.clamp(0., w - 1.);
        d.py = y.clamp(0., h - 1.);
        true
    })
}
#[no_mangle]
pub extern "C" fn drag_coord(id: u32, y: bool) -> f64 {
    DRAGS.with(|pool| {
        pool.borrow()
            .get(&id)
            .map(|d| if y { d.py } else { d.px })
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn drag_end(id: u32, commit: bool, t: f64, p: f64, nt: f64, np: f64) -> bool {
    DRAGS.with(|pool| {
        pool.borrow_mut().remove(&id).is_some_and(|d| {
            commit && d.moved && nt.is_finite() && np.is_finite() && (nt != t || np != p)
        })
    })
}

#[path = "../../scan/src/chan_paths.rs"]
mod chan_paths;

pub fn scenarios(d: &Value) -> Option<Value> {
    let lo = d["low"].as_f64()?;
    let hi = d["high"].as_f64()?;
    let close = d["close"].as_f64()?;
    let w = hi - lo;
    let mid = (lo + hi) / 2.;
    if w <= 0. || d["stale"] == true {
        return None;
    }
    let mut past = d["prices"]
        .as_array()?
        .iter()
        .map(|n| n.as_f64())
        .collect::<Option<Vec<_>>>()?;
    if past.is_empty() {
        return None;
    }
    let (lower, upper) = chan_paths::thresholds(lo, hi, close, &past);
    let conditions = chan_paths::conditions(lo, hi, close, &past);
    past.push(close);
    // Keep schematic turns visible when the center is narrow relative to the move.
    let span = past.iter().copied().fold(hi, f64::max) - past.iter().copied().fold(lo, f64::min);
    let step = w.max(span * 0.22);
    let routes = [
        [upper + step * 0.38, upper + step * 0.08, upper + step * 0.75],
        [mid - w * 0.25, mid + w * 0.28, mid],
        [lower - step * 0.38, lower - step * 0.08, lower - step * 0.75],
    ];
    let mut min = lo;
    let mut max = hi;
    for &v in past.iter().chain(routes.iter().flatten()) {
        min = min.min(v);
        max = max.max(v)
    }
    let y = |v: f64| 18. + 134. * (max - v) / (max - min);
    let mut history = String::new();
    for (i, v) in past.iter().enumerate() {
        history.push_str(&format!(
            "{}{:.2} {:.2}",
            if i == 0 { "M" } else { "L" },
            12. + 212. * i as f64 / (past.len() - 1) as f64,
            y(*v)
        ));
    }
    let mut last = 0.;
    let paths: Vec<_> = routes
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut path = format!("M224 {:.2}", y(close));
            for (j, v) in r.iter().enumerate() {
                path.push_str(&format!(" L{} {:.2}", 292 + 70 * j, y(*v)))
            }
            last = (y(r[2]) + 4.).clamp(last + 19., 110. + i as f64 * 22.);
            json!({"path":path,"label":last,"dash":(["10 4","2 4","8 3 2 3"][i])})
        })
        .collect();
    Some(
        json!({"top":y(hi),"height":y(lo)-y(hi),"history":history,"close":y(close),"routes":paths,"conditions":conditions}),
    )
}
