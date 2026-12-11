//! Browser OHLCV expression language. Values distinguish a gap from a JS NaN.
type Series = Vec<Option<f64>>;
type Result<T> = std::result::Result<T, String>;

enum Function {
    Sma,
    Ema,
    Ref,
    Hhv,
    Llv,
    Abs,
    Max,
    Min,
}
enum Expr {
    Number(f64),
    Field(usize),
    Neg(Box<Expr>),
    Binary(u8, Box<Expr>, Box<Expr>),
    Call(Function, Vec<Expr>),
}
pub struct Program {
    expr: Expr,
    pub fields: u8,
}

struct Parser<'a> {
    tokens: Vec<&'a str>,
    index: usize,
    fields: u8,
}

fn tokens(source: &str) -> Result<Vec<&str>> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let c = bytes[i];
        i += 1;
        if c == b' ' {
            continue;
        }
        if c.is_ascii_uppercase() || c == b'_' {
            while i < bytes.len()
                && (bytes[i].is_ascii_uppercase() || bytes[i].is_ascii_digit() || bytes[i] == b'_')
            {
                i += 1;
            }
        } else if c.is_ascii_digit() {
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if bytes.get(i) == Some(&b'.') {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
        } else if c == b'.' && bytes.get(i).is_some_and(u8::is_ascii_digit) {
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        } else if !b"()+-*/,".contains(&c) {
            return Err("公式含不支持的字符".into());
        }
        out.push(&source[start..i]);
    }
    Ok(out)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.tokens.get(self.index).copied()
    }
    fn take(&mut self) -> Option<&'a str> {
        let t = self.peek();
        self.index += 1;
        t
    }
    fn expect(&mut self, token: &str) -> Result<()> {
        if self.take() == Some(token) {
            Ok(())
        } else {
            Err(format!("缺少 {token}"))
        }
    }
    fn expr(&mut self, precedence: u8) -> Result<Expr> {
        let mut left = self.atom()?;
        while let Some(op) = self.peek() {
            let level = match op {
                "+" | "-" => 1,
                "*" | "/" => 2,
                _ => break,
            };
            if level < precedence {
                break;
            }
            self.take();
            left = Expr::Binary(
                op.as_bytes()[0],
                Box::new(left),
                Box::new(self.expr(level + 1)?),
            );
        }
        Ok(left)
    }
    fn atom(&mut self) -> Result<Expr> {
        let t = self.take().ok_or("公式不完整")?;
        if t == "(" {
            let e = self.expr(1)?;
            self.expect(")")?;
            return Ok(e);
        }
        if t == "-" {
            return Ok(Expr::Neg(Box::new(self.atom()?)));
        }
        if let Ok(number) = t.parse::<f64>() {
            if t.as_bytes()[0].is_ascii_digit() || t.starts_with('.') {
                return Ok(Expr::Number(number));
            }
        }
        let field = match t {
            "O" | "OPEN" => Some(0),
            "H" | "HIGH" => Some(1),
            "L" | "LOW" => Some(2),
            "C" | "CLOSE" => Some(3),
            "V" | "VOL" | "VOLUME" => Some(4),
            _ => None,
        };
        if let Some(i) = field {
            self.fields |= 1 << i;
            return Ok(Expr::Field(i));
        }
        if self.peek() != Some("(") {
            return Err(format!("未知变量 {t}"));
        }
        self.take();
        let mut args = Vec::new();
        if self.peek() != Some(")") {
            args.push(self.expr(1)?);
            while self.peek() == Some(",") {
                self.take();
                args.push(self.expr(1)?);
            }
        }
        self.expect(")")?;
        use Function::*;
        let f = match t {
            "SMA" => Sma,
            "EMA" => Ema,
            "REF" => Ref,
            "HHV" => Hhv,
            "LLV" => Llv,
            "ABS" if args.len() == 1 => Abs,
            "MAX" if args.len() == 2 => Max,
            "MIN" if args.len() == 2 => Min,
            _ => return Err(format!("函数 {t} 不受支持或参数数量不对")),
        };
        if !matches!(f, Abs) && args.len() != 2 {
            return Err(format!("{t} 需要两个参数"));
        }
        Ok(Expr::Call(f, args))
    }
}

