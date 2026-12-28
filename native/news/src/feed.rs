use super::Args;
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
};

pub struct Snapshot {
    pub data: Value,
}

fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn date(s: &str) -> Option<String> {
    NaiveDate::parse_from_str(s, "%Y/%m/%d")
        .ok()
        .map(|d| d.to_string())
}
fn contains_any(title: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| title.contains(t))
}

fn topic(kind: &str, title: &str) -> (&'static str, bool) {
    if kind == "EARNINGS" {
        return ("财报", true);
    }
    if contains_any(
        title,
        &[
            "调查通知",
            "立案",
            "火情",
            "起火",
            "处罚",
            "风险提示",
            "终止上市",
            "停产",
            "被诉",
            "重大诉讼",
            "亏损预警",
        ],
    ) {
        return ("风险", true);
    }
    if contains_any(
        title,
        &[
            "业绩预告",
            "业绩快报",
            "利润分配",
            "分红",
            "权益分派",
            "派息",
            "减持计划",
            "增持计划",
            "回购股份",
            "股份回购",
            "回购公司",
            "回购10万",
            "重大资产重组",
            "并购",
            "中标",
            "签订",
            "签署",
            "季度报告",
            "半年度报告",
            "年度报告",
            "重大合同",
            "重大事项",
            "收购",
            "定向增发",
            "重大订单",
            "项目摘地",
        ],
    ) {
        return (if kind == "NOTICE" { "公告" } else { "新闻" }, true);
    }
    match kind {
        "NOTICE" => ("公告", false),
        "RATING" => (
            "评级",
            contains_any(title, &["上调", "下调", "调升", "调降", "首次覆盖"]),
        ),
        _ => ("新闻", false),
    }
}

fn load_rows(file: &str) -> io::Result<Vec<Value>> {
    let path = crate::data_file(file);
    if !path.exists() {
        return Ok(vec![]);
    }
    let text = fs::read_to_string(path)?;
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)))
        .collect()
}

fn history(row: &Value) -> Vec<Value> {
    row.as_array().cloned().unwrap_or_default()
}

// Day-only publications use that day's close as the reference. After-hours
// and weekend announcements start with the next available market session.
fn align(event: &mut Value, prices: &[Value], benchmark: &[Value]) {
    let day = field(event, "day");
    if benchmark.is_empty() || benchmark[0][0].as_str().unwrap_or("") > day {
        return;
    }
    let after = field(event, "session") == "AFTER";
    let Some(mark) = benchmark.iter().position(|r| {
        let d = r[0].as_str().unwrap_or("");
        d > day || (d == day && !after)
    }) else {
        return;
    };
    let unknown =
        benchmark[mark][0] == day && !matches!(field(event, "session"), "BEFORE" | "AFTER");
    let base = if unknown {
        mark
    } else if let Some(pos) = mark.checked_sub(1) {
        pos
    } else {
        return;
    };
    event["anchor"] = benchmark[mark][0].clone();
    event["base"] = benchmark[base][0].clone();
    let price = |pos: usize| -> Option<f64> {
        prices.iter().find(|r| r[0] == benchmark[pos][0])?[4]
            .as_f64()
            .filter(|v| *v > 0.)
    };
    let Some(p0) = price(base) else { return };
    let Some(b0) = benchmark[base][4].as_f64().filter(|v| *v > 0.) else {
        return;
    };
    for horizon in [1, 3, 5] {
        let end = base + horizon;
        if end >= benchmark.len() {
            continue;
        }
        let Some(p1) = price(end) else { continue };
        let Some(b1) = benchmark[end][4].as_f64().filter(|v| *v > 0.) else {
            continue;
        };
        let stock = (p1 / p0 - 1.) * 100.;
        let index = (b1 / b0 - 1.) * 100.;
        let percent = |value: f64| (value * 100.).round() / 100.;
        event["moves"][horizon.to_string()] = json!({"from":benchmark[base][0],"to":benchmark[end][0],
            "stock":percent(stock),"index":percent(index),"excess":percent(stock-index)});
    }
}

