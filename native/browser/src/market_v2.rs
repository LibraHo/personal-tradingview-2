use crate::scan_panel::{items, string};
use serde_json::{json, Value};

fn gaps(d: &Value) -> Value {
    let rows = items(&d["rows"]);
    let count = d["count"].as_u64().unwrap_or(250).clamp(2, 1000) as usize;
    let threshold = d["threshold"].as_f64().unwrap_or(0.);
    let mut result = Vec::new();
    for i in 1.max(rows.len().saturating_sub(count))..rows.len() {
        let (a, b) = (&rows[i - 1], &rows[i]);
        let (Some(h), Some(l), Some(c), Some(h2), Some(l2)) = (
            a[0].as_f64(),
            a[1].as_f64(),
            a[2].as_f64(),
            b[0].as_f64(),
            b[1].as_f64(),
        ) else {
            continue;
        };
        let up = l2 > h;
        if c <= 0. || (!up && h2 >= l) {
            continue;
        }
        let (lo, hi) = if up { (h, l2) } else { (h2, l) };
        if (hi - lo) * 100. / c < threshold {
            continue;
        }
        let (mut low, mut high, mut end, mut filled) = (lo, hi, rows.len() - 1, false);
        for (j, row) in rows.iter().enumerate().skip(i + 1) {
            let Some(v) = row[up as usize].as_f64() else {
                continue;
            };
            if (up && v <= lo) || (!up && v >= hi) {
                filled = true;
                end = j;
                low = lo;
                high = hi;
                break;
            }
            if up {
                high = high.min(v)
            } else {
                low = low.max(v)
            }
        }
        if !filled || d["show"] == true {
            result.push(json!({"start":i,"end":end,"filled":filled,"up":up,"low":low,"high":high}))
        }
    }
    json!(result)
}
// Percentage points relative to the equal-weight return of each day's
// covered industries. Missing returns must never be filled with zero.
fn rotation_day(column: &Value) -> Value {
    let rows = items(column);
    let values: Vec<_> = rows.iter().filter_map(Value::as_f64).collect();
    let n = values.len();
    if n < 2 { return Value::Null; }
    let mean = values.iter().sum::<f64>() / n as f64;
    let excess: Vec<_> = rows.iter().map(|v| v.as_f64().map(|x| x-mean)).collect();
    let mut leaders: Vec<_> = excess.iter().flatten().copied().filter(|v| *v > 1e-9).collect();
    leaders.sort_by(|a,b| b.total_cmp(a));
    let total = leaders.iter().sum::<f64>();
    let weights: Vec<_> = excess.iter().map(|v| v.map(|x| if x>1e-9 {100.*x/total} else {0.})).collect();
    let top = (total > 0.).then(|| 100.*leaders.iter().take(3).sum::<f64>()/total);
    json!({"mean":mean,"count":n,"above":leaders.len(),"below":excess.iter().flatten().filter(|x| **x < -1e-9).count(),
           "weights":weights,"total":total,"top":top})
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (n>0).then(|| (v[n/2]+v[(n-1)/2])/2.)
}

fn rotation(d: &Value) -> Value {
    let days: Vec<_> = items(&d["columns"]).iter().map(rotation_day).collect();
    let center = |key:&str| median(days.iter().filter(|v| v["top"].is_number()).filter_map(|v| v[key].as_f64()).collect());
    json!({"days":days,"x":center("above"),"y":center("top")})
}

#[test]
fn rotation_handles_missing_flat_and_relative_strength() {
    let result=rotation(&json!({"columns":[[null,1,2,3,4,5,-15],[1,1],[null,2]]}));
    let a=&result["days"][0];
    assert_eq!(a["above"],5);
    assert_eq!(a["below"],1);
    assert_eq!(a["top"],80.);
    assert!(a["weights"][0].is_null());
    assert_eq!(a["weights"][6],0.);
    assert!(result["days"][1]["top"].is_null());
    assert!(result["days"][2].is_null());
    assert_eq!(result["x"],5.);
}

