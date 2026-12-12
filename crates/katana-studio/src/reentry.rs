//! Visibility for UI callbacks that are skipped because the app is already borrowed.

use std::cell::{Cell, RefCell};

thread_local! {
    // per thread: the app lives on the UI thread, and parallel tests keep their own count
    static DROPPED: Cell<u32> = const { Cell::new(0) };
}

/// Runs `f` on the cell's contents unless it is already borrowed.
/// A skipped call is counted, logged as one line, and reported as `false`.
pub(crate) fn run_exclusive<T>(cell: &RefCell<T>, f: impl FnOnce(&mut T)) -> bool {
    match cell.try_borrow_mut() {
        Ok(mut v) => {
            f(&mut v);
            true
        }
        Err(_) => {
            let n = DROPPED.with(|d| {
                d.set(d.get().wrapping_add(1));
                d.get()
            });
            eprintln!(
                "haze: a UI callback was dropped because the app was busy (re-entrant call #{n})"
            );
            false
        }
    }
}

/// Number of callbacks dropped so far on this thread.
#[cfg(test)]
pub(crate) fn dropped_callbacks() -> u32 {
    DROPPED.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_when_free() {
        let c = RefCell::new(0);
        let before = dropped_callbacks();
        assert!(run_exclusive(&c, |v| *v += 1));
        assert_eq!(*c.borrow(), 1);
        assert_eq!(dropped_callbacks(), before);
    }

    #[test]
    fn drops_and_counts_when_busy() {
        let c = RefCell::new(0);
        let _busy = c.borrow_mut();
        let before = dropped_callbacks();
        assert!(!run_exclusive(&c, |_| unreachable!("must not run")));
        assert_eq!(dropped_callbacks(), before + 1);
    }
}
