use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

// Account currency in ten-thousandths. Only fills are persisted, balances are replayed.
const SCALE: i64 = 10_000;
fn initial(d: &Value) -> Result<i64, &'static str> {
    let n = d
        .get("initial")
        .map_or(Some(100_000), Value::as_i64)
        .filter(|n| (1..=1_000_000_000).contains(n))
        .ok_or("初始资金须为 1 至 10 亿的整数")?;
    Ok(n * SCALE)
}
fn one() -> i64 {
    1
}
fn instrument(symbol: &str, cn: bool) -> Result<bool, &'static str> {
    let (venue, code) = symbol.split_once('.').ok_or("无效证券代码")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if cn && matches!(venue, "SH" | "SZ") && digits(code) && matches!(code.len(), 6 | 8) {
        return Ok(code.len() == 8);
    }
    if !cn && venue == "US" && code.is_ascii() {
        let stock = |v: &str| {
            (1..=16).contains(&v.len())
                && v.as_bytes()[0].is_ascii_uppercase()
                && v.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        };
        if code.rfind(['C', 'P']).is_some_and(|i| {
            i >= 7
                && stock(&code[..i - 6])
                && digits(&code[i - 6..i])
                && digits(&code[i + 1..])
                && code.len() - i <= 11
        }) {
            return Ok(true);
        }
        if stock(code) {
            return Ok(false);
        }
    }
    Err("证券代码与账户市场不匹配，期权请填写完整合约代码")
}

fn chain(d: &Value) -> Result<Value, &'static str> {
    let cn = d["market"] == "CN";
    let search = d["search"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reference = d["reference"].as_f64().filter(|v| v.is_finite() && *v > 0.);
    let mut levels: BTreeMap<u64, [Vec<&str>; 2]> = BTreeMap::new();
    for item in d["contracts"].as_array().ok_or("未读取到期权合约列表")? {
        let Some(code) = item["code"].as_str() else {
            continue;
        };
        let Some(strike) = item["strike"].as_f64().filter(|n| n.is_finite() && *n > 0.) else {
            continue;
        };
        let side = match item["side"].as_str() {
            Some("CALL") => 0,
            Some("PUT") => 1,
            _ => continue,
        };
        if instrument(code, cn) != Ok(true)
            || (!code.contains(&search)
                && !strike.to_string().contains(&search)
                && !format!("{:.2}", (strike * 100.).round() / 100.).contains(&search))
        {
            continue;
        }
        let group = &mut levels.entry(strike.to_bits()).or_default()[side];
        if !group.contains(&code) {
            group.push(code);
        }
    }
    let nearest = reference.and_then(|price| {
        levels
            .keys()
            .min_by(|a, b| {
                (f64::from_bits(**a) - price)
                    .abs()
                    .total_cmp(&(f64::from_bits(**b) - price).abs())
            })
            .copied()
    });
    let rows=levels.into_iter().map(|(key,[calls,puts])|
        json!({"strike":f64::from_bits(key),"calls":calls,"puts":puts,"nearest":Some(key)==nearest})
    ).collect::<Vec<_>>();
    Ok(json!({"rows":rows}))
}

