//! A hub starts anew without closing its ports: after an update of gm, or when it takes far more
//! memory than it should. The process replaces itself with the program now installed (the same
//! process id, so systemd sees no end) and passes its listening sockets on. The system keeps
//! connections that arrive meanwhile, and the new hub answers them: a request takes a moment longer
//! and none is refused.
//!
//! Not on macOS: a process that once stopped an FSEvents stream, as a hub does with each project it
//! adds, hangs for minutes when it replaces itself (seen on macOS 27.2). There the new hub starts
//! beside the old one, with the same sockets, and the old one ends once the new one serves. Under
//! launchd, which would take that for the end of its service, the hub only ends, and launchd
//! starts the new one: the ports are closed for that moment.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::watch;

/// Which sockets the next process has: `<pid>|<address>=<fd>,...|<child pid>,...`. With the id, a
/// program the hub starts doesn't take them for its own. A hub started beside the old one gets
/// `from <pid>` with the old one's id, and at the end the pipe to say on that it serves.
const PASSED: &str = "GITTEM_HANDOVER";
/// A connection that was just taken gets this long to say what it wants: closed before that, its
/// request would be lost.
const ARRIVE: Duration = Duration::from_millis(250);
/// Requests in progress get this long to finish.
const FINISH: Duration = Duration::from_secs(5);
/// After taking over, a question about code waits this long for the index instead of failing.
const LOADING: Duration = Duration::from_secs(20);

/// How long the old hub waits for one started beside it to serve, also when it starts a second.
const READY: Duration = Duration::from_secs(120);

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
    /// The pipe to a hub that goes on beside this one until it reads something.
    ready: Option<i32>,
}

impl Passed {
    /// None: not for this process, whose id is `pid`, started by `parent`.
    fn parse(s: &str, pid: u32, parent: u32) -> Option<Passed> {
        let mut parts = s.split('|');
        let (id, whose) = parts.next().map(|p| p.strip_prefix("from ").map_or((p, pid), |p| (p, parent)))?;
        // The old hub may have ended since it started this one, whose parent is then process 1.
        let orphan = whose == 1 && whose != pid && s.starts_with("from ");
        if id.parse() != Ok(whose) && !(orphan && id.parse::<u32>().is_ok_and(|old| old != pid)) {
            return None;
        }
        let sockets = parts.next()?.split(',').filter_map(|p| {
            let (addr, fd) = p.rsplit_once('=')?;
            Some((addr.parse().ok()?, fd.parse().ok()?))
        });
        let children = parts.next().unwrap_or("").split(',').filter_map(|c| c.parse().ok());
        let ready = parts.next().and_then(|fd| fd.parse().ok());
        Some(Passed { sockets: sockets.collect(), children: children.collect(), ready })
    }

    fn write(&self, pid: u32) -> String {
        let sockets: Vec<String> = self.sockets.iter().map(|(a, fd)| format!("{a}={fd}")).collect();
        let children: Vec<String> = self.children.iter().map(i32::to_string).collect();
        let all = format!("{pid}|{}|{}", sockets.join(","), children.join(","));
        self.ready.map_or(all.clone(), |fd| format!("from {all}|{fd}"))
    }
}

/// For this process, until [`begin`].
static GIVEN: Mutex<Option<Passed>> = Mutex::new(None);

/// Take what was passed on out of the environment, so that no program the hub starts reads it, by
/// when the numbers mean other files. Call in `main`, before another thread runs.
pub fn take() {
    #[cfg(unix)]
    if let Ok(s) = std::env::var(PASSED) {
        // SAFETY: no other thread runs yet.
        unsafe { std::env::remove_var(PASSED) };
        *GIVEN.lock().unwrap() = Passed::parse(&s, std::process::id(), unix::parent());
    }
}

/// Use what was passed on. Call once, before the hub listens or starts a program.
pub fn begin() {
    if let Ok(p) = std::env::current_exe() {
        let _ = PROGRAM.set(p);
    }
    #[cfg(unix)]
    if let Some(p) = GIVEN.lock().unwrap().take() {
        let mut sockets = SOCKETS.lock().unwrap();
        for (addr, fd) in p.sockets {
            if let Some(l) = unix::socket(fd) {
                sockets.push((addr, l));
            }
        }
        let _ = TOOK_OVER.set(Instant::now());
        unix::reap(p.children);
        *SAYS_READY.lock().unwrap() = p.ready.and_then(unix::pipe);
    }
}

