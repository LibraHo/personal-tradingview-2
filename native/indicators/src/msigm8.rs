//! MACD breakout signals. Each side keeps its most recent pivot, expansion and trigger.
use crate::{
    extra::{Bar, Line, Point},
    Ema, EmaFormula,
};

pub const OSCILLATOR: [&str; 3] = ["DIF", "DEA", "MACDH"];
pub const SIGNALS: [&str; 14] = [
    "SELL_TURN",
    "BUY_TURN",
    "SELL_LEVEL",
    "BUY_LEVEL",
    "SELL_AGE",
    "BUY_AGE",
    "SELL_SIGNAL",
    "BUY_SIGNAL",
    "SELL_START",
    "BUY_START",
    "SELL_MARKER",
    "BUY_MARKER",
    "BUY",
    "SELL",
];

#[derive(Default)]
struct Pivot {
    turn: Option<usize>,
    level: Option<f64>,
    peak: Option<f64>,
    expanded: Option<usize>,
    triggered: Option<usize>,
}

pub fn signals(
    bars: &[Bar],
    histogram: &[f64],
    valid_bars: usize,
    buffer_rate: f64,
) -> Option<Vec<Line>> {
    if bars.len() != histogram.len() || bars.len() > i32::MAX as usize {
        return None;
    }
    let mut lines = SIGNALS.map(|name| Line(name, Vec::with_capacity(bars.len())));
    let mut states = [Pivot::default(), Pivot::default()];
    for (i, bar) in bars.iter().enumerate() {
        for (side, state) in states.iter_mut().enumerate() {
            let sell = side == 0;
            let greater = |a: f64, b: f64| if sell { a > b } else { a < b };
            let turn = i >= 2
                && greater(histogram[i - 1], histogram[i - 2])
                && greater(histogram[i - 1], histogram[i]);
            if turn {
                state.turn = Some(i);
                state.peak = Some(histogram[i - 1]);
                state.level = Some(if sell {
                    bars[i - 1].low
                } else {
                    bars[i - 1].high
                });
            }
            if state.peak.is_some_and(|peak| greater(histogram[i], peak)) {
                state.expanded = Some(i);
            }
            let age = state.turn.map(|turn| i - turn);
            let trigger = state.level.is_some_and(|level| {
                let buffer = bar.close * buffer_rate;
                greater(
                    if sell { level - buffer } else { level + buffer },
                    bar.close,
                ) || (turn && greater(level, bar.close))
            });
            let signal = trigger
                && age.is_some_and(|age| age < valid_bars)
                && state.turn > state.expanded
                && state.triggered < state.turn;
            let pad = (bar.high - bar.low) * 0.25;
            let index = |n: Option<usize>| n.map_or(Point::Gap, |n| Point::Integer(n as i32));
            let mark = |b: bool| Point::Integer(i32::from(b));
            lines[side].1.push(mark(turn));
            lines[2 + side].1.push(Point::from(state.level));
            lines[4 + side].1.push(index(age));
            lines[6 + side].1.push(mark(signal));
            lines[8 + side]
                .1
                .push(index(state.turn.filter(|_| signal).map(|turn| turn - 1)));
            lines[10 + side].1.push(Point::from(signal.then(|| {
                if sell {
                    bar.high + pad
                } else {
                    bar.low - pad
                }
            })));
            lines[13 - side].1.push(mark(trigger));
            if trigger {
                state.triggered = Some(i);
            }
        }
    }
    Some(Vec::from(lines))
}

pub fn calculate(
    bars: &[Bar],
    fast: usize,
    slow: usize,
    signal: usize,
    valid: usize,
    buffer: f64,
) -> Option<Vec<Line>> {
    let mut fast = Ema::new(fast as f64, EmaFormula::Delta);
    let mut slow = Ema::new(slow as f64, EmaFormula::Delta);
    let mut signal = Ema::new(signal as f64, EmaFormula::Delta);
    let mut lines = OSCILLATOR.map(|name| Line(name, Vec::with_capacity(bars.len())));
    let mut hist = Vec::with_capacity(bars.len());
    for bar in bars {
        let dif = fast.update(bar.close) - slow.update(bar.close);
        let dea = signal.update(dif);
        let value = (dif - dea) * 2.;
        hist.push(value);
        for (line, value) in lines.iter_mut().zip([dif, dea, value]) {
            line.1.push(Point::Number(value));
        }
    }
    let mut result = Vec::from(lines);
    result.extend(signals(bars, &hist, valid, buffer)?);
    Some(result)
}
