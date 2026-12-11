//! Series marker sizing, stacking, painting geometry and pointer targets.
//! Geometry follows the Lightweight Charts 5.2.1 marker presentation.
use std::cell::RefCell;

fn odd(x: f64) -> f64 {
    let n = x.ceil();
    if n % 2. == 0. {
        n - 1.
    } else {
        n
    }
}

fn height(spacing: f64) -> f64 {
    odd(spacing.clamp(12., 30.)) - 1.
}
fn margin(spacing: f64) -> f64 {
    odd(spacing.clamp(12., 30.) * 0.1).max(3.)
}

#[no_mangle]
pub extern "C" fn marker_margin(spacing: f64, side: bool, middle: bool) -> f64 {
    let full = height(spacing) * 1.5 + margin(spacing) * 2.;
    if side {
        full
    } else if middle {
        (full / 2.).ceil()
    } else {
        0.
    }
}

// 0 middle, 1 above, 2 below, 3 price-middle, 4 price-top, 5 price-bottom.
#[no_mangle]
pub extern "C" fn marker_price(
    position: u32,
    inverted: bool,
    close: f64,
    high: f64,
    low: f64,
    price: f64,
) -> f64 {
    match position {
        3..=5 => price,
        1 => {
            if inverted {
                low
            } else {
                high
            }
        }
        2 => {
            if inverted {
                high
            } else {
                low
            }
        }
        _ => close,
    }
}

#[derive(Default)]
struct Layer {
    times: Vec<f64>,
    frame: Vec<[f64; 7]>,
}

thread_local! {
    static LAYERS: RefCell<Vec<Option<Layer>>> = RefCell::default();
    static GLYPH: RefCell<[f64;14]> = const { RefCell::new([0.;14]) };
}

#[no_mangle]
pub extern "C" fn marker_create() -> usize {
    LAYERS.with_borrow_mut(|layers| {
        if let Some(i) = layers.iter().position(Option::is_none) {
            layers[i] = Some(Layer::default());
            i
        } else {
            layers.push(Some(Layer::default()));
            layers.len() - 1
        }
    })
}
#[no_mangle]
pub extern "C" fn marker_release(id: usize) {
    LAYERS.with_borrow_mut(|layers| {
        if let Some(slot) = layers.get_mut(id) {
            *slot = None;
        }
    })
}

#[no_mangle]
pub extern "C" fn marker_rows(id: usize, count: usize) -> *mut f64 {
    LAYERS.with_borrow_mut(|layers| {
        let buf = &mut layers[id].as_mut().unwrap().frame;
        buf.resize(count, [0.; 7]);
        buf.as_mut_ptr().cast()
    })
}

// Input: logical time, x, priceY, position, scale, measured text width (-1 if absent).
// Output: x, y, size, text left, text center, text width and font height.
#[no_mangle]
pub extern "C" fn marker_layout(id: usize, spacing: f64, font: f64) {
    LAYERS.with_borrow_mut(|layers| {
        let buf = &mut layers[id].as_mut().unwrap().frame;
        let margin = margin(spacing);
        let mut group = f64::NAN;
        let mut offsets = [margin; 2];
        for row in buf.iter_mut() {
            let [time, x, anchor, pos, mult, width, _] = *row;
            if time != group {
                offsets = [margin; 2];
                group = time;
            }
            if anchor.is_nan() {
                *row = [x, 0., 0., x - width / 2., 0., width, font];
                continue;
            }
            let position = pos as u32;
            let size = height(spacing) * mult.max(0.);
            let half = size / 2.;
            let text = width >= 0.;
            let (y, label) = match position {
                1 | 2 | 4 | 5 => {
                    let below = matches!(position, 2 | 5);
                    let side = usize::from(below);
                    let sign = if below { 1. } else { -1. };
                    let offset = if position <= 2 { offsets[side] } else { 0. };
                    let y = anchor + sign * half + sign * offset;
                    if text {
                        offsets[side] += font * 1.2;
                    }
                    if position <= 2 {
                        offsets[side] += size + margin;
                    }
                    let label = if below {
                        y + half + margin + font * 0.6
                    } else {
                        y - half - font * 0.6
                    };
                    (y, label)
                }
                _ => (anchor, anchor + half + margin + font * 0.6),
            };
            *row = [x, y, size, x - width / 2., label, width, font];
        }
    })
}

