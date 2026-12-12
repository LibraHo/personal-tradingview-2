//! Preserve catalog order when mapping graph outputs back to chart labels.
use super::{Bar, Json, Lines, Point, SumMode, Value};
use indexmap::IndexMap;
use nas_market_indicators::tdx::{Graph, Number, Row};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Catalog {
    nodes: Box<RawValue>,
    indicators: IndexMap<String, Spec>,
}
#[derive(Deserialize)]
struct Spec {
    outputs: IndexMap<String, String>,
    period: Option<String>,
    #[serde(rename = "symbolPattern")]
    symbol_pattern: Option<String>,
}
struct Compiled {
    graph: Graph,
    indicators: IndexMap<String, Spec>,
}

pub(super) struct Program {
    source: &'static Compiled,
    plan: usize,
    name: &'static str,
    spec: &'static Spec,
}
impl Program {
    pub fn find(name: &str) -> Option<Self> {
        static COMPILED: OnceLock<Option<Compiled>> = OnceLock::new();
        let source = COMPILED
            .get_or_init(|| {
                let catalog: Catalog =
                    serde_json::from_str(include_str!("../../../../app/tdx_formulas.json")).ok()?;
                let outputs: Vec<Vec<_>> = catalog
                    .indicators
                    .values()
                    .map(|p| p.outputs.values().collect())
                    .collect();
                let graph = Graph::compile(&serde_json::to_vec(&(catalog.nodes, outputs)).ok()?)?;
                Some(Compiled {
                    graph,
                    indicators: catalog.indicators,
                })
            })
            .as_ref()?;
        let (plan, name, spec) = source.indicators.get_full(name)?;
        Some(Self {
            source,
            plan,
            name,
            spec,
        })
    }

    pub fn unadjusted(&self) -> bool {
        matches!(self.name, "CHIEF_RESONANCE" | "CHIEF_RESONANCE_PANE")
    }

    pub fn select(&self, symbol: &str, period: &str) -> Option<bool> {
        let (market, code) = symbol.split_once('.')?;
        let cn = matches!(market, "SH" | "SZ")
            && code.len() == 6
            && code.bytes().all(|b| b.is_ascii_digit());
        let mainland = cn && code.starts_with(['0', '3', '6']);
        if self
            .spec
            .period
            .as_deref()
            .is_some_and(|value| value != period)
        {
            return None;
        }
        // Defer unmatched instruments to the provider-aware gap/error response.
        let allowed = match self.name {
            "FULAI" => mainland,
            "HAOYUNLAI_WAVE" => {
                cn && (symbol.starts_with("SH.6")
                    || symbol.starts_with("SZ.00")
                    || symbol.starts_with("SZ.30"))
            }
            "HALFDAY_RVOL" | "HOURLY_RVOL" | "DAILY_RVOL" => cn,
            _ if self.unadjusted() => {
                (cn && (symbol.starts_with("SH.6")
                    || symbol.starts_with("SZ.0")
                    || symbol.starts_with("SZ.3")))
                    || (market == "US"
                        && !matches!(code, "SPX" | "NDX" | "DJI" | "RUT" | "VIX")
                        && code.split('.').count() <= 2
                        && code.split('.').all(|part| {
                            part.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                        }))
            }
            _ => self.spec.symbol_pattern.is_none(),
        };
        allowed.then_some(mainland)
    }

    pub fn row(
        &self,
        mainland: bool,
        stamp: i64,
        open: f64,
        bar: Bar,
        turnover: &Value,
        fields: &Json,
    ) -> Option<Row> {
        let amount = match turnover {
            Value::Real(v) if v.is_finite() => {
                if *v > 0. {
                    Number::Float(*v)
                } else {
                    Number::Gap
                }
            }
            Value::Null if !self.unadjusted() => Number::Gap,
            _ => return None,
        };
        let chip = |key: &str| match fields.get(key) {
            Some(Json::Number(n)) => Some(if let Some(i) = n.as_i64() {
                Number::Int(i)
            } else {
                Number::Float(n.as_f64()?)
            }),
            None | Some(Json::Null) if self.name != "INSTITUTION_TREND" => Some(Number::Gap),
            _ => None,
        };
        Some(Row {
            mainland,
            time: Some(stamp as f64),
            values: [
                Number::Float(open),
                Number::Float(bar.high),
                Number::Float(bar.low),
                Number::Float(bar.close),
                Number::Float(bar.volume),
                amount,
                chip("chip_winner_95")?,
                chip("chip_cost_85")?,
            ],
        })
    }

    pub fn run(&self, rows: &[Row], mode: SumMode) -> Option<Lines> {
        let lines = self.source.graph.evaluate(self.plan, rows, mode)?;
        self.spec
            .outputs
            .keys()
            .zip(lines)
            .map(|(key, line)| {
                let points = line
                    .into_iter()
                    .map(|value| {
                        Some(match value {
                            Number::Gap => Point::Gap,
                            Number::Float(v) => Point::Number(v),
                            Number::Int(i) => Point::Integer(i.try_into().ok()?),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some((key.clone(), points))
            })
            .collect()
    }
}
