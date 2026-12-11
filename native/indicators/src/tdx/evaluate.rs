use super::{
    constant,
    value::{add, extreme, mul, sub, total},
    Argument, Node, Number, Op, Row,
};
use crate::SumMode;
use chrono::{DateTime, Datelike};
use std::collections::VecDeque;
use Number::{Float, Gap, Int};

fn scalar(op: Op, args: &[Number], browser: bool) -> Option<Number> {
    use Op::*;
    let x = args[0];
    if op == If {
        return Some(if !x.present() {
            Gap
        } else if x.truth(browser) {
            args[1]
        } else {
            args[2]
        });
    }
    if args.iter().any(|x| !x.present()) {
        return Some(Gap);
    }
    let y = args.get(1).copied().unwrap_or(Int(0));
    let (a, b) = (x.number(), y.number());
    let flag = Number::from_bool;
    Some(
        match op {
            Add => add(x, y)?,
            Sub => sub(x, y)?,
            Mul => mul(x, y)?,
            Div => {
                if y.truth(browser) {
                    Float(a / b)
                } else {
                    Gap
                }
            }
            Max | Min => extreme(args.iter().copied(), op == Max, browser),
            Abs => match x {
                Int(i) => Int(i.checked_abs()?),
                _ => Float(a.abs()),
            },
            Ceil => {
                if browser {
                    Float(a.ceil())
                } else if a.is_finite() && a.abs() <= (1u64 << 53) as f64 {
                    Int(a.ceil() as i64)
                } else {
                    return None;
                }
            }
            Mod => {
                if !y.truth(browser) {
                    Gap
                } else if browser {
                    Float(a % b)
                } else {
                    let rem = a % b;
                    let v = if rem == 0. {
                        0f64.copysign(b)
                    } else if rem.is_sign_negative() != b.is_sign_negative() {
                        rem + b
                    } else {
                        rem
                    };
                    if matches!((x, y), (Int(_), Int(_))) {
                        Int(v as i64)
                    } else {
                        Float(v)
                    }
                }
            }
            Gt => flag(a > b),
            Ge => flag(a >= b),
            Lt => flag(a < b),
            Le => flag(a <= b),
            Eq => flag(a == b),
            And => flag(args.iter().all(|v| v.truth(browser))),
            Or => flag(args.iter().any(|v| v.truth(browser))),
            Not => flag(!x.truth(browser)),
            _ => return None,
        }
        .finite(),
    )
}

