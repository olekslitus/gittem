//! Advisory locks on files: let go when the process does, however it ends.

use std::fs::File;
use std::os::unix::io::AsRawFd;
use std::path::Path;

/// A lock on a file; dropped when the process lets go or dies.
pub struct Lock {
    pub file: File,
}

impl Drop for Lock {
    fn drop(&mut self) {
        release(&self.file);
    }
}

/// Not only by closing the file: a program another thread is starting right now has it open too
/// for a moment, and the lock would seem held until then.
pub fn release(f: &File) {
    // SAFETY: a system call on a file that is open here.
    unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
}

/// Lock an open file. False: another holds it (or, with `wait`, it can't be locked).
pub fn take(f: &File, exclusive: bool, wait: bool) -> bool {
    let mut op = if exclusive { libc::LOCK_EX } else { libc::LOCK_SH };
    if !wait {
        op |= libc::LOCK_NB;
    }
    // SAFETY: as above.
    unsafe { libc::flock(f.as_raw_fd(), op) == 0 }
}

pub fn lock(path: &Path, exclusive: bool, wait: bool) -> Option<Lock> {
    let _ = std::fs::create_dir_all(path.parent()?);
    let file = File::options().create(true).truncate(false).write(true).open(path).ok()?;
    take(&file, exclusive, wait).then_some(Lock { file })
}
