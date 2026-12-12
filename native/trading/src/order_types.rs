//! The broker and the browser agree on the orders that may be changed.
pub const ACTIVE: &[&str] = &[
    "UNSUBMITTED",
    "WAITING_SUBMIT",
    "SUBMITTING",
    "SUBMITTED",
    "FILLED_PART",
    "CANCELLING_PART",
    "CANCELLING_ALL",
    "DISABLED",
];
pub const KINDS: &[&str] = &[
    "NORMAL",
    "MARKET",
    "STOP",
    "STOP_LIMIT",
    "TRAILING_STOP",
    "TRAILING_STOP_LIMIT",
];
pub const MODIFIABLE: &[&str] = &["NORMAL", "STOP", "STOP_LIMIT"];
