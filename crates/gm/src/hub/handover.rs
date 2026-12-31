//! A hub starts anew without closing its ports: after an update of gm, or when it takes far more
//! memory than it should. The process replaces itself with the program now installed (the same
//! process id, so launchd and systemd see no end) and passes its listening sockets on. The system
//! keeps connections that arrive meanwhile, and the new hub answers them: a request takes a moment
//! longer and none is refused.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::watch;

/// Which sockets the next process has: `<pid>|<address>=<fd>,...|<child pid>,...`. With the id, a
/// program the hub starts doesn't take them for its own.
const PASSED: &str = "GITTEM_HANDOVER";
/// A connection that was just taken gets this long to say what it wants: closed before that, its
/// request would be lost.
const ARRIVE: Duration = Duration::from_millis(250);
/// Requests in progress get this long to finish.
const FINISH: Duration = Duration::from_secs(5);
/// After taking over, a question about code waits this long for the index instead of failing.
const LOADING: Duration = Duration::from_secs(20);

/// Every listening socket, by the address asked for.
static SOCKETS: Mutex<Vec<(SocketAddr, std::net::TcpListener)>> = Mutex::new(Vec::new());
static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
static TOOK_OVER: OnceLock<Instant> = OnceLock::new();

fn stop() -> &'static watch::Sender<bool> {
    static STOP: OnceLock<watch::Sender<bool>> = OnceLock::new();
    STOP.get_or_init(|| watch::channel(false).0)
}

/// Whether no more connections are taken. Comes before [`stop`].
fn closed() -> &'static watch::Sender<bool> {
    static CLOSED: OnceLock<watch::Sender<bool>> = OnceLock::new();
    CLOSED.get_or_init(|| watch::channel(false).0)
}

/// A listening socket that takes no more connections once `closed`: they wait in the system for
/// the next process.
pub struct Listening {
    socket: tokio::net::TcpListener,
    closed: watch::Receiver<bool>,
}

impl axum::serve::Listener for Listening {
    type Io = tokio::net::TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        tokio::select! {
            biased;
            true = async { self.closed.wait_for(|c| *c).await.is_ok() } => std::future::pending().await,
            c = axum::serve::Listener::accept(&mut self.socket) => c,
        }
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

fn asked() -> &'static tokio::sync::Notify {
    static ASKED: OnceLock<tokio::sync::Notify> = OnceLock::new();
    ASKED.get_or_init(Default::default)
}

/// Whether this process is about to be replaced: waits and event streams end, to begin again at
/// the next one.
pub fn is_stopping() -> bool {
    *stop().borrow()
}

/// Resolves when this process is about to be replaced.
pub async fn stopping() {
    let _ = stop().subscribe().wait_for(|s| *s).await;
}

/// Start anew, for `why`.
pub fn ask(why: &str) {
    tracing::warn!("starting anew: {why}");
    asked().notify_one();
}

/// Whether this process took over so recently that its indexes may still be loading.
pub fn loading() -> bool {
    TOOK_OVER.get().is_some_and(|t| t.elapsed() < LOADING)
}

/// What the process before this one passed on.
#[derive(Debug, Default, PartialEq)]
struct Passed {
    sockets: Vec<(SocketAddr, i32)>,
    children: Vec<i32>,
}

impl Passed {
    /// None: not for this process.
    fn parse(s: &str, pid: u32) -> Option<Passed> {
        let mut parts = s.split('|');
        if parts.next()?.parse() != Ok(pid) {
            return None;
        }
        let sockets = parts.next()?.split(',').filter_map(|p| {
            let (addr, fd) = p.rsplit_once('=')?;
            Some((addr.parse().ok()?, fd.parse().ok()?))
        });
        let children = parts.next().unwrap_or("").split(',').filter_map(|c| c.parse().ok());
        Some(Passed { sockets: sockets.collect(), children: children.collect() })
    }

    fn write(&self, pid: u32) -> String {
        let sockets: Vec<String> = self.sockets.iter().map(|(a, fd)| format!("{a}={fd}")).collect();
        let children: Vec<String> = self.children.iter().map(i32::to_string).collect();
        format!("{pid}|{}|{}", sockets.join(","), children.join(","))
    }
}

