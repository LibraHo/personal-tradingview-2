//! Ordered workspace JSON. Old workspaces may contain integers wider than u64.
//! Keep their decimal token until encoding the HTTP or SQLite representation.
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::value::RawValue;

pub type Object = IndexMap<String, Value>;
#[derive(Clone, Serialize)]
#[serde(untagged)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Box<RawValue>),
    String(String),
    List(Vec<Value>),
    Object(Object),
}
impl Value {
    pub fn parse(raw: &RawValue) -> Option<Self> {
        Self::read(raw, 0)
    }
    fn read(raw: &RawValue, depth: usize) -> Option<Self> {
        if depth >= 128 {
            return None;
        }
        let s = raw.get();
        Some(match s.as_bytes().first()? {
            b'n' => Self::Null,
            b't' => Self::Bool(true),
            b'f' => Self::Bool(false),
            b'"' => Self::String(serde_json::from_str(s).ok()?),
            b'[' => Self::List(
                serde_json::from_str::<Vec<&RawValue>>(s)
                    .ok()?
                    .into_iter()
                    .map(|v| Self::read(v, depth + 1))
                    .collect::<Option<_>>()?,
            ),
            b'{' => {
                let map = serde_json::from_str::<IndexMap<String, &RawValue>>(s).ok()?;
                Self::Object(
                    map.into_iter()
                        .map(|(k, v)| Some((k, Self::read(v, depth + 1)?)))
                        .collect::<Option<_>>()?,
                )
            }
            _ => {
                if !s.parse::<f64>().ok()?.is_finite() {
                    return None;
                }
                Self::Number(raw.to_owned())
            }
        })
    }
    pub fn object() -> Self {
        Self::Object(Object::new())
    }
    pub fn string(v: &str) -> Self {
        Self::String(v.to_owned())
    }
    pub fn integer(v: u32) -> Self {
        Self::Number(serde_json::value::to_raw_value(&v).expect("u32 is JSON"))
    }
    pub fn map_mut(&mut self) -> Option<&mut Object> {
        if let Self::Object(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn field_mut(&mut self, k: &str) -> Option<&mut Self> {
        self.map_mut()?.get_mut(k)
    }
    pub fn map(&self) -> Option<&Object> {
        if let Self::Object(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn array(&self) -> Option<&[Value]> {
        if let Self::List(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Self::String(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn field(&self, k: &str) -> &Self {
        self.map().and_then(|v| v.get(k)).unwrap_or(&Self::Null)
    }
    pub fn number(&self) -> Option<f64> {
        if let Self::Number(v) = self {
            v.get().parse::<f64>().ok().filter(|n| n.is_finite())
        } else {
            None
        }
    }
    pub fn small_int(&self) -> Option<i32> {
        if let Self::Number(v) = self {
            v.get().parse().ok()
        } else {
            None
        }
    }
    pub fn truth(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(v) => *v,
            Self::Number(v) => v.get().parse::<f64>().is_ok_and(|n| n != 0.),
            Self::String(s) => !s.is_empty(),
            Self::List(v) => !v.is_empty(),
            Self::Object(v) => !v.is_empty(),
        }
    }
    // Used for normalized drawings. In particular, 1 and 1.0 are equal, and an
    // integer above 2^53 must not be rounded when comparing to a binary64.
    pub fn equal(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => numbers_equal(a.get(), b.get()),
            (Self::List(a), Self::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.equal(y))
            }
            (Self::Object(a), Self::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|x| v.equal(x)))
            }
            _ => false,
        }
    }
}

fn numbers_equal(a: &str, b: &str) -> bool {
    let decimal = |s: &str| s.contains(['.', 'e', 'E']);
    let mixed = |integer: &str, binary: &str| {
        binary.parse::<f64>().ok().is_some_and(|f| {
            f.is_finite()
                && f.fract() == 0.
                && (if f == 0. {
                    integer == "0" || integer == "-0"
                } else {
                    format!("{f:.0}") == integer
                })
        })
    };
    match (decimal(a), decimal(b)) {
        (false, false) => a == b || matches!((a, b), ("-0", "0") | ("0", "-0")),
        (true, true) => a.parse::<f64>().ok() == b.parse::<f64>().ok(),
        (false, true) => mixed(a, b),
        (true, false) => mixed(b, a),
    }
}

// Unicode decimal blocks used by the Python 3.11 runtime in the original image.
// Each block contains exactly ten consecutive digits, starting at zero.
pub(crate) fn decimal_digit(c: char) -> Option<u32> {
    const ZEROS: &[u32] = &[
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
        0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
        0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0,
        0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
        0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x16a60, 0x16ac0,
        0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e950, 0x1fbf0,
    ];
    let n = c as u32;
    let i = ZEROS.partition_point(|&zero| zero <= n).checked_sub(1)?;
    let digit = n - ZEROS[i];
    (digit < 10).then_some(digit)
}
