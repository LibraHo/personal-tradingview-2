//! Single-period browser scans. Only transport numerical series once per
//! distinct operand. The server and this module share Comparison semantics.
use crate::comparison::Comparison;
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap};

#[derive(Clone, Copy)]
enum Source {
    Constant(f64),
    Series(usize, bool),
}
struct Rule {
    left: Source,
    right: Source,
    op: Option<Comparison>,
}
#[derive(Default)]
struct Scan {
    input: Vec<u8>,
    output: Vec<u8>,
    columns: Vec<Vec<f64>>,
    rules: Vec<Rule>,
    len: usize,
}
thread_local! {static SCAN:RefCell<Scan>=RefCell::default();}

const PARAMS: &str = "周期参数须为 1–500 的整数，标准差倍数须为正数";

impl Scan {
    fn respond(&mut self, result: Result<Value, &str>) -> *const u8 {
        self.output.clear();
        let payload = result.unwrap_or_else(|error| json!({"error":error}));
        serde_json::to_writer(&mut self.output, &payload).unwrap();
        self.output.as_ptr()
    }

    fn prepare(&mut self, count: usize) -> Result<Value, &'static str> {
        self.rules.clear();
        self.columns.clear();
        self.len = count;
        let data: Value = serde_json::from_slice(&self.input).map_err(|_| PARAMS)?;
        let rules = data["rules"]
            .as_array()
            .filter(|r| !r.is_empty())
            .ok_or("请添加条件")?;
        let mut cache = HashMap::new();
        let mut sources = Vec::new();
        let mut operand = |o: &Value| -> Result<Source, &'static str> {
            let key = o.to_string();
            if let Some(value) = cache.get(&key) {
                return Ok(*value);
            }
            let name = o["name"].as_str().ok_or(PARAMS)?;
            let line = o["line"].as_str().unwrap_or_default();
            if !data["catalog"]
                .as_array()
                .is_some_and(|names| names.iter().any(|n| n == name))
            {
                return Err(PARAMS);
            }
            for (k, v) in o["params"].as_object().ok_or(PARAMS)? {
                let n = v.as_f64().ok_or(PARAMS)?;
                if !(n > 0. && n <= 500.) || (k != "stddev" && n.fract() != 0.) {
                    return Err(PARAMS);
                }
            }
            let result = if name == "NUMBER" {
                Source::Constant(o["value"].as_f64().ok_or("比较数值无效")?)
            } else {
                let index = sources.len();
                let score = name == "SIXPULSE" && matches!(line, "REDS" | "GREENS");
                let mut request =
                    json!({"name":name,"line":if score {"SCORE"}else{line},"params":o["params"]});
                if name == "MACD" {
                    if let Some((side, state)) = match line {
                        "顶背离" => Some(("top", "divergence")),
                        "底背离" => Some(("bottom", "divergence")),
                        "顶部钝化" => Some(("top", "dull")),
                        "底部钝化" => Some(("bottom", "dull")),
                        "顶部结构" => Some(("top", "formed")),
                        "底部结构" => Some(("bottom", "formed")),
                        "顶部钝化消失" => Some(("top", "cleared")),
                        "底部钝化消失" => Some(("bottom", "cleared")),
                        _ => None,
                    } {
                        request["side"] = json!(side);
                        request["state"] = json!(state);
                    }
                }
                sources.push(request);
                self.columns.push(vec![f64::NAN; count]);
                Source::Series(index, score && line == "GREENS")
            };
            cache.insert(key, result);
            Ok(result)
        };
        for rule in rules {
            self.rules.push(Rule {
                left: operand(&rule["left"])?,
                right: operand(&rule["right"])?,
                op: Comparison::parse(rule["op"].as_str().unwrap_or_default()),
            });
        }
        Ok(json!({"sources":sources}))
    }

    fn value(&self, source: Source, i: usize) -> Option<f64> {
        match source {
            Source::Constant(v) => Some(v),
            Source::Series(column, invert) => {
                let v = self.columns[column][i];
                v.is_finite().then_some(if invert { 6. - v } else { v })
            }
        }
    }

    fn search(&self, all: bool, lookback: usize, live: bool) -> Result<Value, &'static str> {
        // A following candle confirms completion, including weekly sessions.
        let end = self
            .len
            .checked_sub(if live { 1 } else { 2 })
            .filter(|i| *i >= 1)
            .ok_or("完整 K 线不足")?;
        let mut available = false;
        let mut row = Vec::with_capacity(self.rules.len());
        for i in (1..=end).rev().take(lookback) {
            row.clear();
            let (mut valid, mut matched) = (all, all);
            for rule in &self.rules {
                let x = self.value(rule.left, i);
                let y = self.value(rule.right, i);
                let current = x.zip(y);
                let previous = self
                    .value(rule.left, i - 1)
                    .zip(self.value(rule.right, i - 1));
                let result = match rule.op {
                    Some(op) => op.evaluate(current, previous),
                    None => current.map(|_| false),
                };
                if all {
                    valid &= result.is_some();
                    matched &= result == Some(true);
                } else {
                    valid |= result.is_some();
                    matched |= result == Some(true);
                }
                row.push((x, y, result));
            }
            available |= valid;
            if valid && matched {
                let checks=row.iter().map(|(x,y,r)|json!({"ok":r==&Some(true),"valid":r.is_some(),"left":x,"right":y})).collect::<Vec<_>>();
                return Ok(json!({"match":true,"index":i,"checks":checks}));
            }
        }
        if !available {
            return Err("指标预热数据不足");
        }
        Ok(json!({"match":false,"index":end,"checks":[]}))
    }
}

#[no_mangle]
pub extern "C" fn local_scan_input(size: usize) -> *mut u8 {
    SCAN.with_borrow_mut(|s| {
        s.input.resize(size, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn local_scan_prepare(count: usize) -> *const u8 {
    SCAN.with_borrow_mut(|s| {
        let result = s.prepare(count);
        s.respond(result)
    })
}
#[no_mangle]
pub extern "C" fn local_scan_column(index: usize) -> *mut f64 {
    SCAN.with_borrow_mut(|s| s.columns[index].as_mut_ptr())
}
#[no_mangle]
pub extern "C" fn local_scan_search(all: bool, lookback: usize, live: bool) -> *const u8 {
    SCAN.with_borrow_mut(|s| {
        let result = s.search(all, lookback, live);
        s.respond(result)
    })
}
#[no_mangle]
pub extern "C" fn local_scan_size() -> usize {
    SCAN.with_borrow(|s| s.output.len())
}