fn ranks(d: &Value) -> Value {
    let mut all = Vec::new();
    for col in items(&d["columns"]) {
        let mut values: Vec<_> = items(col)
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_f64().map(|n| (i, n)))
            .collect();
        values.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        let mut rank = 0;
        let mut result = Vec::new();
        for (i, (idx, value)) in values.iter().enumerate() {
            if i == 0 || *value != values[i - 1].1 {
                rank = i + 1
            }
            result.push((*idx, rank));
        }
        all.push(result)
    }
    json!(all)
}
pub(super) fn quote_digits(symbol: &str) -> i32 {
    if ["SH.5", "SZ.15", "SZ.16", "SZ.18"].iter().any(|prefix| symbol.starts_with(prefix)) { 3 } else { 2 }
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "scenarios" => crate::chart_interaction::scenarios(d).unwrap_or(Value::Null),
        "quote_digits" => json!(quote_digits(string(&d["symbol"]))),
        "annotations" => annotations(d),
        "gaps" => gaps(d),
        "rotation" => rotation(d),
        "ranks" => ranks(d),
        "breadth" => Value::Array(items(&d["columns"]).iter().map(|column|{
            let mut up=0;let mut down=0;let mut flat=0;
            let mut turnover=Vec::new();
            let mut colors=Vec::new();
            for r in items(column){
                let rise=r[0].as_f64();
                if let Some(value)=rise{
                    if value>0.{up+=1}else if value<0.{down+=1}else{flat+=1}
                }
                if let Some(amount)=r[1].as_f64().filter(|v|*v>=0.){turnover.push(amount)}
                let value=rise.unwrap_or(0.);
                let rgb=if value>0.{"216,57,55"}else if value<0.{"0,148,102"}else{"128,139,153"};
                let opacity=if rise.is_none(){0.}else{0.07+0.5*(value.abs()/5.).min(1.).sqrt()};
                colors.push(format!("rgba({rgb},{opacity:.3})"));
            }
            turnover.sort_by(|a,b|b.total_cmp(a));
            let total=turnover.iter().sum::<f64>();
            let share=(total>0. && turnover.len()==items(column).len()).then(||100.*turnover.iter().take(5).sum::<f64>()/total);
            json!({"up":up,"down":down,"flat":flat,"share":share,"colors":colors})
        }).collect()),
        "structures" => structures(d),
        "adhesion" => {
            let values = items(&d["values"]);
            let mut count = 0;
            let ratio = d["ratio"].as_f64().unwrap_or(0.);
            let mut result = Vec::new();
            for (i, v) in values.iter().enumerate() {
                let peak = values[i.saturating_sub(20)..i]
                    .iter()
                    .filter_map(|n| n.as_f64())
                    .fold(0., f64::max);
                count = if peak > 0. && v.as_f64().is_some_and(|n| n <= peak * ratio) {
                    count + 1
                } else {
                    0
                };
                result.push(count);
            }
            json!(result)
        }
        "periods" => {
            let mut selected = items(&d["catalog"])
                .iter()
                .filter(|p| items(&d["selected"]).contains(p))
                .collect::<Vec<_>>();
            if d["all"] == true {
                selected = items(&d["catalog"]).iter().collect()
            }
            json!({"periods":selected,"all":selected.len()==items(&d["catalog"]).len()})
        }
        "order" => {
            let ids = items(&d["ids"]);
            let mut order: Vec<_> = (0..ids.len()).collect();
            if let (Some(a), Some(b)) = (
                ids.iter().position(|i| i == &d["from"]),
                ids.iter().position(|i| i == &d["to"]),
            ) {
                let n = order.remove(a);
                order.insert(b, n);
            }
            json!(order)
        }
        _ => Value::Null,
    }
}
#[no_mangle]
pub extern "C" fn v2_macd_trial(
    price: f64,
    fast: f64,
    slow: f64,
    dea: f64,
    f: f64,
    s: f64,
    signal: f64,
) -> *const f64 {
    let (a, b, k) = (2. / (1. + f), 2. / (1. + s), 2. / (1. + signal));
    let critical = if a != b && k != 1. {
        (dea - (1. - a) * fast + (1. - b) * slow) / (a - b)
    } else {
        f64::NAN
    };
    let (fast, slow) = (fast + a * (price - fast), slow + b * (price - slow));
    let dif = fast - slow;
    let dea = dea + k * (dif - dea);
    thread_local! {static OUT:std::cell::Cell<[f64;6]>=const{std::cell::Cell::new([0.;6])};}
    OUT.with(|out| {
        out.set([fast, slow, dif, dea, dif - dea, critical]);
        out.as_ptr().cast()
    })
}
#[no_mangle]
pub extern "C" fn v2_macd_upper(small: u32, large: u32) -> bool {
    small > 0 && small < large && matches!(large, 5 | 15 | 30 | 60 | 120 | 240 | 1440)
}

