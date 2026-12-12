//! Read a single snapshot for the public and authenticated review dashboards.
use chrono::{Datelike, Days, NaiveDate};
use rusqlite::{types::ValueRef, Connection, OpenFlags, Result};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::Duration,
};

pub const DAY_EXPORT:&str="SELECT value FROM review_days WHERE market=? AND day BETWEEN '0001-01-01' AND '9999-12-31' ORDER BY day";
pub const WEEK_EXPORT:&str="SELECT value FROM review_weeks WHERE market=? AND week BETWEEN '0001-01-01' AND '9999-12-31' ORDER BY week";
pub const INVALID_DATE: &str = "日期须为 2000 至 2099 年间有效的 YYYY-MM-DD";
pub const DAY_PAGE:&str="SELECT value FROM review_days WHERE market=? AND day BETWEEN ? AND ? AND day<? ORDER BY day DESC LIMIT ?";
pub const WEEK_ROWS: &str = "SELECT week,value FROM review_weeks WHERE market=? AND week IN (?,?)";
pub const DASHBOARD_DAYS:&str="SELECT day,value FROM review_days WHERE market=? AND (day BETWEEN ? AND ? OR day BETWEEN ? AND ?) ORDER BY day";

pub fn date(input: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(input, "%Y-%m-%d")
        .ok()
        .filter(|d| (2000..=2099).contains(&d.year()) && d.to_string() == input)
}
pub fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

pub fn dashboard_dates(day: NaiveDate) -> [String; 6] {
    let start = monday(day);
    let month = day.with_day(1).unwrap();
    let last = (month + Days::new(32)).with_day(1).unwrap() - Days::new(1);
    [
        day,
        start,
        start + Days::new(6),
        start - Days::new(7),
        month,
        last,
    ]
    .map(|d| d.to_string())
}

pub const SCHEMA: &str = include_str!("review_schema.sql");
pub const DEFAULT_RULES: [&str; 6] = [
    "下单前写好交易计划",
    "控制单笔风险与总仓位",
    "按计划止损，不随意扩大止损",
    "不追涨杀跌，不情绪化下单",
    "只做符合策略的机会",
    "不因亏损而加倍下注",
];
pub fn ensure_schema(db: &mut Connection) -> Result<()> {
    let indexed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name='review_ledger_target')",[],|r|r.get(0))?;
    if indexed
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM review_rules WHERE id='us-default-0')",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(());
    }
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute_batch(SCHEMA)?;
    for market in ["CN", "US"] {
        for (i, title) in DEFAULT_RULES.iter().enumerate() {
            tx.execute(
                "INSERT OR IGNORE INTO review_rules VALUES(?,?,?,1,1,?)",
                rusqlite::params![
                    format!("{}-default-{i}", market.to_ascii_lowercase()),
                    market,
                    title,
                    i
                ],
            )?;
        }
    }
    tx.commit()
}

pub struct Window<'a> {
    pub day: &'a str,
    pub start: &'a str,
    pub end: &'a str,
    pub previous: &'a str,
    pub month_start: &'a str,
    pub month_end: &'a str,
}

impl<'a> From<&'a [String; 6]> for Window<'a> {
    fn from(dates: &'a [String; 6]) -> Self {
        let [day, start, end, previous, month_start, month_end] = dates;
        Self {
            day,
            start,
            end,
            previous,
            month_start,
            month_end,
        }
    }
}

