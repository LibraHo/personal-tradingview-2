//! Compile the shared TongdaXin dependency graph once and evaluate only the selected outputs.
#[cfg(target_arch = "wasm32")]
mod browser;
mod evaluate;
mod value;
use crate::SumMode;
use serde_json::value::RawValue;
use std::collections::HashMap;
pub use value::Number;

pub const INPUTS: [&str; 8] = [
    "open",
    "high",
    "low",
    "close",
    "volume",
    "turnover",
    "chip_winner_95",
    "chip_cost_85",
];
#[derive(Clone, Copy)]
enum Argument {
    Column(usize),
    Constant(Number),
}
#[derive(Clone, Copy, PartialEq)]
enum Op {
    Ma,
    Sum,
    Hhv,
    Llv,
    Smooth,
    Dma,
    Ref,
    Filter,
    Latch,
    Barscount,
    CnVolume,
    DateGate,
    Available,
    Ratio,
    If,
    Cross,
    Div,
    Add,
    Sub,
    Mul,
    Max,
    Min,
    Abs,
    Ceil,
    Mod,
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
    And,
    Or,
    Not,
}
impl Op {
    fn parse(name: &str) -> Option<Self> {
        use Op::*;
        Some(match name {
            "ma" => Ma,
            "sum" => Sum,
            "hhv" => Hhv,
            "llv" => Llv,
            "smooth" => Smooth,
            "dma" => Dma,
            "ref" => Ref,
            "filter" => Filter,
            "latch" => Latch,
            "barscount" => Barscount,
            "cn_volume" => CnVolume,
            "date_gate" => DateGate,
            "available" => Available,
            "session_volume_ratio" => Ratio,
            "if" => If,
            "cross" => Cross,
            "div" => Div,
            "add" => Add,
            "sub" => Sub,
            "mul" => Mul,
            "max" => Max,
            "min" => Min,
            "abs" => Abs,
            "ceil" => Ceil,
            "mod" => Mod,
            "gt" => Gt,
            "ge" => Ge,
            "lt" => Lt,
            "le" => Le,
            "eq" => Eq,
            "and" => And,
            "or" => Or,
            "not" => Not,
            _ => return None,
        })
    }
}

struct Node {
    op: Op,
    args: Vec<Argument>,
}
struct Plan {
    steps: Vec<(usize, Vec<usize>)>,
    inputs: Vec<usize>,
    outputs: Vec<Argument>,
}
pub struct Graph {
    nodes: Vec<Node>,
    plans: Vec<Plan>,
}
#[derive(Clone, Copy)]
pub struct Row {
    pub values: [Number; 8],
    pub time: Option<f64>,
    pub mainland: bool,
}

// JSON decimals use the platform-independent, correctly rounded Rust float parser.
// The scanner distinguishes integer seeds from floating seeds in its serialized results.
fn argument(raw: &RawValue, names: &HashMap<String, usize>) -> Option<Argument> {
    let token = raw.get();
    if token == "null" {
        return Some(Argument::Constant(Number::Gap));
    }
    if token.starts_with('"') {
        let name: String = serde_json::from_str(token).ok()?;
        return names.get(&name).copied().map(Argument::Column);
    }
    let value = if let Ok(i) = token.parse::<i64>() {
        Number::Int(i)
    } else {
        Number::Float(token.parse().ok()?)
    };
    Some(Argument::Constant(value))
}

impl Graph {
    pub fn compile(source: &[u8]) -> Option<Self> {
        let (definitions, outputs): (
            Vec<(String, String, Vec<Box<RawValue>>)>,
            Vec<Vec<Box<RawValue>>>,
        ) = serde_json::from_slice(source).ok()?;
        let mut names: HashMap<_, _> = INPUTS
            .iter()
            .enumerate()
            .map(|(i, key)| (key.to_string(), i))
            .collect();
        let mut nodes = Vec::with_capacity(definitions.len());
        for (name, op, args) in definitions {
            let op = Op::parse(&op)?;
            let args = args
                .iter()
                .map(|x| argument(x, &names))
                .collect::<Option<Vec<_>>>()?;
            let arity = match op {
                Op::Barscount | Op::CnVolume | Op::DateGate => 0,
                Op::Available | Op::Abs | Op::Ceil | Op::Not => 1,
                Op::If => 3,
                _ => 2,
            };
            if args.len() < arity {
                return None;
            }
            if matches!(
                op,
                Op::Ma | Op::Sum | Op::Hhv | Op::Llv | Op::Filter | Op::Ref | Op::Ratio
            ) && !matches!(args[1],Argument::Constant(Number::Int(n)) if (1..=100_000).contains(&n) || (op==Op::Ref && n==0))
            {
                return None;
            }
            if names.insert(name, nodes.len() + INPUTS.len()).is_some() {
                return None;
            }
            nodes.push(Node { op, args });
        }
        let mut plans = Vec::new();
        for keys in outputs {
            let outputs = keys
                .iter()
                .map(|v| argument(v, &names))
                .collect::<Option<Vec<_>>>()?;
            // The first reference encountered in reverse is the last reader in the forward pass.
            // Release that buffer after the step, keeping any published output through the end.
            let mut needed = vec![false; names.len()];
            for arg in &outputs {
                if let Argument::Column(i) = arg {
                    needed[*i] = true;
                }
            }
            let mut steps = Vec::new();
            for (i, node) in nodes.iter().enumerate().rev() {
                if !needed[INPUTS.len() + i] {
                    continue;
                }
                let mut release = Vec::new();
                for arg in &node.args {
                    if let Argument::Column(k) = arg {
                        if !needed[*k] {
                            release.push(*k);
                            needed[*k] = true;
                        }
                    }
                }
                steps.push((i, release));
            }
            steps.reverse();
            let inputs = (0..INPUTS.len()).filter(|&i| needed[i]).collect();
            plans.push(Plan {
                steps,
                inputs,
                outputs,
            });
        }
        Some(Self { nodes, plans })
    }
    pub fn evaluate(&self, plan: usize, rows: &[Row], mode: SumMode) -> Option<Vec<Vec<Number>>> {
        let plan = self.plans.get(plan)?;
        let browser = matches!(mode, SumMode::Browser);
        let mut columns = vec![Vec::new(); INPUTS.len() + self.nodes.len()];
        for &input in &plan.inputs {
            columns[input] = rows.iter().map(|r| r.values[input]).collect();
        }
        for (index, release) in &plan.steps {
            let result = evaluate::node(&self.nodes[*index], rows, &columns, mode)?;
            for &i in release {
                columns[i] = Vec::new();
            }
            columns[*index + INPUTS.len()] = result;
        }
        Some(
            plan.outputs
                .iter()
                .map(|arg| match arg {
                    Argument::Column(i) => columns[*i].clone(),
                    Argument::Constant(n) => vec![constant(*n, browser); rows.len()],
                })
                .collect(),
        )
    }
}

fn constant(n: Number, browser: bool) -> Number {
    if browser && n.present() {
        Number::Float(n.number())
    } else {
        n
    }
}
