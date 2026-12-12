//! Workspace drawings stay in their source timeframe while shared views use distinct IDs.
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::HashMap};

type Text = Vec<u16>;
type Id = Option<Text>;

// The JS host owns the original drawing objects. Only their identifiers and scope cross WASM.
#[derive(Clone, Deserialize)]
struct Row(usize, Id, bool);
#[derive(Deserialize)]
struct Input {
    symbol: Text,
    period: Text,
    buckets: Vec<(Text, Vec<Row>)>,
    edits: Vec<Row>,
}
#[derive(Clone, Serialize)]
struct Entry {
    index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    set: Option<Id>,
}
impl Entry {
    fn old(index: usize) -> Self {
        Self { index, set: None }
    }
    fn edited(index: usize, id: Id) -> Self {
        Self {
            index,
            set: Some(id),
        }
    }
}
const COLON: u16 = b':' as u16;
const AT: u16 = b'@' as u16;

fn view(data: &Input, key: &[u16], prefix: &[u16]) -> Vec<(Id, Entry)> {
    let mut result = Vec::new();
    for (_, rows) in data.buckets.iter().filter(|(source, _)| source == key) {
        result.extend(
            rows.iter()
                .map(|Row(index, id, _)| (id.clone(), Entry::old(*index))),
        );
    }
    for (source, rows) in &data.buckets {
        if source == key || !source.starts_with(prefix) {
            continue;
        }
        for Row(index, id, shared) in rows {
            if *shared {
                let mut identity = vec![AT];
                identity.extend(source);
                identity.push(AT);
                if let Some(id) = id {
                    identity.extend(id);
                } else {
                    identity.extend("undefined".encode_utf16());
                }
                result.push((
                    Some(identity.clone()),
                    Entry::edited(*index, Some(identity)),
                ));
            }
        }
    }
    result
}

fn origin<'a>(id: &'a Id, market_prefix: &[u16]) -> Option<(&'a [u16], &'a [u16])> {
    let value = id.as_deref()?.strip_prefix(&[AT])?;
    if value.iter().any(|c| matches!(c, 10 | 13 | 0x2028 | 0x2029)) {
        return None;
    }
    // Match the last split accepted by V1's greedy source-period expression.
    for (i, _) in value.iter().enumerate().rev().filter(|(_, c)| **c == AT) {
        let source = &value[..i];
        let Some(colon) = source.iter().rposition(|c| *c == COLON) else {
            continue;
        };
        if colon == 0 || i + 1 == value.len() {
            continue;
        }
        let period = &source[colon + 1..];
        if [
            "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
        ]
        .iter()
        .any(|p| period.iter().copied().eq(p.encode_utf16()))
        {
            return source
                .starts_with(market_prefix)
                .then_some((source, &value[i + 1..]));
        }
    }
    None
}

fn update(data: &Input, key: &Text, prefix: &[u16]) -> Option<Vec<(Text, Vec<Entry>)>> {
    let mut buckets: IndexMap<Text, Vec<(Id, Entry)>> = data
        .buckets
        .iter()
        .map(|(name, rows)| {
            (
                name.clone(),
                rows.iter()
                    .map(|Row(index, id, _)| (id.clone(), Entry::old(*index)))
                    .collect(),
            )
        })
        .collect();
    for (id, _) in view(data, key, prefix) {
        let (source, original) = origin(&id, prefix)
            .map_or((key.to_vec(), id.clone()), |(source, id)| {
                (source.to_vec(), Some(id.to_vec()))
            });
        buckets
            .entry(source)
            .or_default()
            .retain(|(existing, _)| existing != &original);
    }
    for Row(index, id, shared) in &data.edits {
        let (source, original) = origin(id, prefix)
            .map_or((key.as_slice(), id.clone()), |(source, id)| {
                (source, Some(id.to_vec()))
            });
        let target = if *shared { source } else { key.as_slice() };
        let rows = buckets.entry(target.to_vec()).or_default();
        let mut unique = original.clone();
        let mut suffix = 1;
        while rows.iter().any(|(id, _)| id == &unique) {
            let mut moved = original
                .clone()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| "drawing".encode_utf16().collect());
            moved.truncate(110);
            moved.extend(format!("-moved-{suffix}").encode_utf16());
            unique = Some(moved);
            suffix += 1;
        }
        rows.push((unique.clone(), Entry::edited(*index, unique)));
    }
    if buckets.values().any(|rows| rows.len() > 100) {
        return None;
    }
    for (bucket, original) in &data.buckets {
        let order: HashMap<_, _> = original
            .iter()
            .enumerate()
            .map(|(i, Row(_, id, _))| (id, i))
            .collect();
        if let Some(rows) = buckets.get_mut(bucket) {
            rows.sort_by_key(|(id, _)| order.get(id).copied().unwrap_or(usize::MAX));
        }
    }
    Some(
        buckets
            .into_iter()
            .map(|(key, rows)| (key, rows.into_iter().map(|(_, entry)| entry).collect()))
            .collect(),
    )
}

#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {static BUFFER:RefCell<Buffer>=RefCell::default();}
#[no_mangle]
pub extern "C" fn drawing_scope_input(size: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.input.resize(size, 0);
        b.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn drawing_scope_run(edit: bool) -> *const u8 {
    BUFFER.with_borrow_mut(|b| {
        let data: Input = serde_json::from_slice(&b.input).expect("workspace drawing metadata");
        let mut prefix = data.symbol.clone();
        prefix.push(COLON);
        let mut key = prefix.clone();
        key.extend(&data.period);
        b.output = if edit {
            serde_json::to_vec(&update(&data, &key, &prefix))
        } else {
            let rows: Vec<_> = view(&data, &key, &prefix)
                .into_iter()
                .map(|(_, e)| e)
                .collect();
            serde_json::to_vec(&rows)
        }
        .expect("drawing references");
        b.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn drawing_scope_len() -> usize {
    BUFFER.with_borrow(|b| b.output.len())
}
