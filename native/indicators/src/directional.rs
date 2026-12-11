//! Average true range, stop bands and directional movement from the same OHLC stream.
use crate::extra::{Bar, Line, Point};
use crate::{Ema, EmaFormula};

pub fn calculate(
    bars: &[Bar],
    dmi: bool,
    period: f64,
    multiplier: f64,
    formula: EmaFormula,
) -> Vec<Line> {
    let browser = matches!(formula, EmaFormula::Delta);
    let names = if dmi {
        ["plus_di", "minus_di", "adx"]
    } else {
        ["main", "stop_long", "stop_short"]
    };
    let mut lines = names.map(|name| Line(name, Vec::with_capacity(bars.len())));
    let [mut volatility, mut gains, mut losses, mut strength] =
        std::array::from_fn(|_| Ema::new(period, formula));
    let mut previous: Option<&Bar> = None;
    let truthy = |value: f64| value != 0.0 && !(browser && value.is_nan());
    for (i, bar) in bars.iter().enumerate() {
        let mut range = bar.high - bar.low;
        let (mut up, mut down) = (0.0, 0.0);
        if let Some(last) = previous {
            for gap in [(bar.high - last.close).abs(), (bar.low - last.close).abs()] {
                if browser {
                    range = if range.is_nan() || gap.is_nan() {
                        f64::NAN
                    } else {
                        range.max(gap)
                    };
                } else if gap > range {
                    range = gap;
                }
            }
            up = bar.high - last.high;
            down = last.low - bar.low;
        }
        let atr = volatility.update(range);
        let points = if dmi {
            let plus = gains.update(if up > down && up > 0.0 { up } else { 0.0 });
            let minus = losses.update(if down > up && down > 0.0 { down } else { 0.0 });
            let di = |v| {
                if truthy(atr) {
                    100.0 * (if browser && !truthy(v) { 0.0 } else { v }) / atr
                } else {
                    0.0
                }
            };
            let (pd, md) = (di(plus), di(minus));
            let total = pd + md;
            let adx = strength.update(if truthy(total) {
                100.0 * (pd - md).abs() / total
            } else {
                0.0
            });
            [
                if truthy(atr) {
                    Point::Number(pd)
                } else {
                    Point::IntegerZero
                },
                if truthy(atr) {
                    Point::Number(md)
                } else {
                    Point::IntegerZero
                },
                if i == 0 && !truthy(total) {
                    Point::IntegerZero
                } else {
                    Point::Number(adx)
                },
            ]
        } else {
            let distance = multiplier * (if browser && !truthy(atr) { 0.0 } else { atr });
            [
                Point::Number(atr),
                Point::Number(bar.close - distance),
                Point::Number(bar.close + distance),
            ]
        };
        for (line, point) in lines.iter_mut().zip(points) {
            line.1.push(point);
        }
        previous = Some(bar);
    }
    Vec::from(lines)
}