impl Snapshot {
    pub fn merge(cache: &Value) -> io::Result<Self> {
        let quotes = load_rows("prices.jsonl")?;
        let mut news = load_rows("news.jsonl")?;
        if crate::data_file("focus.jsonl").exists() {
            news.extend(load_rows("focus.jsonl")?);
        }
        let calendar = load_rows("calendar.jsonl")?;
        news.extend(load_rows("plan-extra.jsonl")?);
        news.extend(load_rows("plan-bars.jsonl")?);
        if let Some(items) = cache["records"].as_object() {
            let mut updates = items.values().cloned().collect::<Vec<_>>();
            updates.sort_by_key(|v| field(v, "at").to_owned());
            news.extend(updates);
        }
        let desk = json!({"plans":[]});
        let aliases = load_rows("headlines.jsonl")?;
        let mut data = json!({"source":"moomoo OpenD","market":"CN","benchmark":"SH.000001",
            "quotes":{},"bars":{},"calendar":[],"events":[],"errors":[],"news_times":{},"groups":[],"names":{}});
        let mut as_of = String::new();
        data["desk"] = desk;
        for packet in quotes.iter().chain(&calendar).chain(&news) {
            if field(packet, "at") > as_of.as_str() {
                as_of = field(packet, "at").to_owned();
            }
            match field(packet, "kind") {
                "meta" => {
                    data["desk"] = json!({"at":packet["at"],"plans":packet["plans"]});
                    data["groups"] = packet["groups"].clone();
                    if let Some(prices) = packet["daily"].as_object() {
                        for (code, series) in prices {
                            if let Some(new) = series.as_array().filter(|a| !a.is_empty()) {
                                let old = history(&data["bars"][code]);
                                let mut merged = BTreeMap::new();
                                for row in old.iter().chain(new) {
                                    if let Some(day) = row[0].as_str() {
                                        merged.insert(day, row);
                                    }
                                }
                                data["bars"][code] = json!(merged
                                    .values()
                                    .skip(merged.len().saturating_sub(160))
                                    .collect::<Vec<_>>());
                            }
                        }
                    }
                    for (code, name) in packet["names"].as_object().unwrap() {
                        data["names"][code] = name.clone()
                    }
                }
                "workspace" => {
                    data["groups"] = packet["groups"].clone();
                    data["names"] = packet["names"].clone();
                }
                "plan_names" => {
                    for (code, name) in packet["names"].as_object().unwrap() {
                        data["names"][code] = name.clone();
                    }
                }
                "quotes" => {
                    data["quote_time"] = packet["at"].clone();
                    for quote in history(&packet["rows"]) {
                        data["quotes"][field(&quote, "code")] = quote.clone();
                    }
                }
                "bars" => data["bars"][field(packet, "symbol")] = packet["rows"].clone(),
                "calendar" => {
                    let rows = data["calendar"].as_array_mut().unwrap();
                    if packet["refresh"] == true {
                        rows.retain(|x| {
                            let day = field(x, "earnings_date");
                            day < field(packet, "begin") || day > field(packet, "end")
                        });
                    }
                    rows.extend(history(&packet["rows"]));
                }
                "error" => data["errors"].as_array_mut().unwrap().push(packet.clone()),
                _ => {}
            }
        }
        if as_of.len() < 16 {
            as_of = crate::schedule::stamp(crate::schedule::now());
        }
        if data["groups"].as_array().is_none_or(Vec::is_empty) {
            data["groups"] = json!([{"name":"自选","symbols":[]}]);
        }
        if data["bars"]["SH.000001"].is_null() {
            data["bars"]["SH.000001"] = json!([]);
        }
        let cutoff = &as_of[..10];
        // The EOD quote is newer than a last intraday write to the daily cache.
        for (symbol, quote) in data["quotes"].as_object().unwrap().clone() {
            let day = field(&quote, "update_time").get(..10).unwrap_or("");
            if day != cutoff || &as_of[11..16] < "15:05" {
                continue;
            }
            let Some(last) = data["bars"][&symbol]
                .as_array_mut()
                .and_then(|bars| bars.last_mut())
            else {
                continue;
            };
            if last[0] == day
                && ["open_price", "high_price", "low_price", "last_price"]
                    .iter()
                    .all(|k| quote[*k].as_f64().is_some_and(|p| p > 0.))
            {
                *last = json!([
                    day,
                    quote["open_price"],
                    quote["high_price"],
                    quote["low_price"],
                    quote["last_price"],
                    quote["volume"]
                ]);
            }
        }
        let mut events = BTreeMap::new();
        let mut excluded_dates = 0;
        let mut filtered = 0;
        for packet in &news {
            if packet["kind"] != "news" {
                continue;
            }
            let code = field(packet, "symbol");
            let name = field(packet, "query");
            data["news_times"][code] = packet["at"].clone();
            for row in packet["rows"].as_array().unwrap() {
                let title = field(row, "title");
                let Some(day) = date(field(row, "publish_time")) else {
                    excluded_dates += 1;
                    continue;
                };
                if day.as_str() > cutoff {
                    excluded_dates += 1;
                    continue;
                }
                let related = row["related_securities"].as_array();
                let matches = related.is_some_and(|items| items.iter().any(|v| v == code));
                let kind = field(row, "news_sub_type");
                if !matches
                    && (name.is_empty()
                        || !title.contains(name)
                        || (kind != "NEWS" && related.is_some_and(|v| !v.is_empty())))
                {
                    filtered += 1;
                    continue;
                }
                let review = aliases.iter().find(|v| {
                    v["code"] == code
                        && v["day"] == day
                        && v["match"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|term| title.contains(term.as_str().unwrap()))
                });
                let (topic, important) = topic(kind, title);
                let heading = review
                    .map(|v| field(v, "heading"))
                    .unwrap_or_else(|| title.trim_start_matches(&format!("{name}：{name}：")));
                let simple = heading
                    .trim_start_matches(name)
                    .trim_start_matches(['：', ':', ' '])
                    .trim_start_matches(name)
                    .chars()
                    .filter(|c| !c.is_whitespace() && !matches!(c, '：' | ':' | '，' | ','))
                    .collect::<String>();
                let key = format!("{code}/{day}/{kind}/{simple}");
                let record = events.entry(key).or_insert_with(|| {
                    json!({
                        "symbol":code,"name":name,"day":day,"kind":kind,"topic":topic,
                        "title":heading,"important":important||review.is_some(),
                        "relation":if matches {"关联代码"} else {"标题匹配"},
                        "session":"DATE","links":[],"moves":{}
                    })
                });
                let url = field(row, "url");
                let links = record["links"].as_array_mut().unwrap();
                if url.starts_with("https://") && !links.iter().any(|s| s["url"] == url) {
                    links.push(json!({"source":row["source"],"title":title,"url":url,"views":row["view_count"]}));
                }
            }
        }
        for item in data["calendar"].as_array().unwrap() {
            let code = field(item, "security");
            let day = field(item, "earnings_date");
            let period = field(item, "period_text");
            let review = aliases.iter().find(|r| {
                r["code"] == code
                    && r["day"] == day
                    && r["match"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|term| term == period)
            });
            let heading = review
                .map(|v| field(v, "heading").to_string())
                .unwrap_or_else(|| format!("{} {} 财报", field(item, "name"), period));
            let key = format!("{code}/{day}/EARNINGS/{period}");
            events.insert(
                key,
                json!({"symbol":code,"name":item["name"],"day":day,"kind":"EARNINGS",
                "topic":"财报","title":heading,"session":item["pub_type"],"important":true,
                "financials":item,"relation":"关联代码","links":[],"moves":{}}),
            );
        }
        let mut items = events.into_values().collect::<Vec<_>>();
        let benchmark = data["bars"]["SH.000001"].as_array().unwrap();
        for event in &mut items {
            let code = field(event, "symbol");
            if let Some(bars) = data["bars"][code].as_array() {
                align(event, bars, benchmark);
            }
        }
        items.sort_by_key(|v| {
            std::cmp::Reverse((
                field(v, "day").to_owned(),
                v["important"] == true,
                v["links"].as_array().unwrap().len(),
            ))
        });
        for (index, event) in items.iter_mut().enumerate() {
            event["id"] = json!(index);
        }
        data["events"] = Value::Array(items);
        data["as_of"] = json!(as_of);
        data["checks"] = crate::monitor::checks(&data);
        crate::analysis::attach(&mut data, cache);
        data["revision"] = cache["revision"].clone();
        data["excluded_dates"] = json!(excluded_dates);
        data["filtered_matches"] = json!(filtered);
        Ok(Self { data })
    }

