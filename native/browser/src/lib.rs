//! Browser business state. A WASM instance belongs to one mounted application.
use std::cell::RefCell;

#[derive(Clone, Copy, Default)]
enum Theme {
    #[default]
    Dark = 1,
    Light = 2,
}

impl Theme {
    fn shared(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Dark),
            2 => Some(Self::Light),
            _ => None,
        }
    }

    fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

#[derive(Default)]
struct ThemeSync {
    display: Theme,
    saved: Theme,
    ready: bool,
    writing: bool,
    next_ticket: u32,
    reading: Option<u32>,
    error: u8,
}

thread_local! { static STATE: RefCell<ThemeSync> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn theme_init(light: bool) {
    let saved = if light { Theme::Light } else { Theme::Dark };
    STATE.with_borrow_mut(|s| {
        *s = ThemeSync {
            display: saved,
            saved,
            ..ThemeSync::default()
        }
    });
}

#[no_mangle]
pub extern "C" fn theme_read(hidden: bool) -> u32 {
    STATE.with_borrow_mut(|s| {
        if hidden || s.writing || s.reading.is_some() {
            return 0;
        }
        s.next_ticket = s.next_ticket.wrapping_add(1).max(1);
        s.reading = Some(s.next_ticket);
        s.next_ticket
    })
}

#[no_mangle]
pub extern "C" fn theme_cancel_read() {
    STATE.with_borrow_mut(|s| s.reading = None);
}

#[no_mangle]
pub extern "C" fn theme_read_complete(ticket: u32, result: u8) {
    STATE.with_borrow_mut(|s| {
        if s.reading != Some(ticket) {
            return;
        }
        s.reading = None;
        if let Some(value) = Theme::shared(result) {
            s.saved = value;
            s.display = value;
            s.ready = true;
            s.error = 0;
        } else if result == 3 {
            s.ready = true;
            s.error = 1;
        }
    });
}

#[no_mangle]
pub extern "C" fn theme_write() -> u8 {
    STATE.with_borrow_mut(|s| {
        if !s.ready || s.writing {
            return 0;
        }
        s.reading = None;
        s.writing = true;
        s.error = 0;
        s.display = s.display.toggle();
        s.display as u8
    })
}

#[no_mangle]
pub extern "C" fn theme_write_complete(result: u8) {
    STATE.with_borrow_mut(|s| {
        if !s.writing {
            return;
        }
        if let Some(value) = Theme::shared(result) {
            s.saved = value;
        } else {
            s.error = 2;
        }
        s.display = s.saved;
        s.writing = false;
    });
}

#[no_mangle]
pub extern "C" fn theme_value() -> u8 {
    STATE.with_borrow(|s| s.display as u8)
}
#[no_mangle]
pub extern "C" fn theme_ready() -> bool {
    STATE.with_borrow(|s| s.ready)
}
#[no_mangle]
pub extern "C" fn theme_saving() -> bool {
    STATE.with_borrow(|s| s.writing)
}
#[no_mangle]
pub extern "C" fn theme_error() -> u8 {
    STATE.with_borrow(|s| s.error)
}

mod book;
mod capital;
mod capital_controls;
mod fibonacci;
mod flow;
mod flow_options;
mod flow_view;
mod guide;

mod entry;
mod guide_text;
mod indicator_controls;
#[path = "../../indicators/src/parameters.rs"]
mod indicator_schema;
mod indicator_parameters;
mod js_text;
mod monitor_list;
mod monitor_status;
mod monitor_timing;
mod plan_analysis;
mod plan_candidates;
mod plan_controls;
mod plan_draft;
mod plan_history;
mod plan_autofill;
mod plan_editor;
mod plan_import;
#[path = "../../storage/src/ledger_instrument.rs"]
#[allow(dead_code)]
mod ledger_instrument;
mod operator_login;
mod scan_audit;
mod scan_history;
mod scan_rules;
mod scan_history_html;
mod scan_panel;
mod security_search;
mod watch_quote;
mod watchlist;
mod workspace;
mod workspace_tiles;
mod workspace_navigation;
mod workspace_templates;
mod strategy_editor;
mod drawing_edits;
mod plan_inheritance;
mod indicator_rules;
mod drawing_records;
mod market_v2;
mod chart_interaction;
mod scanner_editor;
mod workspace_defaults;
mod workspace_quotes;

#[cfg(target_arch = "wasm32")]
mod agent_panel;
mod analytics_view;
mod api_management;
mod cache_panel;
mod chip_summary;
mod depth_panel;
mod drawing_access;
mod drawing_scope;
mod drawing_groups;
mod drawing_values;
mod limit_board;
mod notification_panel;
mod opend_panel;
#[cfg(target_arch = "wasm32")]
mod radar_catalog;
mod analysis_form;
mod report_archive;
mod candle_settings;
mod chart_feed;
mod plot;
mod main_marks;
#[path = "../../storage/src/review_tokens.rs"]
mod review_tokens;
mod review;
mod paper;
mod review_dashboard;
mod trade_book;