fn structures(d: &Value) -> Value {
    let rows = items(&d["rows"]);
    let n = d["n"].as_u64().unwrap_or(2).clamp(1, 1000) as usize;
    let mut events = Vec::new();
    let dif = |j: usize| rows[j][3].as_f64().unwrap_or_default();
    for (side, title, price) in [(1., "顶", 1), (-1., "底", 2)] {
        let value = |j: usize| side * rows[j][price].as_f64().unwrap_or_default();
        let mut active: Option<usize> = None;
        let mut previous: Option<usize> = None;
        let mut dull = false;
        let mut chain = 0;
        for k in 0..rows.len() {
            let i = &rows[k][0];
            let event = |label: String| json!({"label":label,"side":side,"big":d["big"],"i":i});
            if active.is_some_and(|a| side * (dif(k) - dif(a)) >= 0.) {
                events.push(event(format!("{title}背离失效")));
                active = None;
                chain = 0;
            }
            if let Some(p) = previous {
                let weak = side * (dif(k) - dif(p)) < 0.;
                if value(k) > value(p) && weak && !dull {
                    events.push(event(format!("{title}部钝化")));
                    dull = true;
                } else if dull && !weak {
                    events.push(event(format!("{title}部钝化消失")));
                    dull = false;
                }
            }
            if k < 2 * n {
                continue;
            }
            let j = k - n;
            if (j - n..=k).any(|v| v != j && value(v) >= value(j)) {
                continue;
            }
            let mut pivot = event(format!("局部{title}"));
            pivot["peak"] = rows[j][0].clone();
            events.push(pivot);
            if let Some(p) =
                previous.filter(|&p| value(j) > value(p) && side * (dif(j) - dif(p)) < 0.)
            {
                chain += 1;
                let prefix = if chain > 1 {
                    format!("连续{chain}次")
                } else {
                    String::new()
                };
                let mut e = event(format!("{prefix}{title}背离"));
                e["peak"] = rows[j][0].clone();
                e["from"] = rows[p][0].clone();
                e["fromPrice"] = json!(side * value(p));
                e["peakPrice"] = json!(side * value(j));
                events.push(e);
                active = Some(p);
            } else {
                chain = 0
            }
            previous = Some(j);
            dull = false;
        }
    }
    Value::Array(events)
}

