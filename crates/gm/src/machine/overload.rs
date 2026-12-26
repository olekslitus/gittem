//! Whether this machine has far more to do than it can: programs then wait for their turn, and a
//! test that times out says little about the code.

use std::fmt;

/// Work waiting per core from which on it is overloaded. A build or a test run of its own keeps
/// each core busy with about one.
const PER_CORE: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overload {
    /// The load average of the last minute.
    pub load: f64,
    pub cores: u32,
}

impl fmt::Display for Overload {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "load {:.0} on {} cores", self.load, self.cores)
    }
}

/// This machine, when it's overloaded now.
pub fn now() -> Option<Overload> {
    #[cfg(test)]
    if let Some(load) = tests::LOAD.get() {
        return of(load, 10);
    }
    of(sysinfo::System::load_average().ok()?.one, cores())
}

fn of(load: f64, cores: u32) -> Option<Overload> {
    (load >= PER_CORE * f64::from(cores)).then_some(Overload { load, cores })
}

/// All of the machine's: the load is the whole machine's too, also in a container that gets less.
pub fn cores() -> u32 {
    #[cfg(unix)]
    // SAFETY: asks for a number.
    if let Ok(n @ 1..) = u32::try_from(unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }) {
        return n;
    }
    super::cpus()
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    thread_local! {
        /// The load this thread's test pretends there is, on 10 cores.
        pub static LOAD: Cell<Option<f64>> = const { Cell::new(None) };
    }

    #[test]
    fn a_busy_machine_isnt_overloaded() {
        assert_eq!(super::of(14.0, 12), None);
        assert_eq!(super::of(104.2, 12).unwrap().to_string(), "load 104 on 12 cores");
    }
}
