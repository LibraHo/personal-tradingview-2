//! Chart API adapter for the shared scanner/wasm kernels. A declined request
//! retains the worker's provider-specific input checks and error responses.
mod signals;
mod tdx;
use crate::legacy_json::{float, string, Encoding};
use nas_market_history::{Table, Value};
use nas_market_indicators::{
    self as kernel, advanced,
    extra::{self, Bar, Line, Point},
    EmaFormula::Weighted,
    SumMode,
};
use nas_market_storage::chart_grid::session_parts;
use serde::Deserialize;
use serde_json::Value as Json;
use std::{collections::HashMap, fmt::Write};

#[derive(Default, Deserialize)]
pub struct Settings {
    compensated: bool,
    extra: HashMap<String, usize>,
    advanced: Json,
}

enum Formula {
    Basic(String),
    Pulse(signals::Pulse),
    Breakout([usize; 4], f64),
    Tdx(tdx::Program),
    Extra(extra::Indicator, usize, usize, usize),
    Advanced(advanced::Indicator, advanced::Params),
}
pub struct Request<'a> {
    formula: Formula,
    params: Json,
    mode: SumMode,
    reset: &'a str,
}

fn size(value: &Json) -> Option<usize> {
    let n = value.as_u64()?;
    (1..=2000).contains(&n).then_some(n as usize)
}
fn period(p: &Json, key: &str, default: usize) -> Option<usize> {
    p.get(key).map_or(Some(default), size)
}
fn factor(p: &Json, key: &str) -> Option<f64> {
    p.get(key).map_or(Some(2.), Json::as_f64)
}

impl Settings {
    pub fn request<'a>(&self, name: &str, params: &str, reset: &'a str) -> Option<Request<'a>> {
        let name = name.to_ascii_uppercase();
        let params: Json = serde_json::from_str(params).ok()?;
        if !params.is_object() && !params.is_null() {
            return None;
        }
        let formula = if let Some((_, id)) = extra::Indicator::ALL
            .into_iter()
            .find(|(key, _)| *key == name)
        {
            let n = period(&params, "period", *self.extra.get(&name)?)?;
            let (k, d) = if name == "STOCH" {
                (
                    period(&params, "smoothK", 3)?,
                    period(&params, "smoothD", 3)?,
                )
            } else {
                (1, 1)
            };
            Formula::Extra(id, n, k, d)
        } else if let Some((_, id)) = advanced::Indicator::ALL
            .into_iter()
            .find(|(key, _)| *key == name)
        {
            let defaults = self.advanced.get(&name)?.as_object()?;
            let mut fields = [1.; 13];
            for (i, key) in [
                "period",
                "fast",
                "slow",
                "signal",
                "smoothK",
                "smoothD",
                "rsiPeriod",
                "atrPeriod",
                "multiplier",
                "stddev",
                "start",
                "increment",
                "maximum",
            ]
            .iter()
            .enumerate()
            {
                if let Some(default) = defaults.get(*key) {
                    let v = params.get(*key).unwrap_or(default).as_f64()?;
                    if v <= 0.
                        || v > if i < 8 {
                            2000.
                        } else if i < 10 {
                            100.
                        } else {
                            1.
                        }
                    {
                        return None;
                    }
                    fields[i] = v;
                }
            }
            let p = advanced::Params::from_fields(fields)?;
            if defaults.contains_key("fast") && p.fast >= p.slow
                || p.start > p.maximum
                || p.increment > p.maximum
            {
                return None;
            }
            Formula::Advanced(id, p)
        } else if matches!(name.as_str(), "SIXPULSE" | "SIXPULSE_SIGNAL") {
            Formula::Pulse(signals::Pulse::parse(
                &params,
                &self.advanced[&name],
                name == "SIXPULSE_SIGNAL",
            )?)
        } else if name == "MSIGM8" {
            let defaults = &self.advanced[&name];
            let mut spans = [0; 4];
            for (span, key) in spans
                .iter_mut()
                .zip(["fast", "slow", "signal", "validBars"])
            {
                *span = size(params.get(key).unwrap_or(&defaults[key]))?;
            }
            let buffer = params
                .get("bufferRate")
                .unwrap_or(&defaults["bufferRate"])
                .as_f64()?;
            if spans[0] >= spans[1] || !(0.0..=1.0).contains(&buffer) {
                return None;
            }
            Formula::Breakout(spans, buffer)
        } else if matches!(
            name.as_str(),
            "SMA"
                | "EMA"
                | "BBI"
                | "MACD"
                | "RSI"
                | "BOLL"
                | "DMI"
                | "ATR"
                | "VOLUME"
                | "VWAP"
                | "NINE"
                | "AROON"
        ) {
            Formula::Basic(name)
        } else {
            Formula::Tdx(tdx::Program::find(&name)?)
        };
        Some(Request {
            formula,
            params,
            mode: if self.compensated {
                SumMode::Compensated
            } else {
                SumMode::Plain
            },
            reset,
        })
    }
}