// The chart uses exchange dates and bar-end stamps from OpenD. Never place
// a lunch-break or overnight execution onto the next available candle.
fn annotations(d: &Value) -> Value {
    let bars=items(&d["bars"]);
    let step=d["step"].as_i64().unwrap_or_default();
    let mut separators=Vec::new();
    for (i,pair) in bars.windows(2).enumerate() {
        let day=pair[0][1]!=pair[1][1];
        // End-labelled 11:30 belongs to the first block. A missing bar
        // within a block must not create a new vertical guide.
        let block=|bar:&Value| {
            let minute=bar[3].as_i64().unwrap_or_else(||
                (bar[0].as_i64().unwrap_or(0)/60+480).rem_euclid(1440));
            let start=minute-if bar[2]=="end" {step/60} else {0};
            if d["us"]==true { (start-570).div_euclid(120) }
            else { i64::from(start>=780) }
        };
        if day || (step<=7200 && block(&pair[0])!=block(&pair[1])) {
            separators.push(json!([i+1,day]));
        }
    }
    let mut markers=std::collections::BTreeMap::new();
    for (index,fill) in items(&d["fills"]).iter().enumerate() {
        let Some(t)=fill[0].as_i64() else {continue};
        let i=if step==86400 {
            bars.iter().position(|bar| bar[1]==fill[2])
        } else {
            let end=bars.first().is_some_and(|b| b[2]=="end");
            let pos=bars.partition_point(|bar|bar[0].as_i64().is_some_and(|stamp|if end {stamp<t} else {stamp<=t}));
            if end {Some(pos)} else {pos.checked_sub(1)}
        };
        let Some(bar)=i.and_then(|i|bars.get(i)) else {continue};
        let Some(stamp)=bar[0].as_i64() else {continue};
        if bar[1]!=fill[2] || (step<86400 && (stamp-t).abs()>step) {continue}
        let direction=match string(&fill[1]) {
            "BUY" | "BUY_BACK" => 1u8,
            "SELL" | "SELL_SHORT" => 2,
            _ => continue,
        };
        let (mask,indices)=markers.entry(stamp).or_insert((0u8,Vec::new()));
        *mask |= direction;
        indices.push(index);
    }
    let groups:Vec<_>=markers.into_iter().map(|(stamp,(mask,mut indices))|{
        indices.sort_by_key(|&i| d["fills"][i][0].as_i64());
        (stamp,match mask {1=>"B",2=>"S",_=>"T"},indices)
    }).collect();
    json!({"separators":separators,"groups":groups})
}

#[cfg(test)]
mod annotation_tests {
    use super::*;
    #[test]
    fn price_digits() {
        assert_eq!(quote_digits("SH.510300"), 3);
        assert_eq!(quote_digits("SZ.159915"), 3);
        assert_eq!(quote_digits("SZ.000636"), 2);
        assert_eq!(quote_digits("US.QQQ"), 2);
    }
    #[test]
    fn execution_details() {
        let mut data=json!({"step":300,"bars":[[300,"a","start"],[600,"a","start"]],
          "fills":[[610,"SELL","a"],[450,"BUY","a"],[310,"SELL","a"],[460,"BUY_BACK","a"],[700,"UNKNOWN","a"]]});
        assert_eq!(annotations(&data)["groups"],json!([[300,"T",[2,1,3]],[600,"S",[0]]]));
        data["step"]=json!(86400);
        data["bars"]=json!([[1,"a","end"]]);
        assert_eq!(annotations(&data)["groups"],json!([[1,"T",[2,1,3,0]]]));
    }
    #[test]
    fn intraday_boundaries() {
        let data=json!({"step":300,"bars":[[300,"a","end"],[600,"a","end"],[6300,"a","end",785],[86700,"b","end"]],
          "fills":[[301,"BUY","a"],[600,"BUY","a"],[700,"SELL","a"],[86450,"SELL","b"]]});
        let sparse=json!({"step":300,"bars":[[1,"a","end",580],[2,"a","end",610],[3,"a","end",690],[4,"a","end",785],[5,"b","end",575]]});
        assert_eq!(annotations(&sparse)["separators"],json!([[3,false],[4,true]]));
        let us=json!({"step":300,"us":true,"bars":[[1,"a","end",690],[2,"a","end",695],[3,"a","end",810],[4,"a","end",815]]});
        assert_eq!(annotations(&us)["separators"],json!([[1,false],[3,false]]));
        let got=annotations(&data);
        assert_eq!(got["groups"],json!([[600,"B",[0,1]],[86700,"S",[3]]]));
        assert_eq!(got["separators"],json!([[2,false],[3,true]]));
    }
}
