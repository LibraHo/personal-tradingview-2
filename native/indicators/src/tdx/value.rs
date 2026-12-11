use crate::SumMode;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Gap,
    Int(i64),
    Float(f64),
}
use Number::*;

impl Number {
    pub fn number(self) -> f64 {
        match self {
            Float(n) => n,
            Int(i) => i as f64,
            Gap => f64::NAN,
        }
    }
    pub fn present(self) -> bool {
        !matches!(self, Gap)
    }
    pub fn truth(self, browser: bool) -> bool {
        self.present() && self.number() != 0. && (!browser || !self.number().is_nan())
    }
    pub fn from_bool(v: bool) -> Self {
        Int(i64::from(v))
    }
    pub fn finite(self) -> Self {
        match self {
            Float(n) if !n.is_finite() => Gap,
            _ => self,
        }
    }
}

// Integers up to 2^53 have the same exact value in the browser's number format.
// Larger Python intermediate values are delegated to its arbitrary-precision arithmetic.
fn integer(n: Option<i64>) -> Option<Number> {
    n.filter(|v| v.unsigned_abs() <= 1 << 53).map(Int)
}
pub fn add(a: Number, b: Number) -> Option<Number> {
    match (a, b) {
        (Int(i), Int(j)) => integer(i.checked_add(j)),
        _ => Some(Float(a.number() + b.number())),
    }
}
pub fn sub(a: Number, b: Number) -> Option<Number> {
    match (a, b) {
        (Int(i), Int(j)) => integer(i.checked_sub(j)),
        _ => Some(Float(a.number() - b.number())),
    }
}
pub fn mul(a: Number, b: Number) -> Option<Number> {
    match (a, b) {
        (Int(i), Int(j)) => integer(i.checked_mul(j)),
        _ => Some(Float(a.number() * b.number())),
    }
}

pub fn total(values: impl Iterator<Item = Number>, mode: SumMode) -> Option<Number> {
    let mut integers = 0i64;
    let mut floating = matches!(mode, SumMode::Browser);
    let mut sum = 0.;
    let mut correction = 0.;
    for x in values {
        if !x.present() {
            return Some(Gap);
        }
        if !floating {
            if let Int(i) = x {
                integers = integers.checked_add(i)?;
                if integers.unsigned_abs() > 1 << 53 {
                    return None;
                }
                continue;
            }
            sum = integers as f64;
            floating = true;
        }
        let x = x.number();
        let next = sum + x;
        if matches!(mode, SumMode::Compensated) {
            correction += if sum.abs() >= x.abs() {
                (sum - next) + x
            } else {
                (x - next) + sum
            };
        }
        sum = next;
    }
    Some(if floating {
        Float(if correction != 0. && correction.is_finite() {
            sum + correction
        } else {
            sum
        })
    } else {
        Int(integers)
    })
}

pub fn extreme(values: impl Iterator<Item = Number>, high: bool, browser: bool) -> Number {
    let mut result = Gap;
    for x in values {
        if !x.present() {
            return Gap;
        }
        let n = x.number();
        if browser && n.is_nan() {
            return Float(f64::NAN);
        }
        let best = result.number();
        let signed_zero = browser && n == 0. && best == 0. && n.is_sign_positive() == high;
        if !result.present() || (if high { n > best } else { n < best }) || signed_zero {
            result = x;
        }
    }
    result
}
