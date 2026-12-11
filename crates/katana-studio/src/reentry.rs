//! Visibility for UI callbacks that are skipped because the app is already borrowed.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

static DROPPED: AtomicU32 = AtomicU32::new(0);

/// Runs `f` on the cell's contents unless it is already borrowed.
/// A skipped call is counted, logged as one line, and reported as `false`.
pub(crate) fn run_exclusive<T>(cell: &RefCell<T>, f: impl FnOnce(&mut T)) -> bool {
    match cell.try_borrow_mut() {
        Ok(mut v) => {
            f(&mut v);
            true
        }
        Err(_) => {
            let n = DROPPED.fetch_add(1, Ordering::Relaxed) + 1;
            eprintln!(
                "haze: a UI callback was dropped because the app was busy (re-entrant call #{n})"
            );
            false
        }
    }
}

/// Number of callbacks dropped so far.
pub(crate) fn dropped_callbacks() -> u32 {
    DROPPED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_when_free() {
        let c = RefCell::new(0);
        assert!(run_exclusive(&c, |v| *v += 1));
        assert_eq!(*c.borrow(), 1);
    }

    #[test]
    fn drops_and_counts_when_busy() {
        let c = RefCell::new(0);
        let _busy = c.borrow_mut();
        let before = dropped_callbacks();
        assert!(!run_exclusive(&c, |_| unreachable!("must not run")));
        assert!(dropped_callbacks() > before);
    }
}