    pub fn has_symbol(&self, symbol: &str) -> bool {
        self.data["names"][symbol].is_string()
    }

    pub fn read(&self, path: &str, args: &Args) -> Result<Value, (u16, &'static str)> {
        let get = |k: &str| args.get(k).map(String::as_str).unwrap_or("");
        let symbol = get("symbol");
        let group = get("group");
        let category = get("type");
        let rows = &self.data;
        if matches!(
            path,
            "/api/v1/news/analysis" | "/api/v1/news/interpretations"
        ) {
            if !symbol.is_empty() && !self.has_symbol(symbol) {
                return Err((404, "标的未收录"));
            }
            if path.ends_with("/interpretations") {
                return Ok(crate::analysis::interpretations(rows, symbol));
            }
            return Ok(crate::analysis::query(rows, symbol));
        }
        if path == "/api/v1/news/checks" {
            if !symbol.is_empty() && !self.has_symbol(symbol) {
                return Err((404, "标的未收录"));
            }
            let checks = rows["checks"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| symbol.is_empty() || p["symbol"] == symbol)
                .collect::<Vec<_>>();
            return Ok(json!({"as_of":rows["as_of"],"method":"rules","rows":checks}));
        }
        if path == "/api/v1/news/groups" {
            return Ok(
                json!({"as_of":rows["as_of"],"groups":rows["groups"],"names":rows["names"]}),
            );
        }
        if path == "/api/v1/news/status" {
            return Ok(
                json!({"as_of":rows["as_of"],"source":rows["source"],"queries":rows["news_times"].as_object().unwrap().len(),
                        "event_count":rows["events"].as_array().unwrap().len(),"errors":rows["errors"],
                        "filtered_matches":rows["filtered_matches"],"excluded_dates":rows["excluded_dates"]}),
            );
        }
        if !symbol.is_empty() && !self.has_symbol(symbol) {
            return Err((404, "标的未收录"));
        }
        if path == "/api/v1/bars" {
            if symbol.is_empty() || !matches!(get("period"), "" | "1d") {
                return Err((400, "请提供 symbol，新闻快照支持 1d"));
            }
            return Ok(
                json!({"symbol":symbol,"as_of":rows["quote_time"],"adjustment":"qfq","period":"1d",
                "columns":["date","open","high","low","close","volume"],"rows":rows["bars"][symbol]}),
            );
        }
        if path == "/api/v1/quotes" {
            let codes: Vec<_> = get("symbols").split(',').collect();
            if codes.is_empty() || codes.len() > 100 || codes.iter().any(|v| !self.has_symbol(v)) {
                return Err((400, "请提供 1–100 个已收录的标的代码"));
            }
            return Ok(
                json!({"as_of":rows["quote_time"],"rows":codes.iter().map(|s|&rows["quotes"][s]).collect::<Vec<_>>()}),
            );
        }
        let calendar = path == "/api/v1/news/calendar";
        let plan_view = path == "/api/v1/news/plans";
        if !matches!(
            path,
            "/api/v1/news"
                | "/api/v1/news/events"
                | "/api/v1/news/plans"
                | "/api/v1/news/watchlist"
                | "/api/v1/news/calendar"
        ) {
            return Err((404, "未知接口"));
        }
        if path.ends_with("/events") && symbol.is_empty() {
            return Err((400, "请提供 symbol"));
        }
        if !matches!(
            category,
            "" | "ALL" | "NEWS" | "NOTICE" | "RATING" | "EARNINGS" | "RISK"
        ) {
            return Err((400, "无效的资讯类型"));
        }
        if !matches!(get("important"), "" | "true" | "false") {
            return Err((400, "important 须为 true 或 false"));
        }
        for key in ["day", "anchor"] {
            let d = get(key);
            if !d.is_empty() && (d.len() != 10 || NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err())
            {
                return Err((400, "日期应为 YYYY-MM-DD"));
            }
        }
        let mut members = HashSet::new();
        let mut found = false;
        for g in rows["groups"].as_array().unwrap() {
            if !group.is_empty() && g["name"] != group {
                continue;
            }
            found = true;
            members.extend(
                g["symbols"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str),
            );
        }
        if !found {
            return Err((404, "自选分组不存在"));
        }
        let tracked = path.ends_with("/watchlist") || !group.is_empty();
        let parse = |key: &str, default: usize| -> Result<usize, (u16, &'static str)> {
            if get(key).is_empty() {
                Ok(default)
            } else {
                get(key).parse().map_err(|_| (400, "分页参数无效"))
            }
        };
        let limit = parse("limit", 50)?;
        let offset = parse("offset", 0)?;
        if !(1..=200).contains(&limit) {
            return Err((400, "limit 范围为 1–200"));
        }
        let q = get("q").to_lowercase();
        let mut symbols = HashSet::new();
        let mut plan_rows = Vec::new();
        let mut since = String::new();
        let today = &field(rows, "as_of")[..10];
        if plan_view {
            if !matches!(get("drafts"), "" | "true" | "false") {
                return Err((400, "drafts 须为 true 或 false"));
            }
            let days = parse("days", 7)?;
            if !(1..=30).contains(&days) {
                return Err((400, "days 范围为 1–30"));
            }
            let last =
                NaiveDate::parse_from_str(today, "%Y-%m-%d").map_err(|_| (500, "快照日期无效"))?;
            since = (last - chrono::Days::new((days - 1) as u64)).to_string();
            for p in rows["desk"]["plans"].as_array().unwrap() {
                let code = field(p, "symbol");
                if (symbol.is_empty() || symbol == code)
                    && (!tracked || members.contains(code))
                    && (p["status"] == "active"
                        || (get("drafts") == "true" && p["status"] == "draft"))
                {
                    plan_rows.push(p);
                    symbols.insert(code);
                }
            }
        }
        let matched: Vec<_> = rows["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| {
                let code = field(v, "symbol");
                (symbol.is_empty() || code == symbol)
                    && (!plan_view
                        || (symbols.contains(code)
                            && field(v, "day") >= since.as_str()
                            && field(v, "day") <= today))
                    && (!tracked || members.contains(code))
                    && (!calendar || v["kind"] == "EARNINGS")
                    && (matches!(category, "" | "ALL")
                        || v["kind"] == category
                        || (category == "RISK" && v["topic"] == "风险"))
                    && (get("day").is_empty() || v["day"] == get("day"))
                    && (get("anchor").is_empty() || v["anchor"] == get("anchor"))
                    && (get("important") != "true" || v["important"] == true)
                    && (q.is_empty()
                        || ["title", "name", "symbol"]
                            .iter()
                            .any(|k| field(v, k).to_lowercase().contains(&q)))
            })
            .collect();
        let mut reply = json!({"source":rows["source"],"as_of":rows["as_of"],"insights_mode":"plan_ai","total":matched.len(),"offset":offset,"limit":limit,
            "benchmark":rows["benchmark"],"rows":matched.into_iter().skip(offset).take(limit).collect::<Vec<_>>() });
        if plan_view {
            reply["desk"] = json!({"as_of":rows["desk"]["at"],"plans":plan_rows,"symbols":symbols.len(),"from":since,"to":today});
        }
        Ok(reply)
    }
}
