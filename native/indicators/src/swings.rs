//! Confirmed five-candle pivots and the alternating anchors used in chart analysis.
//! Each anchor references the original OHLC row and its high (2) or low (3).
pub type Anchor = (usize, usize);
pub const RETRACEMENTS: [f64; 7] = [0., 0.236, 0.382, 0.5, 0.618, 0.786, 1.];
pub const EXTENSIONS: [f64; 2] = [1.272, 1.618];

pub fn pivots(rows: &[(f64, f64)]) -> Vec<Anchor> {
    let mut result = Vec::new();
    for (start, five) in rows.windows(5).enumerate() {
        let (high, low) = five[2];
        let others = [five[0], five[1], five[3], five[4]];
        let peak = others.iter().all(|v| high > v.0);
        let trough = others.iter().all(|v| low < v.1);
        if peak != trough {
            result.push((start + 2, if peak { 2 } else { 3 }));
        }
    }
    result
}

pub fn chain(rows: &[(f64, f64)], items: Vec<Anchor>) -> Option<Vec<Anchor>> {
    if items
        .iter()
        .any(|&(i, c)| i >= rows.len() || !matches!(c, 2 | 3))
    {
        return None;
    }
    let mut chain: Vec<(usize, usize)> = Vec::new();
    for (index, column) in items {
        let Some(&(last, kind)) = chain.last() else {
            chain.push((index, column));
            continue;
        };
        let (high, low) = rows[index];
        let (prev_high, prev_low) = rows[last];
        if column == kind {
            if (column == 2 && high >= prev_high) || (column == 3 && low <= prev_low) {
                *chain.last_mut().unwrap() = (index, column);
            }
        } else if index >= last + 4
            && ((column == 2 && high > prev_low) || (column == 3 && low < prev_high))
        {
            chain.push((index, column));
        }
    }
    Some(chain.split_off(chain.len().saturating_sub(7)))
}
