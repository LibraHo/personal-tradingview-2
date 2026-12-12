//! A linked update belongs to its original group of live panes. Host calls may
//! synchronously trigger other notifications, remove panes, or replace a chart.
use std::cell::RefCell;

const SETTLE_MS: f64 = 350.0;
#[derive(Clone, Copy)]
struct View {
    id: u32,
    registered: u64,
    ready: bool,
    quiet_until: f64,
}

struct Dispatch {
    source: u32,
    generation: u64,
}

#[derive(Default)]
struct Links {
    views: Vec<View>,
    generation: u64,
    dispatch: Option<Dispatch>,
}
impl Links {
    fn enter(&mut self, source: u32, range_at: Option<f64>) -> bool {
        if self.dispatch.is_some() {
            return false;
        }
        let Some(view) = self.views.iter().find(|v| v.id == source && v.ready) else {
            return false;
        };
        // Fitting a chart suppresses delayed range changes, not mouse moves.
        if range_at.is_some_and(|now| now < view.quiet_until) {
            return false;
        }
        self.dispatch = Some(Dispatch {
            source,
            generation: self.generation,
        });
        true
    }
    fn target(&self, id: u32) -> Option<&View> {
        let active = self.dispatch.as_ref()?;
        if id == active.source {
            return None;
        }
        let live = |id| {
            self.views
                .iter()
                .find(|v| v.id == id && v.registered <= active.generation)
        };
        live(active.source)?.ready.then_some(())?;
        live(id)
    }
    fn ready(&mut self, id: u32, ready: bool, now: f64) {
        if let Some(view) = self.views.iter_mut().find(|v| v.id == id) {
            if ready && (!view.ready || !view.quiet_until.is_finite()) {
                view.quiet_until = now + SETTLE_MS
            }
            view.ready = ready;
        }
    }
    fn receive_range(&mut self, target: u32, now: f64) -> bool {
        if !self.target(target).is_some_and(|v| v.ready) {
            return false;
        }
        self.defer(target, now);
        true
    }
    fn defer(&mut self, id: u32, now: f64) {
        if let Some(v) = self.views.iter_mut().find(|v| v.id == id) {
            v.quiet_until = now + SETTLE_MS
        }
    }
}
thread_local! {static LINKS:RefCell<Links>=RefCell::default();}

#[no_mangle]
pub extern "C" fn link_register(id: u32) {
    LINKS.with_borrow_mut(|g| {
        g.views.retain(|v| v.id != id);
        g.generation += 1;
        g.views.push(View {
            id,
            registered: g.generation,
            ready: false,
            quiet_until: f64::INFINITY,
        });
    });
}
#[no_mangle]
pub extern "C" fn link_remove(id: u32) {
    LINKS.with_borrow_mut(|g| g.views.retain(|v| v.id != id));
}
#[no_mangle]
pub extern "C" fn link_ready(id: u32, ready: bool, now: f64) {
    LINKS.with_borrow_mut(|g| g.ready(id, ready, now));
}
#[no_mangle]
pub extern "C" fn link_defer(id: u32, now: f64) {
    LINKS.with_borrow_mut(|g| g.defer(id, now));
}
#[no_mangle]
pub extern "C" fn link_busy() -> bool {
    LINKS.with_borrow(|g| g.dispatch.is_some())
}
#[no_mangle]
pub extern "C" fn link_enter_cross(source: u32) -> bool {
    LINKS.with_borrow_mut(|g| g.enter(source, None))
}
#[no_mangle]
pub extern "C" fn link_enter_range(id: u32, interaction: bool, now: f64) -> bool {
    interaction && LINKS.with_borrow_mut(|g| g.enter(id, Some(now)))
}
#[no_mangle]
pub extern "C" fn link_receive_range(target: u32, now: f64) -> bool {
    LINKS.with_borrow_mut(|g| g.receive_range(target, now))
}
#[no_mangle]
pub extern "C" fn link_can_project(target: u32) -> bool {
    LINKS.with_borrow(|g| g.target(target).is_some_and(|v| v.ready))
}

// 0 = skip stale/self, 1 = clear, 2 = project. NaN denotes a missing
// coordinate, e.g. the target's trading calendar has no matching timestamp.
#[no_mangle]
pub extern "C" fn link_cross_action(target: u32, x: f64, price: f64) -> u32 {
    LINKS.with_borrow(|g| match g.target(target) {
        None => 0,
        Some(v) if v.ready && x.is_finite() && price.is_finite() => 2,
        Some(_) => 1,
    })
}
#[no_mangle]
pub extern "C" fn link_leave() {
    LINKS.with_borrow_mut(|g| g.dispatch = None);
}