fn volume_ratio(
    node: &Node,
    rows: &[Row],
    value: impl Fn(usize) -> Number,
    mode: SumMode,
) -> Option<Vec<Number>> {
    let constants = node.args[1..]
        .iter()
        .map(|a| {
            if let Argument::Constant(n) = a {
                Some(n.number())
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>()?;
    let window = constants[0] as usize;
    let clocks = &constants[1..];
    let browser = matches!(mode, SumMode::Browser);
    let mut prior_day = None;
    let mut history: VecDeque<Vec<Number>> = VecDeque::new();
    let mut current = vec![Gap; clocks.len().max(1)];
    let mut output = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let time = row.time.unwrap_or(f64::NAN);
        if !browser && !time.is_finite() {
            output.push(Gap);
            continue;
        }
        let stamp = (if browser { time } else { time.trunc() }) + 28800.;
        let day = (stamp / 86400.).floor();
        if prior_day != Some(day) {
            if prior_day.is_some() {
                history.push_back(std::mem::replace(
                    &mut current,
                    vec![Gap; clocks.len().max(1)],
                ));
                if history.len() > window {
                    history.pop_front();
                }
            }
            prior_day = Some(day);
        }
        let clock = if browser {
            stamp % 86400.
        } else {
            stamp.rem_euclid(86400.)
        };
        let slot = if clocks.is_empty() {
            Some(0)
        } else {
            clocks.iter().position(|&v| v == clock)
        };
        let volume = value(i);
        let ratio = if let Some(slot) =
            slot.filter(|_| volume.number().is_finite() && volume.number() >= 0.)
        {
            current[slot] = volume;
            if history.len() == window {
                let baseline =
                    total(history.iter().map(|v| v[slot]), mode)?.number() / window as f64;
                if baseline > 0. {
                    Float(volume.number() / baseline)
                } else {
                    Gap
                }
            } else {
                Gap
            }
        } else {
            Gap
        };
        output.push(ratio);
    }
    Some(output)
}

pub(super) fn node(
    node: &Node,
    rows: &[Row],
    columns: &[Vec<Number>],
    mode: SumMode,
) -> Option<Vec<Number>> {
    use Op::*;
    let browser = matches!(mode, SumMode::Browser);
    let arg = |j: usize, i: usize| match node.args[j] {
        Argument::Column(k) => columns[k][i],
        Argument::Constant(n) => constant(n, browser),
    };
    if node.op == Ratio {
        return volume_ratio(node, rows, |i| arg(0, i), mode);
    }
    let period = match node.args.get(1) {
        Some(Argument::Constant(Int(n))) => *n as usize,
        _ => 0,
    };
    let mut output = Vec::with_capacity(rows.len());
    let mut temp = Vec::with_capacity(node.args.len());
    let mut last = Gap;
    let mut until = None;
    let mut active = false;
    for (i, row) in rows.iter().enumerate() {
        let item = match node.op {
            Ma | Sum | Hhv | Llv => {
                if i + 1 < period {
                    Gap
                } else {
                    let window = (i + 1 - period..=i).map(|j| arg(0, j));
                    if matches!(node.op, Hhv | Llv) {
                        extreme(window, node.op == Hhv, browser)
                    } else {
                        let s = total(window, mode)?;
                        if node.op == Ma && s.present() {
                            Float(s.number() / period as f64)
                        } else {
                            s
                        }
                    }
                }
            }
            Smooth | Dma => {
                let x = arg(0, i);
                let weight = arg(1, i);
                if !x.present()
                    || !weight.present()
                    || node.op == Dma
                        && (weight.number() < 0.
                            || weight.number() > 1.
                            || (!browser && weight.number().is_nan()))
                {
                    Gap
                } else {
                    last = if last.present() {
                        add(last, mul(sub(x, last)?, weight)?)?
                    } else {
                        x
                    };
                    last
                }
            }
            Ref => i.checked_sub(period).map_or(Gap, |j| arg(0, j)),
            Filter => {
                let x = arg(0, i);
                let hit = x.truth(browser) && until.is_none_or(|end| i > end);
                if hit {
                    until = Some(i + period);
                }
                if x.present() {
                    Number::from_bool(hit)
                } else {
                    Gap
                }
            }
            Latch => {
                active = !arg(1, i).truth(browser) && (active || arg(0, i).truth(browser));
                Number::from_bool(active)
            }
            Barscount => Int((i + 1) as i64),
            CnVolume => {
                if row.mainland && row.values[4].present() {
                    Float(row.values[4].number() / 100.)
                } else if row.mainland && !browser {
                    return None;
                } else {
                    Gap
                }
            }
            DateGate => {
                let time = row.time.unwrap_or(0.);
                let local = (time + 28800.).floor();
                let gate = if let Some(d) =
                    DateTime::from_timestamp(local as i64, 0).filter(|_| local.is_finite())
                {
                    if !browser && !(1..=9999).contains(&d.year()) {
                        return None;
                    }
                    !(d.year() >= 2099 && d.month() > 2)
                } else if browser {
                    true
                } else {
                    return None;
                };
                Number::from_bool(gate)
            }
            Available => Number::from_bool(arg(0, i).present()),
            Cross => {
                if i == 0
                    || [arg(0, i), arg(1, i), arg(0, i - 1), arg(1, i - 1)]
                        .iter()
                        .any(|n| !n.present())
                {
                    Gap
                } else {
                    Number::from_bool(
                        arg(0, i - 1).number() <= arg(1, i - 1).number()
                            && arg(0, i).number() > arg(1, i).number(),
                    )
                }
            }
            _ => {
                temp.clear();
                temp.extend((0..node.args.len()).map(|j| arg(j, i)));
                scalar(node.op, &temp, browser)?
            }
        };
        output.push(if browser { constant(item, true) } else { item });
    }
    Some(output)
}