fn plan(d: &Value) -> Result<Value, &'static str> {
    initial(d)?;
    if d["account"] == true {
        return Ok(json!({}));
    }
    let symbol = d["symbol"].as_str().unwrap_or("");
    let option = instrument(symbol, d["market"] == "CN")?;
    if option != (d["option"] == true) {
        return Err("请核对正股或期权类型及代码");
    }
    if option
        && !d["multiplier"]
            .as_i64()
            .is_some_and(|v| (1..=1_000_000).contains(&v))
    {
        return Err("请核对合约乘数");
    }
    if option && symbol.starts_with("US.") {
        // US codes end in YYMMDD, the right and a strike in thousandths.
        let right = symbol.rfind(['C', 'P']).ok_or("缺少期权方向")?;
        if d["owner"]
            .as_str()
            .is_some_and(|s| s != &symbol[..right - 6])
        {
            return Err("期权与正股代码不匹配");
        }
        if d["side"]
            .as_str()
            .is_some_and(|s| s != &symbol[right..right + 1])
        {
            return Err("请核对 Call 和 Put 的方向");
        }
    }
    let Some(rows) = d["bars"].as_array() else {
        return Ok(json!({"option":option}));
    };
    let mut times = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(t) = row["time"]
            .as_f64()
            .filter(|t| *t > 0.0 && t.fract() == 0.0)
        else {
            continue;
        };
        if ["open", "close", "high", "low"]
            .iter()
            .all(|k| row[*k].as_f64().is_some_and(|v| v > 0.0))
            && row.get("session").is_none_or(|s| s == "regular")
            && row.get("symbol").is_none_or(|s| s == &d["symbol"])
        {
            times.insert(t as i64, i);
        }
    }
    if let Some(clock) = d["clock"].as_array() {
        // Preserve gaps. A previous close can remain on the chart, but only
        // a bar at this exact instant is eligible for a simulated fill.
        let (ticks, indices): (Vec<_>, Vec<_>) = times.into_iter().unzip();
        let mut frames = Vec::with_capacity(clock.len());
        let mut matched = false;
        for value in clock {
            let t = value.as_i64().ok_or("回放时间无效")?;
            let count = ticks.partition_point(|x| *x <= t);
            let exact = count > 0 && ticks[count - 1] == t;
            matched |= exact;
            frames.push((count, exact));
        }
        if !matched {
            return Err("合约与正股没有重叠行情，请检查日期和周期");
        }
        return Ok(json!({"indices":indices,"frames":frames}));
    }
    let indices = times.into_values().collect::<Vec<_>>();
    let n = indices.len();
    if n == 0 {
        return Err("所选周期没有可用的 K 线，请换周期、日期或检查行情权限");
    }
    let quiz = d["quiz"] == true;
    let start = if quiz {
        if n < 40 {
            return Err("随机测验至少需要 40 根 K 线，请缩短周期或扩大日期范围");
        }
        30 + d["seed"].as_u64().unwrap_or(0) as usize % (n - 39)
    } else {
        1
    };
    Ok(json!({"indices":indices,"start":start,"end":if quiz{start+10}else{n}}))
}

const MAX: i64 = 9_000_000_000_000_000;
fn usd(n: i64) -> f64 {
    n as f64 / SCALE as f64
}

#[derive(Serialize, Deserialize)]
struct Fill {
    symbol: String,
    buy: bool,
    qty: i64,
    ticks: i64,
    time: i64,
    #[serde(default = "one")]
    multiplier: i64,
}
#[derive(Default)]
struct Position {
    qty: i64,
    cost: i64,
    multiplier: i64,
}
struct Book {
    cn: bool,
    cash: i64,
    positions: BTreeMap<String, Position>,
}

impl Book {
    fn apply(&mut self, f: &Fill) -> Result<(), &'static str> {
        let option = instrument(&f.symbol, self.cn)?;
        if !(1..=1_000_000).contains(&f.multiplier) || (!option && f.multiplier != 1) {
            return Err("合约乘数无效");
        }
        if !(1..=1_000_000).contains(&f.qty) || f.time <= 0 {
            return Err("每笔请输入 1 至 100 万整股");
        }
        let amount = f
            .ticks
            .checked_mul(f.qty)
            .and_then(|v| v.checked_mul(f.multiplier))
            .filter(|v| (1..=MAX).contains(v))
            .ok_or("成交金额无效")?;
        let p = self.positions.entry(f.symbol.clone()).or_default();
        if p.qty != 0 && f.multiplier != p.multiplier {
            return Err("同一合约乘数不一致");
        }
        p.multiplier = f.multiplier;
        if f.buy {
            if amount > self.cash {
                return Err("可用资金不足");
            }
            if p.cost > MAX - amount || p.qty > MAX - f.qty {
                return Err("持仓超过上限");
            }
            self.cash -= amount;
            p.qty += f.qty;
            p.cost += amount;
        } else {
            if f.qty > p.qty {
                return Err("可卖股数不足");
            }
            if self.cash > MAX - amount {
                return Err("余额超过上限");
            }
            self.cash += amount;
            p.cost -= ((p.cost as i128 * f.qty as i128 + p.qty as i128 / 2) / p.qty as i128) as i64;
            p.qty -= f.qty;
            if p.qty == 0 {
                self.positions.remove(&f.symbol);
            }
        }
        Ok(())
    }
}