type Lines = Vec<(String, Vec<Point>)>;
fn line(key: &str, values: Vec<Option<f64>>) -> (String, Vec<Point>) {
    (key.into(), values.into_iter().map(Point::from).collect())
}
fn named(lines: Vec<Line>) -> Lines {
    lines
        .into_iter()
        .map(|Line(key, points)| (key.into(), points))
        .collect()
}
fn square(v: f64) -> f64 {
    v.powf(std::hint::black_box(2.))
}
fn average(values: &[Option<f64>], n: usize, mode: SumMode) -> Vec<Option<f64>> {
    let mut result = vec![None; values.len()];
    for (i, w) in values.windows(n).enumerate() {
        result[i + n - 1] = kernel::window_average(w, n as f64, mode);
    }
    result
}
fn periods(p: &Json, defaults: &[usize]) -> Option<Vec<usize>> {
    let Some(list) = p.get("periods") else {
        return Some(defaults.to_vec());
    };
    let list = list.as_array()?;
    if !(1..=12).contains(&list.len()) {
        return None;
    }
    list.iter().map(size).collect()
}

impl Request<'_> {
    pub fn unadjusted(&self) -> bool {
        matches!(&self.formula,Formula::Tdx(program) if program.unadjusted())
    }

    fn lines(&self, bars: &[Bar], opens: &[f64], resets: &[u8]) -> Option<Lines> {
        let mode = self.mode;
        let p = &self.params;
        let name = match &self.formula {
            Formula::Tdx(_) => return None,
            Formula::Pulse(request) => return Some(request.calculate(bars, mode)),
            Formula::Breakout([fast, slow, signal, valid], buffer) => {
                return Some(named(kernel::msigm8::calculate(
                    bars, *fast, *slow, *signal, *valid, *buffer,
                )?))
            }
            Formula::Extra(id, n, k, d) => {
                return Some(named(extra::calculate(bars, *id, *n, *k, *d, mode)))
            }
            Formula::Advanced(id, args) => {
                let mut lines = named(advanced::calculate(bars, opens, *id, *args, mode, square)?);
                if *id == advanced::Indicator::Expma {
                    for (key, _) in &mut lines {
                        *key = format!(
                            "EMA{}",
                            match key.as_str() {
                                "fast" => args.fast,
                                "slow" => args.slow,
                                _ => return None,
                            }
                        );
                    }
                }
                return Some(lines);
            }
            Formula::Basic(name) => name.as_str(),
        };
        let n = period(p, "period", if name == "AROON" { 25 } else { 14 })?;
        let closes: Vec<_> = bars.iter().map(|b| Some(b.close)).collect();
        Some(match name {
            "SMA" | "EMA" => {
                let single = p.get("period").is_some() && p.get("periods").is_none();
                let spans = if single {
                    vec![n]
                } else {
                    periods(p, &[5, 10, 20])?
                };
                let mut lines = Lines::new();
                for span in spans {
                    let prefix = if name == "SMA" { "MA" } else { "EMA" };
                    let key = if single {
                        "main".into()
                    } else {
                        format!("{prefix}{span}")
                    };
                    if lines.iter().any(|(s, _)| *s == key) {
                        continue;
                    }
                    let values = if name == "SMA" {
                        average(&closes, span, mode)
                    } else {
                        let mut values = closes.clone();
                        kernel::ema(&mut values, span as f64, Weighted);
                        values
                    };
                    lines.push(line(&key, values));
                }
                lines
            }
            "BBI" => {
                let spans: Vec<_> = periods(p, &[3, 6, 12, 24])?
                    .into_iter()
                    .map(|v| v as f64)
                    .collect();
                vec![line("main", kernel::averages::bbi(&closes, &spans, mode))]
            }
            "MACD" => {
                let rows = kernel::macd(
                    closes.into_iter(),
                    period(p, "fast", 12)? as f64,
                    period(p, "slow", 26)? as f64,
                    period(p, "signal", 9)? as f64,
                    Weighted,
                );
                ["macd", "signal", "hist"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, key)| {
                        (
                            key.into(),
                            rows.iter().map(|r| Point::Number(r[i])).collect(),
                        )
                    })
                    .collect()
            }
            "RSI" => vec![(
                "main".into(),
                kernel::rsi(bars.iter().map(|b| b.close), n as f64, Weighted)
                    .into_iter()
                    .map(|v| v.map_or(Point::Integer(100), Point::Number))
                    .collect(),
            )],
            "BOLL" => named(kernel::bollinger::calculate(
                &closes,
                n as f64,
                factor(p, "stddev")?,
                mode,
                square,
            )?),
            "DMI" | "ATR" => named(kernel::directional::calculate(
                bars,
                name == "DMI",
                n as f64,
                factor(p, "multiplier")?,
                Weighted,
            )),
            "VWAP" => vec![line("main", kernel::averages::vwap(bars, resets, false))],
            "VOLUME" => {
                let volume: Vec<_> = bars.iter().map(|b| Some(b.volume)).collect();
                let avg = average(&volume, n, mode);
                vec![line("volume", volume), line("average", avg)]
            }
            "NINE" => {
                let counts = kernel::nine_turn(&closes);
                [("上涨计数", 1), ("下跌计数", -1)]
                    .into_iter()
                    .map(|(key, sign)| {
                        (
                            key.into(),
                            counts
                                .iter()
                                .map(|&v| match v {
                                    Some(v) if v.signum() == sign => {
                                        Point::Integer(i32::from(v.abs()))
                                    }
                                    _ => Point::Gap,
                                })
                                .collect(),
                        )
                    })
                    .collect()
            }
            "AROON" => [("up", true), ("down", false)]
                .into_iter()
                .map(|(key, high)| {
                    let prices: Vec<_> = bars
                        .iter()
                        .map(|b| Some(if high { b.high } else { b.low }))
                        .collect();
                    line(key, kernel::aroon(&prices, n, high))
                })
                .collect(),
            _ => return None,
        })
    }

    pub fn calculate(
        self,
        table: Table,
        provider: &str,
        label: &str,
        us: bool,
        long: bool,
    ) -> Option<String> {
        let column = |key: &str| table.columns.iter().position(|s| s == key);
        let columns = CandleColumns::new(&table)?;
        let count = table.rows.len();
        let program = if let Formula::Tdx(program) = &self.formula {
            let first = table.rows.first()?;
            let Value::Text(symbol) = &first[column("symbol")?] else {
                return None;
            };
            let Value::Text(period) = &first[column("period")?] else {
                return None;
            };
            Some((
                program,
                program.select(symbol, period)?,
                column("turnover")?,
            ))
        } else {
            None
        };
        let mut graph_rows = Vec::new();
        let mut bars = Vec::with_capacity(count);
        let mut opens = Vec::with_capacity(count);
        let mut resets = Vec::with_capacity(count);
        let mut previous = None;
        let vwap = matches!(&self.formula,Formula::Basic(name) if name=="VWAP");
        let mut out = String::from("{\"time\":[");
        for (i, row) in table.rows.into_iter().enumerate() {
            let Candle {
                stamp,
                open,
                high,
                low,
                close,
                volume,
                fields,
            } = columns.read(&row, provider)?;
            let bar = Bar {
                high,
                low,
                close,
                volume: volume?,
            };
            if let Some((program, mainland, turnover)) = program {
                graph_rows.push(program.row(
                    mainland,
                    stamp,
                    open,
                    bar,
                    &row[turnover],
                    &fields,
                )?);
            } else {
                bars.push(bar);
                opens.push(open);
            }
            if vwap {
                let (kind, _, trade) =
                    session_parts(stamp.checked_sub(i64::from(label == "end"))?, us)?;
                let key = (
                    trade,
                    if long || self.reset == "day" {
                        "regular"
                    } else {
                        kind
                    },
                );
                resets.push(u8::from(self.reset != "never" && previous != Some(key)));
                previous = Some(key);
            }
            if i > 0 {
                out.push(',');
            }
            write!(out, "{stamp}").ok()?;
        }
        out.push_str("],\"values\":{");
        let lines = if let Some((program, _, _)) = program {
            program.run(&graph_rows, self.mode)?
        } else {
            self.lines(&bars, &opens, &resets)?
        };
        for (i, (key, points)) in lines.into_iter().enumerate() {
            if points.len() != count {
                return None;
            }
            if i > 0 {
                out.push(',');
            }
            string(&mut out, &key, Encoding::Compact)?;
            out.push_str(":[");
            for (j, point) in points.into_iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                match point {
                    Point::Gap => out.push_str("null"),
                    Point::Integer(n) => write!(out, "{n}").ok()?,
                    Point::Number(v) => out.push_str(&float(v)?),
                }
            }
            out.push(']');
        }
        out.push_str("},\"stale\":false}");
        Some(out)
    }
}

