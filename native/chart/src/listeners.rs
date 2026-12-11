//! Ordered chart subscriptions, derived from TradingView Lightweight Charts 5.2.1 (Apache-2.0).
//! The host keeps the callback objects so plugins observe the original receiver and arguments.
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

#[derive(Default)]
struct Registry {
    next: u32,
    channels: HashMap<u32, Vec<i32>>,
    ids: Vec<i32>,
    selection: Vec<i32>,
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}

#[no_mangle]
pub extern "C" fn listeners_create() -> u32 {
    REGISTRY.with_borrow_mut(|s| {
        s.next += 1;
        s.channels.insert(s.next, vec![]);
        s.next
    })
}
#[no_mangle]
pub extern "C" fn listeners_add(channel: u32, token: i32) {
    REGISTRY.with_borrow_mut(|s| s.channels.get_mut(&channel).unwrap().push(token))
}
#[no_mangle]
pub extern "C" fn listeners_snapshot(channel: u32) -> *const i32 {
    REGISTRY.with_borrow_mut(|s| {
        s.ids.clone_from(&s.channels[&channel]);
        s.ids.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn listeners_selection(count: usize) -> *mut i32 {
    REGISTRY.with_borrow_mut(|s| {
        s.selection.resize(count, 0);
        s.selection.as_mut_ptr()
    })
}
// A callback receiver can have user-defined getters that edit subscriptions while
// the host tests identity. Only retire tokens that still belong to this channel.
#[no_mangle]
pub extern "C" fn listeners_remove(channel: u32, only_first: bool) -> usize {
    REGISTRY.with_borrow_mut(|s| {
        let keys: HashSet<_> = s.selection.iter().copied().collect();
        s.ids.clear();
        if let Some(rows) = s.channels.get_mut(&channel) {
            rows.retain(|&token| {
                let remove = keys.contains(&token) && (!only_first || s.ids.is_empty());
                if remove {
                    s.ids.push(token);
                }
                !remove
            });
        }
        s.ids.len()
    })
}
#[no_mangle]
pub extern "C" fn listeners_removed() -> *const i32 {
    REGISTRY.with_borrow(|s| s.ids.as_ptr())
}
#[no_mangle]
pub extern "C" fn listeners_drop(channel: u32) {
    REGISTRY.with_borrow_mut(|s| {
        s.channels.remove(&channel);
    })
}
