//! Watchlist transitions on interned strings. Zero is reserved for an untouched tile.
use std::{cell::RefCell, collections::HashSet};

#[derive(Clone)]
struct Group {
    origin: u32,
    id: u32,
    name: u32,
    symbols: Vec<u32>,
}

#[derive(Default)]
struct Workspace {
    buffer: Vec<u32>,
    groups: Vec<Group>,
    tiles: Vec<u32>,
}

thread_local! { static STATE:RefCell<Workspace>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn watch_input(length: usize) -> *mut u32 {
    STATE.with_borrow_mut(|s| {
        s.buffer.resize(length, 0);
        s.buffer.as_mut_ptr()
    })
}

// Input and output groups contain the original row index + 1, ID, name and a counted symbol list.
#[no_mangle]
pub extern "C" fn watch_action(
    op: u32,
    selected: u32,
    target: u32,
    value: u32,
    active: usize,
    featured: u32,
    empty: u32,
    radar_label: u32,
) -> usize {
    STATE.with_borrow_mut(|s| {
        s.groups.clear();
        let data = &s.buffer;
        let mut cursor = 1;
        for _ in 0..data[0] {
            let count = data[cursor + 3] as usize;
            s.groups.push(Group {
                origin: data[cursor],
                id: data[cursor + 1],
                name: data[cursor + 2],
                symbols: data[cursor + 4..cursor + 4 + count].to_vec(),
            });
            cursor += 4 + count;
        }
        s.tiles.clear();
        s.tiles.extend_from_slice(&data[cursor..]);
        let mut edits = vec![0; s.tiles.len()];
        let groups = &mut s.groups;
        let mut selection = selected;
        let find = |id| groups.iter().position(|g| g.id == id);
        let distribute = |edits: &mut [u32], symbols: &[u32]| {
            if !symbols.is_empty() {
                for (i, e) in edits.iter_mut().enumerate() {
                    *e = symbols[i % symbols.len()];
                }
            }
        };
        let replace_removed = |edits: &mut [u32], replacement: Option<u32>| {
            if let Some(symbol) = replacement.filter(|&s| s != empty) {
                for (i, &old) in s.tiles.iter().enumerate() {
                    if old == target {
                        edits[i] = symbol;
                    }
                }
            }
        };
        match op {
            0 => {
                // Select a group.
                let Some(i) = find(target) else {
                    return 0;
                };
                selection = target;
                distribute(&mut edits, &groups[i].symbols);
            }
            1 => {
                // Deduplicate each selected group. An initially empty group fills all tiles.
                let vacant = find(selected).is_none_or(|i| groups[i].symbols.is_empty());
                for group in groups.iter_mut().filter(|g| g.id == selected) {
                    let mut seen = HashSet::new();
                    group.symbols.push(target);
                    group.symbols.retain(|v| seen.insert(*v));
                }
                for (i, e) in edits.iter_mut().enumerate() {
                    if i == active || vacant {
                        *e = target;
                    }
                }
            }
            2 => {
                // Remove a symbol, keeping the last displayed tile if the group becomes empty.
                let remaining: Vec<_> = find(selected)
                    .into_iter()
                    .flat_map(|i| groups[i].symbols.iter().copied())
                    .filter(|&v| v != target)
                    .collect();
                for g in groups.iter_mut().filter(|g| g.id == selected) {
                    g.symbols.clone_from(&remaining);
                }
                replace_removed(&mut edits, remaining.first().copied());
            }
            3 | 4 => {
                // Toggle a featured symbol or a radar favorite.
                let id = if op == 3 { featured } else { value };
                let index = find(id);
                let mut symbols = index.map(|i| groups[i].symbols.clone()).unwrap_or_default();
                let removing = symbols.contains(&target);
                if removing {
                    symbols.retain(|&v| v != target);
                } else {
                    symbols.push(target);
                }
                if op == 3 && removing && selected == featured {
                    replace_removed(&mut edits, symbols.first().copied());
                }
                if index.is_none() && op == 4 {
                    groups.push(Group {
                        origin: 0,
                        id,
                        name: radar_label,
                        symbols,
                    });
                } else {
                    for g in groups.iter_mut().filter(|g| g.id == id) {
                        g.symbols.clone_from(&symbols);
                        if op == 4 {
                            g.origin = 0;
                            g.name = radar_label;
                        }
                    }
                }
            }
            5 => {
                groups.push(Group {
                    origin: 0,
                    id: target,
                    name: value,
                    symbols: vec![],
                });
                selection = target;
            }
            6 => {
                for g in groups.iter_mut().filter(|g| g.id == target) {
                    g.name = value;
                }
            }
            7 => {
                if target == featured {
                    return 0;
                }
                if target == selected {
                    selection = featured;
                    if let Some(i) = find(featured) {
                        distribute(&mut edits, &groups[i].symbols);
                    }
                }
                groups.retain(|g| g.id != target);
            }
            8 => {
                // Restore the primary chart on market activation.
                let Some(group) = find(selected)
                    .or_else(|| (!groups.is_empty()).then_some(0))
                    .map(|i| &groups[i])
                else {
                    return 0;
                };
                let Some(&symbol) = s.tiles.first() else {
                    return 0;
                };
                if group.symbols.contains(&symbol) {
                    return 0;
                }
                let next = group
                    .symbols
                    .first()
                    .copied()
                    .filter(|&v| v != empty)
                    .unwrap_or(value);
                if symbol == next {
                    return 0;
                }
                edits[0] = next;
            }
            9 => {
                if let Some(tile) = edits.get_mut(active) {
                    *tile = target;
                }
            }
            _ => return 0,
        }
        s.buffer.clear();
        s.buffer.extend([selection, groups.len() as u32]);
        for g in groups {
            s.buffer
                .extend([g.origin, g.id, g.name, g.symbols.len() as u32]);
            s.buffer.extend(&g.symbols);
        }
        s.buffer.extend(edits);
        s.buffer.len()
    })
}

#[no_mangle]
pub extern "C" fn watch_output() -> *const u32 {
    STATE.with_borrow(|s| s.buffer.as_ptr())
}

#[derive(Default)]
struct Text {
    input: Vec<u16>,
    result: Vec<u16>,
    name_key: Vec<u16>,
}

thread_local! { static TEXT:RefCell<Text>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn watch_text_input(len: usize) -> *mut u16 {
    TEXT.with_borrow_mut(|text| {
        text.input.resize(len, 0);
        text.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn watch_text_output() -> *const u16 {
    TEXT.with_borrow(|text| text.result.as_ptr())
}

fn trimmed(input: &[u16]) -> &[u16] {
    let whitespace = |unit: &u16| {
        char::from_u32(*unit as u32)
            .is_some_and(|c| c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace()))
    };
    let start = input.iter().take_while(|c| whitespace(c)).count();
    let remaining = &input[start..];
    let end = remaining.iter().rev().take_while(|c| whitespace(c)).count();
    &remaining[..remaining.len() - end]
}

#[no_mangle]
pub extern "C" fn watch_symbol(us: bool) -> usize {
    TEXT.with_borrow_mut(|text| {
        let Ok(raw) = String::from_utf16(trimmed(&text.input)) else {
            return 0;
        };
        let mut code = raw.to_uppercase();
        let valid = if us {
            if !code.starts_with("US.") {
                code.insert_str(0, "US.");
            }
            let ticker = &code[3..];
            (1..=12).contains(&ticker.len())
                && ticker
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.')
        } else {
            code.strip_prefix("SH.")
                .or_else(|| code.strip_prefix("SZ."))
                .is_some_and(|ticker| {
                    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
                    (ticker.len() == 6 && digits(ticker))
                        || ticker
                            .strip_prefix("BK")
                            .or_else(|| ticker.strip_prefix("LIST"))
                            .is_some_and(|n| (1..=10).contains(&n.len()) && digits(n))
                })
        };
        if !valid {
            return 0;
        }
        text.result.clear();
        text.result.extend(code.encode_utf16());
        text.result.len()
    })
}

// JavaScript compares UTF-16 names after lowercasing. A 24-unit cut may leave a lone surrogate.
fn name_key(input: &[u16]) -> Vec<u16> {
    let mut key = Vec::new();
    let mut run = String::new();
    for decoded in char::decode_utf16(input.iter().copied()) {
        match decoded {
            Ok(c) => run.push(c),
            Err(error) => {
                key.extend(run.to_lowercase().encode_utf16());
                run.clear();
                key.push(error.unpaired_surrogate());
            }
        }
    }
    key.extend(run.to_lowercase().encode_utf16());
    key
}

#[no_mangle]
pub extern "C" fn watch_name() -> usize {
    TEXT.with_borrow_mut(|text| {
        let units = trimmed(&text.input);
        text.result = units[..units.len().min(24)].to_vec();
        text.name_key = name_key(&text.result);
        text.result.len()
    })
}

#[no_mangle]
pub extern "C" fn watch_name_matches() -> bool {
    TEXT.with_borrow(|text| name_key(&text.input) == text.name_key)
}

#[no_mangle]
pub extern "C" fn watch_belongs(us: bool) -> bool {
    TEXT.with_borrow(|text| {
        let input = &text.input;
        let prefix = |code: &[u8]| {
            input
                .iter()
                .take(3)
                .copied()
                .eq(code.iter().copied().map(u16::from))
        };
        if us {
            prefix(b"US.")
        } else {
            prefix(b"SH.") || prefix(b"SZ.")
        }
    })
}

// The browser passes indices into the original groups and tiles; their other JSON fields stay opaque.
#[no_mangle]
pub extern "C" fn watch_restore(
    selected: u32,
    featured: u32,
    label: u32,
    has_legacy: bool,
) -> usize {
    fn list<'a>(input: &mut &'a [u32]) -> &'a [u32] {
        let (values, rest) = input[1..].split_at(input[0] as usize);
        *input = rest;
        values
    }
    STATE.with_borrow_mut(|s| {
        let mut input = s.buffer.as_slice();
        let base = list(&mut input);
        let legacy = list(&mut input);
        let count = input[0];
        input = &input[1..];
        let mut groups = Vec::new();
        for _ in 0..count {
            let id = input[0];
            let name = if id == featured { label } else { input[1] };
            input = &input[2..];
            let mut seen = HashSet::new();
            let symbols = list(&mut input)
                .iter()
                .copied()
                .filter(|v| *v != 0 && seen.insert(*v))
                .collect();
            groups.push(Group {
                origin: 0,
                id,
                name,
                symbols,
            });
        }
        if !groups.iter().any(|g| g.id == featured) {
            let symbols = if has_legacy {
                legacy
            } else if groups.is_empty() {
                base
            } else {
                &[]
            };
            groups.insert(
                0,
                Group {
                    origin: 0,
                    id: featured,
                    name: label,
                    symbols: symbols.iter().copied().filter(|&v| v != 0).collect(),
                },
            );
        }
        let selected = if groups.iter().any(|g| g.id == selected) {
            selected
        } else {
            featured
        };
        let mut output = vec![selected, groups.len() as u32];
        for g in groups {
            output.extend([g.id, g.name, g.symbols.len() as u32]);
            output.extend(g.symbols);
        }
        output.extend(
            input
                .iter()
                .enumerate()
                .filter(|(_, valid)| **valid != 0)
                .take(4)
                .map(|(i, _)| i as u32),
        );
        s.buffer = output;
        s.buffer.len()
    })
}
