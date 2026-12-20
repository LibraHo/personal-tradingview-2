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
    if let Some(up) = d["up"].as_bool() {
        return Some(branch_scene(d, lo, hi, close, past, up));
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

fn branch_scene(d: &Value, lo: f64, hi: f64, close: f64, mut past: Vec<f64>, up: bool) -> Value {
    let w = hi - lo;
    let edge = if up {hi} else {lo};
    let sign = if up {1.} else {-1.};
    let q = (close-edge)*sign;
    let inward = if up {close<lo} else {close>hi};
    let tail = d["tail"].as_array().into_iter().flatten().filter_map(Value::as_f64);
    past.extend(tail);
    past.push(close);
    let wick = [d["range"][0].as_f64().unwrap_or(close),d["range"][1].as_f64().unwrap_or(close)];
    let min = past.iter().chain(&wick).copied().fold(lo, f64::min);
    let max = past.iter().chain(&wick).copied().fold(hi, f64::max);
    let step = w.max((max-min)*0.25);
    // Project relative to the tested boundary and mirror for the downside.
    let mut moves = if inward {
        let test = -w+(q+w)*0.5;
        [[test,-0.65*w,-0.8*w,-0.06*w],[test,-0.65*w,-0.9*w,-0.64*w],
         [test,-w-0.12*step,-w-0.56*step,-w-0.85*step]]
    } else if q>0. {
        let far=q+0.36*step;
        [[far,0.13*step,0.48*step,far+0.3*step],[far,-0.33*w,-0.12*w,-0.32*w],
         [far,-0.33*w,-0.62*w,-0.94*w]]
    } else {
        let test=q*0.32;
        [[test,0.44*step,0.12*step,0.8*step],[test,0.44*step,-0.15*w,-0.34*w],
         [test,-0.56*w,-0.32*w,-0.83*w]]
    };
    if !up {moves.reverse();}
    for v in moves.iter_mut().flatten() {*v=edge+sign * *v;}
    let bottom=moves.iter().flatten().copied().fold(min,f64::min);
    let top=moves.iter().flatten().copied().fold(max,f64::max);
    let y=|p:f64| 14.+144.*(top-p)/(top-bottom);
    let mut history=String::new();
    for (i,p) in past.iter().enumerate(){
        history.push_str(&format!("{}{:.2} {:.2}",if i==0 {"M"} else {"L"}, 10.+182.*i as f64/(past.len()-1) as f64,y(*p)));
    }
    let mut last=0.;
    let routes:Vec<_>=moves.iter().enumerate().map(|(i,r)|{
        let mut path=format!("M192 {:.2}",y(close));
        for (j,v) in r.iter().enumerate(){path.push_str(&format!(" L{} {:.2}",246+59*j,y(*v)));}
        last=(y(r[3])+4.).clamp(last+20.,119.+20.*i as f64);
        json!({"path":path,"label":last,"dash":(["10 4","2 4","8 3 2 3"][i]),"end":y(r[3])})
    }).collect();
    json!({"top":y(hi),"height":y(lo)-y(hi),"history":history,"close":y(close),
           "wick":[y(wick[1]),y(wick[0])],"routes":routes,
           "choices":[chan_paths::branches(lo,hi,close,true),chan_paths::branches(lo,hi,close,false)]})
}