/// Take what was passed on. Call once, before the hub listens or starts a program.
pub fn begin() {
    if let Ok(p) = std::env::current_exe() {
        let _ = PROGRAM.set(p);
    }
    #[cfg(unix)]
    if let Some(p) = std::env::var(PASSED).ok().and_then(|s| Passed::parse(&s, std::process::id())) {
        let mut sockets = SOCKETS.lock().unwrap();
        for (addr, fd) in p.sockets {
            if let Some(l) = unix::socket(fd) {
                sockets.push((addr, l));
            }
        }
        let _ = TOOK_OVER.set(Instant::now());
        unix::reap(p.children);
    }
}

pub fn took_over() -> bool {
    TOOK_OVER.get().is_some()
}

/// Listen on `addr`, on the socket passed on when there is one.
pub fn listen(addr: SocketAddr) -> std::io::Result<Listening> {
    let mut sockets = SOCKETS.lock().unwrap();
    let had = sockets.iter().find(|(a, _)| *a == addr).and_then(|(_, l)| l.try_clone().ok());
    let l = match had {
        Some(l) => l,
        None => {
            let s = if addr.is_ipv4() { tokio::net::TcpSocket::new_v4() } else { tokio::net::TcpSocket::new_v6() }?;
            #[cfg(unix)]
            s.set_reuseaddr(true)?;
            s.bind(addr)?;
            let l = s.listen(1024)?.into_std()?;
            // Kept open beside the one that serves: that one is closed when the hub stops taking
            // connections, and the system then keeps the next ones here.
            sockets.push((addr, l.try_clone()?));
            l
        }
    };
    l.set_nonblocking(true)?;
    Ok(Listening { socket: tokio::net::TcpListener::from_std(l)?, closed: closed().subscribe() })
}

/// Resolves when a person or the hub itself asks to start anew and the installed program runs.
pub async fn wanted() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined2()) {
        loop {
            tokio::select! {
                _ = s.recv() => {}
                () = asked().notified() => {}
            }
            match runs().await {
                Ok(v) => {
                    tracing::info!("handing over to {v}");
                    return;
                }
                // The hub that runs is better than one that doesn't start.
                Err(e) => tracing::error!("the hub goes on as it is: {e:#}"),
            }
        }
    }
    std::future::pending::<()>().await;
}

