use super::{Graph, Number, Row};
use crate::{
    extra::{Line, Point},
    SumMode,
};
use std::cell::RefCell;

thread_local! {
    static SOURCE:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
    static GRAPH:RefCell<Option<Graph>>=const{RefCell::new(None)};
    static INPUT:RefCell<Vec<[f64;11]>>=const{RefCell::new(Vec::new())};
}
#[no_mangle]
pub extern "C" fn tdx_source(size: usize) -> *mut u8 {
    SOURCE.with_borrow_mut(|v| {
        v.resize(size, 0);
        v.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tdx_compile() -> bool {
    let Some(graph) = SOURCE.with_borrow(|v| Graph::compile(v)) else {
        return false;
    };
    GRAPH.replace(Some(graph));
    true
}
#[no_mangle]
pub extern "C" fn tdx_rows(n: usize) -> *mut [f64; 11] {
    INPUT.with_borrow_mut(|v| {
        v.resize(n, [0.; 11]);
        v.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn tdx_compute(plan: usize) -> *const f64 {
    let lines = GRAPH.with_borrow(|g| {
        INPUT.with_borrow(|input| {
            let rows: Vec<_> = input
                .iter()
                .map(|v| {
                    let present = v[8] as u32;
                    Row {
                        values: std::array::from_fn(|i| {
                            if present & (1 << i) != 0 {
                                Number::Float(v[i])
                            } else {
                                Number::Gap
                            }
                        }),
                        time: Some(v[9]),
                        mainland: v[10] != 0.,
                    }
                })
                .collect();
            g.as_ref()?.evaluate(plan, &rows, SumMode::Browser)
        })
    });
    let Some(lines) = lines else {
        return std::ptr::null();
    };
    crate::extra_browser::pack(
        lines
            .into_iter()
            .map(|l| {
                Line(
                    "",
                    l.into_iter()
                        .map(|n| {
                            if n.present() {
                                Point::Number(n.number())
                            } else {
                                Point::Gap
                            }
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}
