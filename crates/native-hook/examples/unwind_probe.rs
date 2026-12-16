//! Exercise the hook's release unwind settings outside the Rust test harness.
use std::cell::RefCell;
use std::hint::black_box;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;

const SENTINEL: &str = "fm27-unwind-probe-sentinel";
type DropLog = Rc<RefCell<Vec<&'static str>>>;

struct Guard(&'static str, DropLog);

impl Drop for Guard {
    fn drop(&mut self) {
        self.1.borrow_mut().push(self.0);
    }
}

#[inline(never)]
fn inner_frame(log: &DropLog, should_panic: bool) {
    let _guard = Guard("inner", Rc::clone(log));
    if black_box(should_panic) {
        panic::panic_any(SENTINEL);
    }
}

#[inline(never)]
fn outer_frame(log: &DropLog, should_panic: bool) {
    let _guard = Guard("outer", Rc::clone(log));
    inner_frame(log, should_panic);
}

fn main() {
    assert!(cfg!(panic = "unwind"), "unwind_probe requires panic=unwind");
    let log = DropLog::default();

    // Keep the expected panic out of the release log, then restore failure diagnostics.
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let result = panic::catch_unwind(AssertUnwindSafe(|| outer_frame(&log, true)));
    panic::set_hook(hook);
    assert!(
        matches!(result, Err(payload) if payload.downcast_ref::<&str>() == Some(&SENTINEL)),
        "expected the unwind probe sentinel"
    );
    assert!(log.borrow().as_slice() == ["inner", "outer"]);

    log.borrow_mut().clear();
    outer_frame(&log, false);
    assert!(log.borrow().as_slice() == ["inner", "outer"]);
    println!("unwind_probe: OK");
}