/// The version of the installed program, when it starts.
#[cfg(unix)]
async fn runs() -> anyhow::Result<String> {
    let p = PROGRAM.get().ok_or_else(|| anyhow::anyhow!("it isn't known which program this is"))?;
    let run = tokio::process::Command::new(p).arg("--version").stdin(std::process::Stdio::null()).output();
    let o = tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .map_err(|_| anyhow::anyhow!("{} --version didn't answer", p.display()))?
        .map_err(|e| anyhow::anyhow!("{}: {e}", p.display()))?;
    anyhow::ensure!(o.status.success(), "{} --version failed: {}", p.display(), o.status);
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Stop taking connections and let the requests in progress finish.
pub async fn finish(served: &tokio::sync::Notify) {
    closed().send_replace(true);
    tokio::time::sleep(ARRIVE).await;
    stop().send_replace(true);
    let _ = tokio::time::timeout(FINISH, served.notified()).await;
}

/// Become the installed program, with the same arguments. Returns only when that failed.
#[cfg(unix)]
pub fn replace() -> std::io::Error {
    unix::replace()
}
#[cfg(not(unix))]
pub fn replace() -> std::io::Error {
    std::io::ErrorKind::Unsupported.into()
}

#[cfg(unix)]
mod unix {
    use super::{PASSED, PROGRAM, Passed, SOCKETS};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;

    fn close_on_exec(fd: i32, on: bool) -> bool {
        // SAFETY: fcntl on a number that may not be a file only reports an error.
        unsafe { libc::fcntl(fd, libc::F_SETFD, if on { libc::FD_CLOEXEC } else { 0 }) != -1 }
    }

    /// The listening socket with this number, if it is one.
    pub fn socket(fd: i32) -> Option<std::net::TcpListener> {
        if fd < 3 || !close_on_exec(fd, true) {
            return None;
        }
        // SAFETY: the process before this one left it open for this one alone, and nothing here has
        // taken it yet.
        let l = unsafe { std::net::TcpListener::from_raw_fd(fd) };
        l.local_addr().is_ok().then_some(l)
    }

    /// The programs the last process had started end sooner or later, and nobody waits for them.
    pub fn reap(children: Vec<i32>) {
        if children.is_empty() {
            return;
        }
        let wait = move || {
            let mut left = children;
            for second in 0..600 {
                // What the last hub had no time to stop: a checker, or git at a question nobody
                // waits for any more.
                if second == 1 {
                    // SAFETY: still this process's own children, not waited for yet, so the ids
                    // are theirs.
                    left.iter().for_each(|c| {
                        unsafe { libc::kill(*c, libc::SIGTERM) };
                    });
                }
                // SAFETY: waitpid on ids of this process's own children; others give an error.
                left.retain(|c| unsafe { libc::waitpid(*c, std::ptr::null_mut(), libc::WNOHANG) } == 0);
                if left.is_empty() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        };
        std::thread::Builder::new().name("gm-reap".into()).spawn(wait).ok();
    }

    fn children() -> Vec<i32> {
        let me = std::process::id().to_string();
        let out = std::process::Command::new("pgrep").args(["-P", &me]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.trim().parse().ok()).collect())
            .unwrap_or_default()
    }

    pub fn replace() -> std::io::Error {
        let Some(program) = PROGRAM.get() else { return std::io::ErrorKind::NotFound.into() };
        let children = children();
        let sockets = SOCKETS.lock().unwrap();
        let open = sockets.iter().filter(|(_, l)| close_on_exec(l.as_raw_fd(), false));
        let passed = Passed { sockets: open.map(|(a, l)| (*a, l.as_raw_fd())).collect(), children };
        let mut c = std::process::Command::new(program);
        c.args(std::env::args_os().skip(1)).env(PASSED, passed.write(std::process::id())).exec()
    }
}

#[cfg(test)]
mod tests {
    use axum::serve::Listener;

    use super::*;

    #[test]
    fn what_is_passed_on_is_for_one_process() {
        let p = Passed {
            sockets: vec![("127.0.0.1:7420".parse().unwrap(), 9), ("[::1]:7421".parse().unwrap(), 12)],
            children: vec![41, 42],
        };
        let s = p.write(7);
        assert_eq!(Passed::parse(&s, 7), Some(p));
        assert_eq!(Passed::parse(&s, 8), None, "a program the hub starts");
        assert_eq!(Passed::parse("7||", 7), Some(Passed::default()));
        assert_eq!(Passed::parse("", 7), None);
    }

    #[tokio::test]
    async fn the_port_stays_open_while_nobody_serves_it() {
        // A port of its own: the list is this process's.
        let addr = (0..20)
            .find_map(|_| {
                let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                let addr = SocketAddr::from(([127, 0, 0, 1], port));
                // Another program may take the port between the two: then the next one.
                listen(addr).is_ok().then_some(addr)
            })
            .expect("a free port");
        let mut c = std::net::TcpStream::connect(addr).expect("nobody accepts, and it isn't refused");
        std::io::Write::write_all(&mut c, b"hello").unwrap();
        let mut next = listen(addr).unwrap();
        let (mut s, _) = tokio::time::timeout(Duration::from_secs(5), next.accept()).await.unwrap();
        let mut buf = [0u8; 5];
        tokio::io::AsyncReadExt::read_exact(&mut s, &mut buf).await.unwrap();
        assert_eq!(&buf, b"hello");

        // Closed, it leaves the next connection to the next process.
        let (close, closed) = watch::channel(false);
        next.closed = closed;
        close.send_replace(true);
        let _c = std::net::TcpStream::connect(addr).unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(200), next.accept()).await.is_err());
        let mut after = listen(addr).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), after.accept()).await.is_ok());
        SOCKETS.lock().unwrap().retain(|(a, _)| *a != addr);
    }
}