fn shape_size(shape: u32, size: f64) -> f64 {
    let coeff = match shape {
        2 => 0.8,
        3 => 0.7,
        _ => 1.,
    };
    odd(size.max(12.) * coeff)
}

// Arrow up/down (0/1) return seven vertices, circle (2) returns x/y/r,
// square (3) returns left/top/width/height.
#[no_mangle]
pub extern "C" fn marker_glyph(
    shape: u32,
    x: f64,
    y: f64,
    size: f64,
    rx: f64,
    ry: f64,
) -> *const f64 {
    let x = ((x * rx) + 0.5).floor() + (rx.floor().max(1.) % 2.) / 2.;
    let y = y * ry;
    let side = shape_size(shape, size);
    let half = (side - 1.) / 2. * rx;
    GLYPH.with_borrow_mut(|g| {
        match shape {
            2 => g[..3].copy_from_slice(&[x, y, half]),
            3 => g[..4].copy_from_slice(&[x - half, y - half, side * rx, side * rx]),
            _ => {
                let base = (odd(size / 2.) - 1.) / 2. * rx;
                let dir = if shape == 0 { 1. } else { -1. };
                *g = [
                    x - half,
                    y,
                    x,
                    y - dir * half,
                    x + half,
                    y,
                    x + base,
                    y,
                    x + base,
                    y + dir * half,
                    x - base,
                    y + dir * half,
                    x - base,
                    y,
                ];
            }
        }
        g.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn marker_hit(
    shape: u32,
    cx: f64,
    cy: f64,
    size: f64,
    left: f64,
    label_y: f64,
    width: f64,
    font: f64,
    x: f64,
    y: f64,
) -> bool {
    if width >= 0.
        && (left..=left + width).contains(&x)
        && (label_y - font / 2. ..=label_y + font / 2.).contains(&y)
    {
        return true;
    }
    if size == 0. {
        return false;
    }
    let side = shape_size(shape, size);
    let h = (side - 1.) / 2.;
    let dx = x - cx;
    let dy = y - cy;
    match shape {
        2 => (dx * dx + dy * dy).sqrt() <= 2. + side / 2.,
        3 => (-h..=side - h).contains(&dx) && (-h..=side - h).contains(&dy),
        _ => {
            // The reference hit target uses the opposite arrow orientation.
            let up = shape == 1;
            let shaft = (odd(size / 2.) - 1.) / 2. + 2.;
            let (top, bottom) = if up { (-2., h + 2.) } else { (-h - 2., 2.) };
            if dx.abs() <= shaft && (top..=bottom).contains(&dy) {
                return true;
            }
            let (top, bottom) = if up { (-h - 3., 0.) } else { (0., h + 3.) };
            dx.abs() <= h + 3. && (top..=bottom).contains(&dy) && dy.abs() + 3. >= dx.abs() / 2.
        }
    }
}

#[no_mangle]
pub extern "C" fn marker_times(id: usize, count: usize) -> *mut f64 {
    LAYERS.with_borrow_mut(|layers| {
        let times = &mut layers[id].as_mut().unwrap().times;
        times.resize(count, 0.);
        times.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn marker_visible(id: usize, edge: f64, first: bool) -> usize {
    LAYERS.with_borrow(|layers| {
        let times = &layers[id].as_ref().unwrap().times;
        if first {
            let start = times.partition_point(|&t| t < edge.floor());
            if start > 0 && start < times.len() {
                start - 1
            } else {
                start
            }
        } else {
            let end = times.partition_point(|&t| t <= edge.ceil());
            if end > 0 && end < times.len() {
                end + 1
            } else {
                end
            }
        }
    })
}
