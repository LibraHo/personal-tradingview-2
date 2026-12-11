//! Limit-price suggestions for the browser's trading ticket. No broker requests.
use std::cell::RefCell;

const MID: u8 = 1;
const BUY: u8 = 2;
const SELL: u8 = 3;

#[derive(Default)]
struct Levels {
    bids: Vec<f64>,
    asks: Vec<f64>,
}

thread_local! { static LEVELS: RefCell<Levels> = RefCell::default(); }

fn fresh(stamp: f64, now: f64) -> bool {
    stamp.is_finite() && stamp <= now + 2.0 && now - stamp <= 6.0
}

#[no_mangle]
pub extern "C" fn book_begin(
    same_symbol: bool,
    active: bool,
    read_at: f64,
    now: f64,
    source: u8,
    has_bid: bool,
    bid_at: f64,
    has_ask: bool,
    ask_at: f64,
) -> u8 {
    if !same_symbol {
        return 1;
    }
    if !active {
        return 2;
    }
    if !fresh(read_at, now) {
        return 3;
    }
    if (source != SELL && has_bid && !fresh(bid_at, now))
        || (source != BUY && has_ask && !fresh(ask_at, now))
    {
        return 4;
    }
    LEVELS.with_borrow_mut(|v| {
        v.bids.clear();
        v.asks.clear();
    });
    0
}

#[no_mangle]
pub extern "C" fn book_level(side: u8, price: f64, quantity: f64) {
    if price.is_finite() && price > 0.0 && quantity > 0.0 {
        LEVELS.with_borrow_mut(|v| match side {
            BUY => v.bids.push(price),
            SELL => v.asks.push(price),
            _ => (),
        });
    }
}

#[no_mangle]
pub extern "C" fn book_price(source: u8, rank: f64) -> f64 {
    LEVELS.with_borrow_mut(|v| {
        let raw = if source == MID {
            let (Some(bid), Some(ask)) = (
                v.bids.iter().copied().max_by(f64::total_cmp),
                v.asks.iter().copied().min_by(f64::total_cmp),
            ) else {
                return -5.0;
            };
            if bid > ask {
                return -6.0;
            }
            (bid + ask) / 2.0
        } else {
            let prices = if source == BUY {
                v.bids.sort_unstable_by(|a, b| b.total_cmp(a));
                &mut v.bids
            } else {
                v.asks.sort_unstable_by(f64::total_cmp);
                &mut v.asks
            };
            prices.dedup();
            if rank < 1.0 || rank > prices.len() as f64 || rank.fract() != 0.0 {
                return -7.0;
            }
            prices[rank as usize - 1]
        };
        let scale = if raw >= 1.0 { 100.0 } else { 10000.0 };
        let rounded = ((raw + f64::EPSILON * raw) * scale).round() / scale;
        if rounded <= 0.0 {
            -8.0
        } else {
            rounded
        }
    })
}
