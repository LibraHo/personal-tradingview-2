//! Coordinate linked charts without reflecting a range or crosshair update back
//! to its source. Delayed host notifications can arrive after the initial call.
use std::cell::RefCell;

const SETTLE_MS: f64 = 350.0;
#[derive(Clone, Copy)]
struct View {
    id: u32,
    ready: bool,
    quiet_until: f64,
}

#[derive(Default)]
struct Links {
    views: Vec<View>,
    busy: bool,
}
impl Links {
    fn enter(&mut self) -> bool {
        if self.busy {
            false
        } else {
            self.busy = true;
            true
        }
    }
    fn enter_range(&mut self, id: u32, interaction: bool, now: f64) -> bool {
        interaction
            && self
                .views
                .iter()
                .find(|v| v.id == id)
                .is_some_and(|v| v.ready && now >= v.quiet_until)
            && self.enter()
    }
    fn ready(&mut self, id: u32, ready: bool, now: f64) {
        if let Some(view) = self.views.iter_mut().find(|v| v.id == id) {
            if ready && (!view.ready || !view.quiet_until.is_finite()) {
                view.quiet_until = now + SETTLE_MS
            }
            view.ready = ready;
        }
    }
    fn receive_range(&mut self, source: u32, target: u32, now: f64) -> bool {
        if source == target {
            return false;
        }
        if let Some(view) = self.views.iter_mut().find(|v| v.id == target) {
            if view.ready {
                view.quiet_until = now + SETTLE_MS;
                return true;
            }
        }
        false
    }
}
thread_local! {static LINKS:RefCell<Links>=RefCell::default();}

#[no_mangle]
pub extern "C" fn link_register(id: u32) {
    LINKS.with_borrow_mut(|g| {
        g.views.retain(|v| v.id != id);
        g.views.push(View {
            id,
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
    LINKS.with_borrow_mut(|g| {
        if let Some(v) = g.views.iter_mut().find(|v| v.id == id) {
            v.quiet_until = now + SETTLE_MS
        }
    });
}
#[no_mangle]
pub extern "C" fn link_busy() -> bool {
    LINKS.with_borrow(|g| g.busy)
}
#[no_mangle]
pub extern "C" fn link_enter() -> bool {
    LINKS.with_borrow_mut(Links::enter)
}
#[no_mangle]
pub extern "C" fn link_enter_range(id: u32, interaction: bool, now: f64) -> bool {
    LINKS.with_borrow_mut(|g| g.enter_range(id, interaction, now))
}
#[no_mangle]
pub extern "C" fn link_receive_range(source: u32, target: u32, now: f64) -> bool {
    LINKS.with_borrow_mut(|g| g.receive_range(source, target, now))
}
#[no_mangle]
pub extern "C" fn link_can_project(target: u32) -> bool {
    LINKS.with_borrow(|g| g.views.iter().any(|v| v.id == target && v.ready))
}
#[no_mangle]
pub extern "C" fn link_leave() {
    LINKS.with_borrow_mut(|g| g.busy = false);
}
