//! Display fields for each row in the watchlist, preserving browser UTF-16 names.
use crate::analytics_view::number;
use std::cell::RefCell;

#[derive(Default)]
struct QuoteRow {
    input: Vec<u16>,
    fields: [Vec<u16>; 11],
}
thread_local! {static ROW:RefCell<QuoteRow>=RefCell::default();}

#[no_mangle]
pub extern "C" fn quote_row_input(len: usize) -> *mut u16 {
    ROW.with_borrow_mut(|r| {
        r.input.resize(len, 0);
        r.input.as_mut_ptr()
    })
}

fn percent(n: f64, present: bool) -> String {
    if !present {
        return "—".into();
    }
    format!("{}{}%", if n > 0. { "+" } else { "" }, number(n, 2))
}

#[no_mangle]
pub extern "C" fn quote_row_tone(n: f64, present: bool) -> u32 {
    if !present || n == 0. {
        0
    } else if n > 0. {
        1
    } else {
        2
    }
}

/// The three input strings are contiguous UTF-16. No name or symbol is interpolated into markup.
#[no_mangle]
pub extern "C" fn quote_row_project(
    symbol_len: usize,
    name_len: usize,
    us: bool,
    favorite: bool,
    present: u32,
    price: f64,
    change: f64,
    after_price: f64,
    after_change: f64,
    night_price: f64,
    night_change: f64,
) -> u32 {
    ROW.with_borrow_mut(|row| {
        let QuoteRow { input, fields } = row;
        let (symbol, rest) = input.split_at(symbol_len);
        let (name, updated) = rest.split_at(name_len);
        let ticker = &symbol[symbol
            .iter()
            .position(|&c| c == b'.' as u16)
            .map_or(0, |i| i + 1)..];
        let label = if !us && name.iter().any(|c| (0x3400..=0x9fff).contains(c)) {
            name
        } else {
            ticker
        };
        let caption = if !us || name.is_empty() { symbol } else { name };
        let price = if present & 1 == 0 {
            "—".into()
        } else {
            format!("{}{}", if us { "$" } else { "¥" }, number(price, crate::market_v2::quote_digits(&String::from_utf16_lossy(symbol))))
        };
        let change = percent(change, present & 2 != 0);
        let favorite_text = if favorite {
            "从精选移除"
        } else {
            "加入精选"
        };
        for field in fields.iter_mut() {
            field.clear();
        }
        fields[0].extend_from_slice(label);
        fields[1].extend_from_slice(caption);
        fields[2].extend(price.encode_utf16());
        fields[3].extend(change.encode_utf16());
        fields[4].extend("查看 ".encode_utf16());
        fields[4].extend_from_slice(label);
        fields[4].extend("（".encode_utf16());
        fields[4].extend_from_slice(symbol);
        fields[4].extend(format!("），{price}，{change}").encode_utf16());
        if updated.is_empty() {
            fields[5].extend_from_slice(symbol)
        } else {
            fields[5].extend("报价更新：".encode_utf16());
            fields[5].extend_from_slice(updated);
        }
        fields[6].extend(favorite_text.encode_utf16());
        fields[7].extend(favorite_text.encode_utf16());
        fields[7].extend(" · ".encode_utf16());
        fields[7].extend_from_slice(symbol);
        fields[8].extend("从当前分组移除 ".encode_utf16());
        fields[8].extend_from_slice(symbol);
        fields[9].extend(percent(after_change, present & 4 != 0).encode_utf16());
        fields[10].extend(percent(night_change, present & 8 != 0).encode_utf16());
        u32::from(us && after_price > 0.) | (u32::from(us && night_price > 0.) << 1)
    })
}
#[no_mangle]
pub extern "C" fn quote_row_field(index: usize) -> *const u16 {
    ROW.with_borrow(|r| r.fields[index].as_ptr())
}
#[no_mangle]
pub extern "C" fn quote_row_length(index: usize) -> usize {
    ROW.with_borrow(|r| r.fields[index].len())
}