pub fn symbol(code: &str, market: &str) -> bool {
    let Some((exchange, id)) = code.split_once('.') else {
        return false;
    };
    match market {
        "US" => {
            exchange.eq_ignore_ascii_case("US")
                && (1..=12).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        }
        "CN" => {
            (exchange.eq_ignore_ascii_case("SH") || exchange.eq_ignore_ascii_case("SZ"))
                && id.len() == 6
                && id.bytes().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

pub fn mentions(market: &str, fields: [&str; 4]) -> Vec<(String, String)> {
    let mut names: Vec<(String, String)> = Vec::new();
    let mut indices: HashMap<String, usize> = HashMap::new();
    for field in fields {
        let mut rest = field;
        while let Some(open) = rest.find("[[") {
            let text = &rest[open + 2..];
            // A nested '[' can start another mention. Always advance on invalid
            // input, without rescanning an arbitrarily long malformed suffix.
            let boundary = text
                .char_indices()
                .take(100)
                .find(|(_, c)| matches!(c, '[' | ']' | '\r' | '\n'));
            if let Some((end, ']')) = boundary {
                if text[end..].starts_with("]]") {
                    let token = &text[..end];
                    let (code, name) = token
                        .split_once('|')
                        .map_or((token, None), |(c, n)| (c, Some(n)));
                    if symbol(code, market)
                        && name.is_none_or(|s| {
                            !s.is_empty() && !s.contains('|') && s.chars().count() <= 80
                        })
                    {
                        let key = code.to_ascii_uppercase();
                        let name = name.unwrap_or("").trim_matches(|c: char| {
                            c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
                        });
                        let i = *indices.entry(key.clone()).or_insert_with(|| {
                            names.push((key, String::new()));
                            names.len() - 1
                        });
                        if names[i].1.is_empty() {
                            names[i].1 = name.to_owned();
                        }
                        rest = &text[end + 2..];
                        continue;
                    }
                }
            }
            rest = &rest[open + 1..];
        }
    }
    names
}

pub(super) fn read_json(raw: ValueRef<'_>) -> Option<Value> {
    match raw {
        ValueRef::Text(s) | ValueRef::Blob(s) => serde_json::from_slice(s).ok(),
        _ => None,
    }
}

pub fn annotate(mut entry: Value) -> Option<Value> {
    let market = entry.get("market")?.as_str()?;
    if !matches!(market, "US" | "CN") {
        return None;
    }
    let text = |field: &str| entry.get(field)?.as_str();
    let names = mentions(
        market,
        [
            text("context")?,
            text("reason")?,
            text("lesson")?,
            text("plan")?,
        ],
    );
    entry["mentioned_symbols"] = names
        .into_iter()
        .map(|(symbol, name)| json!({"symbol":symbol,"name":name}))
        .collect();
    Some(entry)
}

struct Rule<T> {
    title: T,
    count: usize,
    previous: usize,
}

#[derive(Default)]
pub struct Totals {
    pub days: usize,
    pub traded: usize,
    pub clean: usize,
    pub previous: usize,
}

// Titles may be native strings or borrowed journal values containing legacy Unicode.
pub struct WeekStats<T> {
    pub totals: Totals,
    rules: HashMap<String, Rule<T>>,
}

impl<T> Default for WeekStats<T> {
    fn default() -> Self {
        Self {
            totals: Totals::default(),
            rules: HashMap::new(),
        }
    }
}

impl<T> WeekStats<T> {
    pub fn seed(&mut self, id: String, title: T) {
        self.rules.insert(
            id,
            Rule {
                title,
                count: 0,
                previous: 0,
            },
        );
    }

    pub fn record_day(&mut self, current: bool, traded: bool, clean: bool) {
        if current {
            self.totals.days += 1;
            self.totals.traded += usize::from(traded);
            self.totals.clean += usize::from(clean);
        } else {
            self.totals.previous += 1;
        }
    }

    pub fn violation(&mut self, id: String, title: T, current: bool) {
        let rule = self.rules.entry(id).or_insert(Rule {
            title,
            count: 0,
            previous: 0,
        });
        if current {
            rule.count += 1;
        } else {
            rule.previous += 1;
        }
    }

    pub fn finish(self) -> (Totals, Vec<(String, T, usize, usize)>) {
        let mut rows = self
            .rules
            .into_iter()
            .filter(|(_, r)| r.count + r.previous > 0)
            .map(|(id, r)| (id, r.title, r.count, r.previous))
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then(a.0.cmp(&b.0)));
        (self.totals, rows)
    }
}

fn summarize(day: &Value, current: bool, stats: &mut WeekStats<String>) -> Option<()> {
    let violations = day["violations"].as_array()?;
    stats.record_day(
        current,
        current && day["traded"].as_bool()?,
        violations.is_empty(),
    );
    for violation in violations {
        stats.violation(
            violation["id"].as_str()?.to_owned(),
            violation["title"].as_str()?.to_owned(),
            current,
        );
    }
    Some(())
}

fn history_item(day: &Value) -> Option<Value> {
    let mut symbols = HashSet::new();
    for item in day["symbols"]
        .as_array()?
        .iter()
        .chain(day["mentioned_symbols"].as_array()?)
    {
        symbols.insert(item.get("symbol")?.as_str()?);
    }
    Some(
        json!({"day":day.get("day")?,"traded":day.get("traded")?,"violation_count":day["violations"].as_array()?.len(),
        "symbol_count":symbols.len(),"lesson":day.get("lesson")?}),
    )
}

pub(super) fn sqlite_value(raw: ValueRef<'_>) -> Option<Value> {
    match raw {
        ValueRef::Null => Some(Value::Null),
        ValueRef::Integer(i) => Some(Value::from(i)),
        ValueRef::Real(f) if f.is_finite() => Some(Value::from(f)),
        ValueRef::Text(s) => Some(Value::from(std::str::from_utf8(s).ok()?)),
        _ => None,
    }
}

pub(super) fn reader(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

pub(super) fn rule_rows(db: &Connection, market: &str) -> Result<Option<Vec<Value>>> {
    let mut rules = Vec::new();
    let mut stmt = db.prepare("SELECT * FROM review_rules WHERE market=? ORDER BY created,id")?;
    let names = stmt
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut rows = stmt.query([market])?;
    while let Some(row) = rows.next()? {
        let mut rule = Map::new();
        for (i, key) in names.iter().enumerate() {
            let Some(v) = sqlite_value(row.get_ref(i)?) else {
                return Ok(None);
            };
            rule.insert(key.clone(), v);
        }
        let Some(active) = rule.get("active").and_then(Value::as_i64) else {
            return Ok(None);
        };
        rule.insert("active".into(), Value::Bool(active != 0));
        rules.push(Value::Object(rule));
    }
    Ok(Some(rules))
}

pub fn list_rules(path: &Path, market: &str, active: Option<bool>) -> Result<Option<Value>> {
    Ok(rule_rows(&reader(path)?, market)?.map(|mut rules| {
        rules.retain(|r| active.is_none_or(|a| r["active"].as_bool() == Some(a)));
        Value::Array(rules)
    }))
}

pub enum SaveRule {
    Add { created: f64 },
    Update { active: bool, revision: i64 },
}

pub enum RuleResult {
    Saved(Value),
    Invalid(u16, &'static str),
    Legacy,
}

pub const INSERT_RULE: &str = "INSERT INTO review_rules VALUES(?,?,?,1,1,?)";
pub const UPDATE_RULE: &str =
    "UPDATE review_rules SET title=?,active=?,revision=revision+1 WHERE id=?";
pub const RULES: &str = "SELECT * FROM review_rules WHERE market=? ORDER BY created,id";

pub fn rule_conflict(adding: bool, duplicate: bool, count: usize) -> Option<(u16, &'static str)> {
    match (adding, duplicate) {
        (true, true) => Some((409, "已有同名纪律，可在管理中重新启用")),
        (false, true) => Some((409, "已有同名纪律")),
        (true, false) if count >= 100 => Some((422, "每个市场最多保存 100 条纪律")),
        _ => None,
    }
}

pub fn save_rule(
    path: &Path,
    market: &str,
    id: &str,
    title: &str,
    change: SaveRule,
) -> Result<RuleResult> {
    let mut db = crate::open_existing_writer(path)?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(rules) = rule_rows(&tx, market)? else {
        return Ok(RuleResult::Legacy);
    };
    let adding = matches!(change, SaveRule::Add { .. });
    if let SaveRule::Update { revision, .. } = &change {
        let Some(old) = rules.iter().find(|r| r["id"] == id) else {
            return Ok(RuleResult::Invalid(404, "纪律不存在"));
        };
        if old["revision"] != *revision {
            return Ok(RuleResult::Invalid(409, crate::review_write::REVISION));
        }
    }
    let duplicate = rules
        .iter()
        .any(|r| r["title"] == title && (adding || r["id"] != id));
    if let Some((code, message)) = rule_conflict(adding, duplicate, rules.len()) {
        return Ok(RuleResult::Invalid(code, message));
    }
    let saved = match change {
        SaveRule::Add { created } => {
            tx.execute(INSERT_RULE, rusqlite::params![id, market, title, created])?;
            json!({"id":id,"market":market,"title":title,"active":true,"revision":1,"created":created})
        }
        SaveRule::Update { active, .. } => {
            tx.execute(UPDATE_RULE, rusqlite::params![title, active, id])?;
            let saved =
                rule_rows(&tx, market)?.and_then(|rows| rows.into_iter().find(|r| r["id"] == id));
            let Some(saved) = saved else {
                return Ok(RuleResult::Legacy);
            };
            saved
        }
    };
    tx.commit()?;
    Ok(RuleResult::Saved(saved))
}

// None denotes an old representation that the caller can decode using its
// SQLite adapter. A missing day is represented by a JSON null response.
pub fn day_page(
    path: &Path,
    market: &str,
    start: &str,
    end: &str,
    before: &str,
    limit: usize,
) -> Result<Option<Value>> {
    let db = reader(path)?;
    let mut stmt = db.prepare(DAY_PAGE)?;
    let mut rows = stmt.query(rusqlite::params![market, start, end, before, limit + 1])?;
    let mut items = Vec::new();
    let mut cursor = Value::Null;
    while let Some(row) = rows.next()? {
        if items.len() == limit {
            let Some(day) = items.last().and_then(|v: &Value| v.get("day")) else {
                return Ok(None);
            };
            cursor = day.clone();
            break;
        }
        let Some(record) = read_json(row.get_ref(0)?).and_then(annotate) else {
            return Ok(None);
        };
        items.push(record);
    }
    Ok(Some(json!({"items":items,"next_before":cursor})))
}

pub fn dashboard(path: &Path, market: &str, w: Window<'_>) -> Result<Option<Value>> {
    let mut db = reader(path)?;
    let tx = db.transaction()?;
    let Some(rules) = rule_rows(&tx, market)? else {
        return Ok(None);
    };
    let mut stats = WeekStats::default();
    for rule in &rules {
        let (Some(id), Some(title)) = (rule["id"].as_str(), rule["title"].as_str()) else {
            return Ok(None);
        };
        stats.seed(id.to_owned(), title.to_owned());
    }
    let mut previous_weekly = Value::Null;
    let mut weekly = json!({"market":market,"week":w.start,"revision":0,"focus_rule_id":"","focus_title":"","action":"","summary":""});
    {
        let mut stmt = tx.prepare(WEEK_ROWS)?;
        let mut rows = stmt.query([market, w.start, w.previous])?;
        while let Some(row) = rows.next()? {
            let Some(v) = read_json(row.get_ref(1)?) else {
                return Ok(None);
            };
            if row.get_ref(0)?.as_str()? == w.previous {
                previous_weekly = v;
            } else if v.as_object().is_some_and(|obj| !obj.is_empty()) {
                weekly = v;
            } else if !v.is_null() && !v.is_object() {
                return Ok(None);
            }
        }
    }
    let mut entry = Value::Null;
    let mut history = Vec::new();
    {
        let mut stmt = tx.prepare(DASHBOARD_DAYS)?;
        let mut rows = stmt.query([market, w.previous, w.end, w.month_start, w.month_end])?;
        while let Some(row) = rows.next()? {
            let day = row.get_ref(0)?.as_str()?;
            let Some(record) = read_json(row.get_ref(1)?).and_then(annotate) else {
                return Ok(None);
            };
            if day >= w.previous
                && day <= w.end
                && summarize(&record, day >= w.start, &mut stats).is_none()
            {
                return Ok(None);
            }
            if day >= w.month_start && day <= w.month_end {
                let Some(item) = history_item(&record) else {
                    return Ok(None);
                };
                history.push(item);
            }
            if day == w.day {
                entry = record;
            }
        }
    }
    history.reverse();
    let (totals, ranked) = stats.finish();
    let ranked: Vec<_> = ranked.into_iter()
        .map(|(id, title, count, previous)| json!({"id":id,"title":title,"count":count,"previous_count":previous}))
        .collect();
    Ok(Some(
        json!({"market":market,"day":w.day,"rules":rules,"entry":entry,"week_start":w.start,"week_end":w.end,
        "previous_weekly":previous_weekly,"weekly":weekly,"history":history,
        "stats":{"reviewed_days":totals.days,"trading_days":totals.traded,"clean_days":totals.clean,"violation_days":totals.days-totals.clean,
        "previous_reviewed_days":totals.previous,"ranking":ranked}}),
    ))
}
