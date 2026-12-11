//! Browser entry selection. The URL parser and link navigation belong to the browser.
use std::cell::RefCell;
thread_local! {static INPUT:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};}

#[no_mangle]
pub extern "C" fn entry_input(size: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|buf| {
        buf.resize(size, 0);
        buf.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn entry_route(path_len: usize, view_len: usize, intent: bool, public: bool) -> u8 {
    INPUT.with_borrow(|bytes| {
        let Some(path) = bytes.get(..path_len) else {
            return 0;
        };
        let rest = &bytes[path_len..];
        let Some(view) = rest.get(..view_len) else {
            return 0;
        };
        let settings = &rest[view_len..];
        if view == b"indicator-guide" {
            return 1;
        }
        let sensitive = path == b"/trade"
            || (path == b"/chart"
                && (intent
                    || view == b"api"
                    || matches!(
                        settings,
                        b"notifications" | b"connection" | b"agents" | b"cache"
                    )));
        if public && sensitive {
            2
        } else if !public && (path == b"/chart" || path == b"/trade") {
            3
        } else {
            0
        }
    })
}

fn local_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if matches!(host, "localhost" | "::1")
        || host.ends_with(".local")
        || ["127.", "10.", "192.168.", "169.254."]
            .iter()
            .any(|prefix| host.starts_with(prefix))
    {
        return true;
    }
    if let Some(suffix) = host.strip_prefix("172.") {
        if let Some((part, _)) = suffix.split_once('.') {
            if part.len() == 2 && part.parse::<u8>().is_ok_and(|n| (16..=31).contains(&n)) {
                return true;
            }
        }
    }
    host.contains(':')
        && (host.starts_with("fc")
            || host.starts_with("fd")
            || ["fe8", "fe9", "fea", "feb"]
                .iter()
                .any(|prefix| host.starts_with(prefix)))
}

#[no_mangle]
pub extern "C" fn entry_origin(
    https: bool,
    http: bool,
    authenticated: bool,
    same_lan: bool,
    configured: bool,
) -> u8 {
    if https && authenticated {
        return 0;
    }
    if http && (same_lan || INPUT.with_borrow(|buf| std::str::from_utf8(buf).is_ok_and(local_host)))
    {
        return 1;
    }
    if configured {
        return 2;
    }
    if https {
        0
    } else {
        3
    }
}