fn run(d: &Value) -> Result<Value, &'static str> {
    let capital = initial(d)?;
    let mut book = Book {
        cn: d["market"] == "CN",
        cash: capital,
        positions: BTreeMap::new(),
    };
    let mut fills: Vec<Fill> =
        serde_json::from_str(d["ledger"].as_str().ok_or("无法读取模拟记录")?)
            .map_err(|_| "模拟记录损坏")?;
    for f in &fills {
        book.apply(f).map_err(|_| "模拟记录无效")?;
    }
    let price = |s: &str| {
        let q = &d["quotes"][s];
        if d["fresh"] != true || q["symbol"] != s {
            return None;
        }
        let ticks = (q["price"].as_f64()? * SCALE as f64).round() as i64;
        (1..=MAX).contains(&ticks).then_some(ticks)
    };
    let symbol = d["symbol"].as_str().unwrap_or("");
    let ticks = price(symbol);
    let mut ledger = None;
    if !d["buy"].is_null() {
        fills.push(Fill {
            symbol: symbol.into(),
            multiplier: d
                .get("multiplier")
                .map_or(Some(1), Value::as_i64)
                .ok_or("乘数无效")?,
            buy: d["buy"].as_bool().ok_or("方向无效")?,
            qty: d["qty"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
            ticks: ticks.ok_or("请等待有效快照")?,
            time: d["time"].as_i64().unwrap_or(0),
        });
        book.apply(fills.last().unwrap())?;
        ledger = Some(serde_json::to_string(&fills).unwrap());
    }
    let mut equity = Some(usd(book.cash));
    let mut realized = usd(book.cash - capital);
    let mut rows = vec![];
    for (s, p) in &book.positions {
        let mark = price(s).map(usd);
        let units = p.qty as f64 * p.multiplier as f64;
        let pnl = mark.map(|v| v * units - usd(p.cost));
        equity = equity.zip(mark).map(|(e, v)| e + v * units);
        realized += usd(p.cost);
        rows.push(json!({"symbol":s,"option":instrument(s,book.cn)?,"qty":p.qty,"average":usd(p.cost)/units,"multiplier":p.multiplier,"mark":mark,"pnl":pnl}));
    }
    let stocks = book
        .positions
        .keys()
        .filter(|s| instrument(s, book.cn) == Ok(false))
        .collect::<Vec<_>>();
    let contracts = book
        .positions
        .keys()
        .filter(|s| instrument(s, book.cn) == Ok(true))
        .collect::<Vec<_>>();
    let recent=fills.iter().rev().take(50).map(|f|json!({"symbol":f.symbol,"qty":f.qty,"multiplier":f.multiplier,"price":usd(f.ticks),"buy":f.buy,"time":f.time})).collect::<Vec<_>>();
    Ok(
        json!({"stocks":stocks,"contracts":contracts,"ledger":ledger,"cash":usd(book.cash),"equity":equity,"realized":realized,"profit":equity.map(|e|e-usd(capital)),"positions":rows,"price":ticks.map(usd),"recent":recent}),
    )
}
// Only possible standard contract codes. The host verifies each against real bars.
fn candidates(d: &Value) -> Result<Value, &'static str> {
    let owner = d["owner"].as_str().unwrap_or("");
    if instrument(owner, false)? || !owner.starts_with("US.") {
        return Err("请输入美股标的");
    }
    let day = chrono::NaiveDate::parse_from_str(d["expiry"].as_str().unwrap_or(""), "%Y-%m-%d")
        .map_err(|_| "请填写到期日")?;
    let raw = d["strike"].as_str().unwrap_or("").trim();
    let (whole, part) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || part.len() > 3
        || !whole
            .bytes()
            .chain(part.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("请核对行权价");
    }
    let units = format!("{whole}{part:0<3}")
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=9_999_999_999).contains(n))
        .ok_or("请输入正数行权价")?;
    let prefix = format!("{owner}{}", day.format("%y%m%d"));
    Ok(json!({"items":[
        {"code":format!("{prefix}C{units}"),"side":"CALL","strike":units as f64/1000.},
        {"code":format!("{prefix}P{units}"),"side":"PUT","strike":units as f64/1000.}
    ]}))
}
pub(super) fn view(d: &Value) -> Value {
    (if d["candidates"] == true {
        candidates(d)
    } else if d["chain"] == true {
        chain(d)
    } else if d["plan"] == true {
        plan(d)
    } else {
        run(d)
    })
    .unwrap_or_else(|error| json!({"error":error}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn order(ledger: &Value, buy: bool, qty: &str, price: f64) -> Value {
        view(
            &json!({"ledger":ledger,"buy":buy,"qty":qty,"time":123,"symbol":"US.AAPL","fresh":true,"quotes":{"US.AAPL":{"symbol":"US.AAPL","price":price}}}),
        )
    }
    #[test]
    fn replay_and_close() {
        let a = order(&json!("[]"), true, "2", 100.);
        let b = order(&a["ledger"], true, "2", 120.);
        let c = order(&b["ledger"], false, "1", 115.);
        assert_eq!(c["realized"], 5.);
        assert_eq!(c["positions"][0]["pnl"], 15.);
        assert_eq!(c["profit"], 20.);
        let missing = view(&json!({"ledger":c["ledger"]}));
        assert!(missing["equity"].is_null());
        let d = order(&c["ledger"], false, "3", 105.);
        assert_eq!(d["cash"], 99990.);
        assert_eq!(d["positions"], json!([]));
        assert_eq!(d["realized"], -10.);
    }
    #[test]
    fn contracts_and_quiz() {
        for (m, s, k) in [
            ("US", "US.AAPL270115C200000", 100),
            ("CN", "SH.10000001", 10000),
            ("CN", "SZ.000001", 1),
        ] {
            let mut d = json!({"market":m,"initial":30000,"multiplier":k,"symbol":s,"ledger":"[]","qty":"1","time":10,"buy":true,"fresh":true,"quotes":{s:{"symbol":s,"price":2}}});
            let b = run(&d).unwrap();
            assert_eq!(b["cash"], (30000 - 2 * k) as f64);
            d["ledger"] = b["ledger"].clone();
            d["buy"] = json!(false);
            d["quotes"][s]["price"] = json!(3);
            assert_eq!(run(&d).unwrap()["realized"], k as f64);
        }
        let bars = (1..=90)
            .rev()
            .map(|i| json!({"time":i,"open":1,"close":2,"high":2,"low":1}))
            .collect::<Vec<_>>();
        let p = plan(&json!({"symbol":"US.QQQ","quiz":true,"seed":50,"bars":bars})).unwrap();
        assert_eq!(p["start"], 80);
        assert_eq!(p["end"], 90);
        assert_eq!(p["indices"][0], 89);
    }
    #[test]
    fn rejects_invalid_trades() {
        assert!(plan(&json!({"symbol":"US.AAPL","bars":[{"time":1,"session":"pre","open":10,"close":10,"high":10,"low":10}]})).is_err());
        assert!(instrument("US.AAPL", true).is_err());
        assert!(instrument("SH.600000", false).is_err());
        for (buy, qty, price) in [
            (true, "1.5", 1.),
            (true, "0", 2.),
            (true, "1", 0.),
            (true, "1001", 100.),
            (false, "1", 1.),
        ] {
            assert!(order(&json!("[]"), buy, qty, price)["error"].is_string());
        }
        assert!(order(&json!("broken"), true, "1", 1.)["error"].is_string());
    }
}