impl Program {
    pub fn compile(source: &str) -> Result<Self> {
        let mut p = Parser {
            tokens: tokens(source)?,
            index: 0,
            fields: 0,
        };
        let expr = p.expr(1)?;
        if let Some(t) = p.peek() {
            return Err(format!("公式在 {t} 附近无法解析"));
        }
        Ok(Self {
            expr,
            fields: p.fields,
        })
    }
    pub fn evaluate(&self, bars: &[[f64; 5]]) -> Result<Series> {
        if bars.is_empty() {
            return Ok(Vec::new());
        }
        self.expr.eval(bars)
    }
}

fn extreme(x: f64, y: f64, high: bool) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 && y == 0.0 {
        let negative = if high {
            x.is_sign_negative() && y.is_sign_negative()
        } else {
            x.is_sign_negative() || y.is_sign_negative()
        };
        return if negative { -0.0 } else { 0.0 };
    }
    if high {
        x.max(y)
    } else {
        x.min(y)
    }
}

impl Expr {
    fn eval(&self, bars: &[[f64; 5]]) -> Result<Series> {
        use Function::*;
        let finite = |v: f64| v.is_finite().then_some(v);
        match self {
            Self::Number(v) => Ok(vec![Some(*v); bars.len()]),
            Self::Field(i) => Ok(bars.iter().map(|b| Some(b[*i])).collect()),
            Self::Neg(child) => Ok(child
                .eval(bars)?
                .into_iter()
                .map(|v| v.and_then(|x| finite(-x)))
                .collect()),
            Self::Binary(op, a, b) => {
                let lhs = a.eval(bars)?;
                let rhs = b.eval(bars)?;
                Ok(lhs
                    .into_iter()
                    .zip(rhs)
                    .map(|(x, y)| {
                        let (x, y) = (x?, y?);
                        match op {
                            b'+' => finite(x + y),
                            b'-' => finite(x - y),
                            b'*' => finite(x * y),
                            b'/' if y != 0.0 => finite(x / y),
                            _ => None,
                        }
                    })
                    .collect())
            }
            Self::Call(f, args) => {
                let mut values = args[0].eval(bars)?;
                if matches!(f, Abs) {
                    return Ok(values.into_iter().map(|v| v.map(f64::abs)).collect());
                }
                let rhs = args[1].eval(bars)?;
                if matches!(f, Max | Min) {
                    return Ok(values
                        .into_iter()
                        .zip(rhs)
                        .map(|(x, y)| Some(extreme(x?, y?, matches!(f, Max))))
                        .collect());
                }
                let period = rhs[0].filter(|n| n.fract() == 0.0 && (1.0..=500.0).contains(n));
                let name = match f {
                    Sma => "SMA",
                    Ema => "EMA",
                    Ref => "REF",
                    Hhv => "HHV",
                    Llv => "LLV",
                    _ => unreachable!(),
                };
                let n = period
                    .filter(|_| rhs.iter().all(|v| *v == period))
                    .ok_or_else(|| format!("{name} 必须是 1–500 的整数"))?
                    as usize;
                if matches!(f, Ema) {
                    crate::ema(&mut values, n as f64, crate::EmaFormula::Delta);
                    return Ok(values);
                }
                if matches!(f, Ref) {
                    return Ok((0..values.len())
                        .map(|i| i.checked_sub(n).and_then(|j| values[j]))
                        .collect());
                }
                Ok((0..values.len())
                    .map(|i| {
                        let window = &values[(i + 1).checked_sub(n)?..=i];
                        if matches!(f, Sma) {
                            return crate::window_average(
                                window,
                                n as f64,
                                crate::SumMode::Browser,
                            );
                        }
                        let high = matches!(f, Hhv);
                        window.iter().try_fold(
                            if high {
                                f64::NEG_INFINITY
                            } else {
                                f64::INFINITY
                            },
                            |acc, v| Some(extreme(acc, (*v)?, high)),
                        )
                    })
                    .collect())
            }
        }
    }
}
