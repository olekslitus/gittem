//! Work that nobody waits for any more: a thread that answers someone notes until when, and long
//! work asks between its steps whether to go on.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Until when an answer is of use, and whether whoever asked has left.
#[derive(Clone, Debug)]
pub struct Until {
    pub at: Instant,
    pub gone: Arc<AtomicBool>,
}

impl Until {
    pub fn over(&self) -> bool {
        self.gone.load(Ordering::Relaxed) || Instant::now() >= self.at
    }
}

thread_local! {
    static UNTIL: RefCell<Option<Until>> = const { RefCell::new(None) };
}

/// Run `f` on this thread as work for an answer that is of use `until` then.
pub fn scope<T>(until: Until, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Until>);
    impl Drop for Back {
        fn drop(&mut self) {
            UNTIL.with(|u| *u.borrow_mut() = self.0.take());
        }
    }
    let _back = Back(UNTIL.with(|u| u.borrow_mut().replace(until)));
    f()
}

/// Fails once nobody waits for this thread's work. Outside [`scope`] it never does.
pub fn check() -> anyhow::Result<()> {
    let over = UNTIL.with(|u| u.borrow().as_ref().is_some_and(Until::over));
    anyhow::ensure!(!over, "stopped: nobody waits for this any more");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn work_ends_with_its_time_or_its_asker() {
        assert!(check().is_ok());
        let gone = Arc::new(AtomicBool::new(false));
        let until = |after| Until { at: Instant::now() + after, gone: gone.clone() };
        assert!(scope(until(Duration::ZERO), check).is_err());
        scope(until(Duration::from_secs(60)), || {
            assert!(check().is_ok());
            gone.store(true, Ordering::Relaxed);
            assert!(check().is_err());
        });
        assert!(check().is_ok(), "only within the scope");
    }
}