static SAYS_READY: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// This process serves: the hub that started it, if one did, can end.
pub fn ready() {
    if let Some(mut p) = SAYS_READY.lock().unwrap().take() {
        let _ = std::io::Write::write_all(&mut p, b"1");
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

/// Resolves when a person or the hub itself asks to start anew and the installed program runs: to
/// whether launchd starts it, as the service this hub on `port` is.
pub async fn wanted(port: u16) -> bool {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined2()) {
        loop {
            tokio::select! {
                _ = s.recv() => {}
                () = asked().notified() => {}
            }
            match runs().await {
                Ok(v) => match crate::hub_service::is_service(port) {
                    Ok(service) => {
                        tracing::info!("handing over to {v}");
                        return service;
                    }
                    // Beside launchd's own hub, a second one would be nobody's to start again.
                    Err(e) => {
                        tracing::error!("the hub goes on as it is: it isn't known whether launchd runs it: {e:#}")
                    }
                },
                // The hub that runs is better than one that doesn't start.
                Err(e) => tracing::error!("the hub goes on as it is: {e:#}"),
            }
        }
    }
    std::future::pending().await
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

/// Let the installed program go on in this one's place, with the same arguments; `service`: launchd
/// starts it. Returns only when that failed.
#[cfg(unix)]
pub async fn replace(service: bool) -> std::io::Error {
    if !cfg!(target_os = "macos") {
        return unix::replace();
    }
    if service {
        tracing::info!("launchd starts the new hub");
        // It does so after a failure only: see the service file.
        std::process::exit(1);
    }
    let Some(program) = PROGRAM.get() else { return std::io::ErrorKind::NotFound.into() };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let until = Instant::now() + READY;
    // Once more, in case something else ended the first one.
    for last in [false, true] {
        let started = unix::beside(program, &args, &SOCKETS.lock().unwrap());
        match started {
            Ok((new, ready)) => match unix::serves(ready, until.saturating_duration_since(Instant::now())).await {
                Some(false) if !last => {
                    tracing::warn!("the new hub (process {}) ended before it served: once more", new.id());
                }
                Some(false) => break,
                served => {
                    if served.is_none() {
                        tracing::warn!("the new hub (process {}) doesn't serve yet; it has the ports now", new.id());
                    }
                    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                        println!("The hub goes on in the background as process {}; `gm hub stop` stops it.", new.id());
                    }
                    std::process::exit(0);
                }
            },
            Err(e) => return e,
        }
    }
    std::io::Error::other("the new hub ended before it served: what it printed is in the log")
}
#[cfg(not(unix))]
pub async fn replace(_: bool) -> std::io::Error {
    std::io::ErrorKind::Unsupported.into()
}

#[cfg(unix)]
mod unix {
    use super::{PASSED, PROGRAM, Passed, SOCKETS};
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;

    fn close_on_exec(fd: i32, on: bool) -> bool {
        // SAFETY: fcntl on a number that may not be a file only reports an error.
        unsafe { libc::fcntl(fd, libc::F_SETFD, if on { libc::FD_CLOEXEC } else { 0 }) != -1 }
    }

    /// Whether the process before this one left `fd` open. What this one opens itself is closed for
    /// the next program, so it isn't taken for that.
    fn inherited(fd: i32) -> bool {
        // SAFETY: as in `close_on_exec`.
        fd >= 3 && unsafe { libc::fcntl(fd, libc::F_GETFD) } == 0
    }

    /// The listening socket with this number, if it is one that was passed on.
    pub fn socket(fd: i32) -> Option<std::net::TcpListener> {
        let (mut listens, mut size) = (0i32, size_of::<i32>() as libc::socklen_t);
        let to = (&raw mut listens).cast();
        // SAFETY: it writes one number of the size it is told.
        let asked = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_ACCEPTCONN, to, &mut size) };
        // SAFETY: the process before this one left it open for this one alone, and nothing here has
        // taken it yet.
        (inherited(fd) && asked == 0 && listens != 0 && close_on_exec(fd, true))
            .then(|| unsafe { std::net::TcpListener::from_raw_fd(fd) })
    }

    /// The pipe with this number, if it is one that was passed on.
    pub fn pipe(fd: i32) -> Option<std::fs::File> {
        // SAFETY: zeros are a valid `stat`, and fstat fills it or reports an error.
        let mut is: libc::stat = unsafe { std::mem::zeroed() };
        let fifo = unsafe { libc::fstat(fd, &mut is) } == 0 && is.st_mode & libc::S_IFMT == libc::S_IFIFO;
        // SAFETY: as in `socket`.
        (inherited(fd) && fifo && close_on_exec(fd, true)).then(|| unsafe { std::fs::File::from_raw_fd(fd) })
    }

    pub fn parent() -> u32 {
        std::os::unix::process::parent_id()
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
        let passed = Passed { sockets: open.map(|(a, l)| (*a, l.as_raw_fd())).collect(), children, ready: None };
        let mut c = std::process::Command::new(program);
        c.args(std::env::args_os().skip(1)).env(PASSED, passed.write(std::process::id())).exec()
    }

    /// Start `program` with the sockets, beside this process and in a session of its own; with it
    /// the pipe it says on that it serves.
    pub fn beside(
        program: &std::path::Path,
        args: &[std::ffi::OsString],
        sockets: &[(std::net::SocketAddr, std::net::TcpListener)],
    ) -> std::io::Result<(std::process::Child, std::io::PipeReader)> {
        let (ready, says) = std::io::pipe()?;
        let passed = Passed {
            sockets: sockets.iter().map(|(a, l)| (*a, l.as_raw_fd())).collect(),
            children: Vec::new(),
            ready: Some(says.as_raw_fd()),
        };
        let open: Vec<i32> = passed.sockets.iter().map(|(_, fd)| *fd).chain(passed.ready).collect();
        let mut c = std::process::Command::new(program);
        c.args(args).env(PASSED, passed.write(std::process::id())).stdin(std::process::Stdio::null());
        // In the new process only: another program this one starts right now doesn't get them.
        let keep = move || {
            // SAFETY: a system call without arguments; it fails for the leader of a group, which a
            // process just started isn't.
            unsafe { libc::setsid() };
            match open.iter().all(|fd| close_on_exec(*fd, false)) {
                true => Ok(()),
                false => Err(std::io::Error::last_os_error()),
            }
        };
        // SAFETY: between fork and exec, `keep` only makes system calls.
        unsafe { c.pre_exec(keep) };
        Ok((c.spawn()?, ready))
    }

    /// Whether the program at the other end said that it serves: false when it ended before that,
    /// None when it did neither in `wait`.
    pub async fn serves(mut ready: std::io::PipeReader, wait: std::time::Duration) -> Option<bool> {
        let said = tokio::task::spawn_blocking(move || ready.read_exact(&mut [0u8]).is_ok());
        tokio::time::timeout(wait, said).await.ok().map(|said| said.unwrap_or(false))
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
            ready: None,
        };
        let s = p.write(7);
        assert_eq!(Passed::parse(&s, 7, 1), Some(p));
        assert_eq!(Passed::parse(&s, 8, 7), None, "a program the hub starts");
        assert_eq!(Passed::parse("7||", 7, 1), Some(Passed::default()));
        assert_eq!(Passed::parse("", 7, 1), None);
        // Started beside the hub 7, as process 8.
        let p = Passed { sockets: vec![("127.0.0.1:7420".parse().unwrap(), 9)], children: vec![], ready: Some(5) };
        let s = p.write(7);
        assert_eq!(Passed::parse(&s, 7, 1), None);
        assert_eq!(Passed::parse(&s, 9, 8), None, "a program the new hub starts");
        assert_eq!(Passed::parse(&s, 8, 1).as_ref(), Some(&p), "the hub 7 has ended meanwhile");
        assert_eq!(Passed::parse(&s, 8, 7), Some(p));
    }

    /// A number can mean another file by the time it is looked at: that one stays as it is.
    #[cfg(unix)]
    #[test]
    fn only_what_was_passed_on_is_taken() {
        use std::os::fd::{AsRawFd, IntoRawFd};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        assert!(unix::socket(l.as_raw_fd()).is_none() && unix::pipe(w.as_raw_fd()).is_none(), "its own");
        for fd in [l.as_raw_fd(), file.as_raw_fd(), w.as_raw_fd()] {
            // SAFETY: it only marks a file this test has open.
            assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFD, 0) }, 0);
        }
        assert!(unix::socket(file.as_raw_fd()).is_none() && unix::pipe(file.as_raw_fd()).is_none());
        assert!(unix::socket(w.as_raw_fd()).is_none() && unix::pipe(l.as_raw_fd()).is_none());
        assert!(file.metadata().is_ok() && l.local_addr().is_ok(), "both are still open");
        let addr = l.local_addr().unwrap();
        assert_eq!(unix::socket(l.into_raw_fd()).unwrap().local_addr().unwrap(), addr);
        assert!(unix::pipe(w.into_raw_fd()).is_some());
    }

    /// The new program gets the sockets, and the old one hears that it serves or that it ended.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_started_beside_this_one_says_that_it_serves() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let sockets = [(l.local_addr().unwrap(), l)];
        let start = |script: &str| unix::beside("/bin/sh".as_ref(), &["-c".into(), script.into()], &sockets).unwrap();
        // Both numbers are open there: it writes to the pipe only when the socket is, too.
        let works =
            r#"fd=${GITTEM_HANDOVER#*=}; test -e /dev/fd/${fd%%|*} && printf 1 > /dev/fd/${GITTEM_HANDOVER##*|}"#;
        let long = Duration::from_secs(60);
        for (script, serves) in [(works, true), ("exit 3", false)] {
            let (mut new, ready) = start(script);
            assert_eq!(unix::serves(ready, long).await, Some(serves), "{script}");
            new.wait().unwrap();
        }
        // Its other end stays open, and says nothing.
        let (silent, _open) = std::io::pipe().unwrap();
        assert_eq!(unix::serves(silent, Duration::from_millis(50)).await, None);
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