/// Shared SQLite decoding. A missing volume is valid for swing analysis but
/// indicator formulas keep their original requirement for a numeric volume.
pub(crate) struct Candle {
    pub stamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
    fields: Json,
}
pub(crate) struct CandleColumns {
    time: usize,
    open: usize,
    high: usize,
    low: usize,
    close: usize,
    volume: usize,
    source: usize,
    extra: usize,
}
impl CandleColumns {
    pub fn new(table: &Table) -> Option<Self> {
        let column = |key: &str| table.columns.iter().position(|s| s == key);
        Some(Self {
            time: column("time")?,
            open: column("open")?,
            high: column("high")?,
            low: column("low")?,
            close: column("close")?,
            volume: column("volume")?,
            source: column("origin")?,
            extra: column("extra_fields")?,
        })
    }
    pub fn read(&self, row: &[Value], provider: &str) -> Option<Candle> {
        let Self {
            time,
            open,
            high,
            low,
            close,
            volume,
            source,
            extra,
        } = *self;
        match &row[source] {
            Value::Null => (),
            Value::Text(id) if id.is_empty() || id == provider => (),
            _ => return None,
        }
        let fields = match &row[extra] {
            Value::Null => Json::Null,
            Value::Text(s) if s.is_empty() => Json::Null,
            Value::Text(s) => {
                let v: Json = serde_json::from_str(s).ok()?;
                if !v.is_object() {
                    return None;
                }
                v
            }
            _ => return None,
        };
        let Value::Integer(stamp) = row[time] else {
            return None;
        };
        let number = |i: usize| match row[i] {
            Value::Real(v) if v.is_finite() => Some(v),
            _ => None,
        };

        Some(Candle {
            stamp,
            open: number(open)?,
            high: number(high)?,
            low: number(low)?,
            close: number(close)?,
            volume: match row[volume] {
                Value::Null => None,
                _ => Some(number(volume)?),
            },
            fields,
        })
    }
}
