//! Candle geometry is independent of the browser. The host paints CSS-pixel
//! rectangles and formats exchange timestamps using the user's locale.
#[derive(Clone, Copy)]
struct Candle {
    time: f64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

#[derive(Default)]
struct Chart {
    bars: Vec<Candle>,
    first: f64,
    count: f64,
    price_scale: f64,
}

const AXIS: f64 = 65.0;
const FOOT: f64 = 24.0;

impl Chart {
    fn fit(&mut self) {
        self.first = 0.0;
        self.count = self.bars.len().max(1) as f64;
        self.price_scale = 1.0;
    }

    fn clamp_first(&mut self) {
        self.first = self
            .first
            .clamp(0.0, (self.bars.len() as f64 - self.count).max(0.0));
    }

    fn zoom(&mut self, fraction: f64, factor: f64) {
        let total = self.bars.len().max(1) as f64;
        let next = (self.count * factor).clamp(total.min(2.0), total);
        self.first += (self.count - next) * fraction.clamp(0.0, 1.0);
        self.count = next;
        self.clamp_first();
    }

    fn pan(&mut self, fraction: f64) {
        self.first -= fraction * self.count;
        self.clamp_first();
    }

    fn draw(
        &self,
        width: f64,
        height: f64,
        cursor: (f64, f64),
        mut rect: impl FnMut(u32, f64, f64, f64, f64),
        mut label: impl FnMut(u32, f64, f64, f64),
    ) {
        let w = width - AXIS;
        let h = height - FOOT;
        if self.bars.is_empty() || w < 1.0 || h < 1.0 || self.count < 1.0 {
            return;
        }
        let from = self.first.floor() as usize;
        let to = ((self.first + self.count).ceil() as usize).min(self.bars.len());
        let visible = &self.bars[from..to];
        let low = visible.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
        let high = visible
            .iter()
            .map(|b| b.high)
            .fold(f64::NEG_INFINITY, f64::max);
        let mid = low + (high - low) * 0.5;
        let span = (high - low).max(mid.abs() * 0.001).max(0.000001) * 1.25 * self.price_scale;
        let top = mid + span / 2.0;
        let y = |price: f64| (top - price) / span * h;
        let spacing = w / self.count;
        let x = |i: usize| (i as f64 + 0.5 - self.first) * spacing;
        for i in 1..=4 {
            let at = h * i as f64 / 5.0;
            rect(0, 0.0, at, w, 1.0);
            label(0, w + 4.0, at, top - span * at / h);
        }
        let tick = (75.0 / spacing).ceil().max(1.0) as usize;
        let body = (spacing * 0.8).floor().max(1.0);
        for (offset, bar) in visible.iter().enumerate() {
            let i = from + offset;
            let cx = x(i);
            if i % tick == 0 && cx >= 0.0 && cx < w {
                rect(0, cx, 0.0, 1.0, h);
                label(1, cx, h + FOOT / 2.0, bar.time);
            }
            let color = if bar.close >= bar.open { 1 } else { 2 };
            rect(
                color,
                cx.floor(),
                y(bar.high),
                1.0,
                (y(bar.low) - y(bar.high)).max(1.0),
            );
            let (a, b) = (y(bar.open), y(bar.close));
            rect(
                color,
                (cx - body / 2.0).round(),
                a.min(b),
                body,
                (a - b).abs().max(1.0),
            );
        }
        let last = self.bars.last().unwrap().close;
        if (0.0..h).contains(&y(last)) {
            label(4, w + 4.0, y(last), last);
        }
        let (mx, my) = cursor;
        if (0.0..w).contains(&mx) && (0.0..h).contains(&my) {
            let i = ((self.first + mx / spacing).floor() as usize).min(to - 1);
            let at = x(i);
            rect(3, at, 0.0, 1.0, h);
            rect(3, 0.0, my, w, 1.0);
            label(2, at, h + FOOT / 2.0, self.bars[i].time);
            label(3, w + 4.0, my, top - span * my / h);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use std::cell::RefCell;

    thread_local! { static STATE: RefCell<Chart> = RefCell::new(Chart::default()); }
    #[link(wasm_import_module = "canvas")]
    extern "C" {
        fn rect(kind: u32, x: f64, y: f64, w: f64, h: f64);
        fn label(kind: u32, x: f64, y: f64, value: f64);
    }
    #[no_mangle]
    pub extern "C" fn append(time: f64, open: f64, high: f64, low: f64, close: f64) {
        STATE.with_borrow_mut(|s| {
            s.bars.push(Candle {
                time,
                open,
                high,
                low,
                close,
            })
        });
    }
    #[no_mangle]
    pub extern "C" fn fit() {
        STATE.with_borrow_mut(Chart::fit);
    }
    #[no_mangle]
    pub extern "C" fn navigate(width: f64, x: f64, dx: f64, factor: f64) {
        let w = (width - AXIS).max(1.0);
        STATE.with_borrow_mut(|s| {
            s.zoom(x / w, factor);
            s.pan(dx / w);
        });
    }
    #[no_mangle]
    pub extern "C" fn scale_price(factor: f64) {
        STATE.with_borrow_mut(|s| s.price_scale = (s.price_scale * factor).clamp(0.1, 100.0));
    }
    #[no_mangle]
    pub extern "C" fn draw(w: f64, h: f64, x: f64, y: f64) {
        STATE.with_borrow(|s| {
            s.draw(
                w,
                h,
                (x, y),
                |k, x, y, w, h| unsafe { rect(k, x, y, w, h) },
                |k, x, y, v| unsafe { label(k, x, y, v) },
            )
        });
    }
}

mod projected;

mod autoscale;
mod time_merge;
mod timeline;
mod viewport;

#[cfg(target_arch = "wasm32")]
mod session;

mod extremes;
mod opening;

mod drawing;
mod trend_paint;

#[cfg(target_arch = "wasm32")]
mod histogram;

mod line;
mod listeners;

mod markers;
mod signal_labels;

mod links;

mod cursor;
mod magnet;
mod pane_lines;
mod price_axis_paint;
mod price_ticks;
mod time_calendar;
mod text_metrics;
mod price_format;
mod time_label_cache;
mod time_ticks;

mod axis_labels;

mod frame;
mod pane_layout;
mod pane_scroll;
mod pane_tracking;
mod pane_widgets;
mod screenshot;

mod hover;
mod pane_model;
mod pane_sources;
mod series;
mod series_styles;
mod time_window;
