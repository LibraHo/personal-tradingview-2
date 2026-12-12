//! Security directory membership and ranking shared by the chart listener and provider worker.
use std::{
    collections::{BinaryHeap, HashSet},
    path::Path,
};

pub type Row = (String, String, String, i64, String, String);

pub const ETFS: [(&str, &str); 2] = [
    ("SH.560780", "半导体设备ETF广发"),
    ("SZ.159516", "半导体设备ETF国泰"),
];

pub fn snapshot_sql(us: bool) -> String {
    let filter = if us {
        "n.symbol GLOB 'US.*' AND (k.kind IS NULL OR k.kind IN ('stock','etf'))"
    } else {
        "(n.symbol GLOB 'SH.*' OR n.symbol GLOB 'SZ.*') AND (k.kind IN ('stock','index','etf') OR (k.kind IS NULL AND
         (n.symbol GLOB 'SH.6[0-9][0-9][0-9][0-9][0-9]' OR n.symbol GLOB 'SZ.[03][0-9][0-9][0-9][0-9][0-9]')))"
    };
    format!("SELECT n.symbol,n.name,k.kind FROM symbol_names n LEFT JOIN symbol_kinds k USING(symbol) WHERE {filter}")
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Hit<'a> {
    pub symbol: &'a str,
    pub name: &'a str,
    pub kind: &'a str,
}

pub fn search<'a>(rows: &'a [Row], query: &str, limit: usize) -> Vec<Hit<'a>> {
    if query.is_empty() || limit == 0 {
        return vec![];
    }
    let topic = query.strip_suffix("etf").unwrap_or("");
    let fuzzy = topic.chars().count() >= 2
        && topic
            .chars()
            .all(|c| ('\u{3400}'..='\u{9fff}').contains(&c));

    let mut best = BinaryHeap::new();
    for (code, name, kind, priority, symbol, short) in rows {
        // Market-scoped SQL guarantees the three-byte exchange prefix.
        let ticker = symbol.get(3..).unwrap_or("");
        let rank = if symbol == query || ticker == query {
            0
        } else if short == query {
            1
        } else if ticker.starts_with(query) || short.starts_with(query) {
            2
        } else if short.contains(query) || symbol.contains(query) {
            3
        } else if kind == "etf" && !topic.is_empty() && short.contains(topic) {
            4
        } else if kind == "etf" && fuzzy && {
            let mut letters = short.chars();
            topic.chars().all(|wanted| letters.any(|c| c == wanted))
        } {
            5
        } else {
            continue;
        };
        let hit = (rank, code, *priority, name, kind);
        if best.len() < limit.saturating_add(2) {
            best.push(hit);
        } else if best.peek().is_some_and(|last| &hit < last) {
            *best.peek_mut().unwrap() = hit;
        }
    }
    let ordered = best.into_sorted_vec();

    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter(|(_, code, _, _, _)| seen.insert(*code))
        .take(limit)
        .map(|(_, symbol, _, name, kind)| Hit { symbol, name, kind })
        .collect()
}

/// A private per-launcher file conveys which directory batches are still
/// being fetched without taking the quote lock or modifying the market DB.
pub fn publish(socket: &Path, keys: &[String]) -> std::io::Result<()> {
    let temp = socket.with_extension("directory.tmp");
    std::fs::write(&temp, keys.join("\n"))?;
    std::fs::rename(temp, socket.with_extension("directory"))
}

pub fn message(stale: bool, refreshing: bool) -> &'static str {
    if refreshing {
        "正在更新证券目录，已显示本地匹配结果。"
    } else if stale {
        "证券目录暂未完整更新，已搜索本地名称。"
    } else {
        ""
    }
}
