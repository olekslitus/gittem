//! A hub starts anew without closing its ports: after an update of gm, or when it takes far more
//! memory than it should. The process replaces itself with the program now installed (the same
//! process id, so systemd sees no end) and passes its listening sockets on. The system keeps
//! connections that arrive meanwhile, and the new hub answers them: a request takes a moment longer
//! and none is refused.
//!
//! Before the hub stops anything, the installed program starts beside it, as a hub, takes the
//! sockets and says so, and waits. When it doesn't get that far, the hub goes on and says why. On
//! macOS this program then is the next hub: a process that once stopped an FSEvents stream, as a
//! hub does with each project it adds, hangs for minutes when it replaces itself (seen on macOS
//! 27.2). Elsewhere it was only tried, and ends. Under launchd too, which would take a process
//! beside its own for the end of its service: the hub ends, and launchd starts the new one. The
//! ports are closed for that moment.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::watch;

/// Which sockets the next process has: `<pid>|<address>=<fd>,...|<child pid>,...`, for the process
/// with that id. One started beside the old hub gets `next` in the id's place, or `try` when it only
/// shows that it can take over, and at the end two pipes: one to say on how far it is, one to hear
/// on that the old hub has stopped. `?` asks a program whether it knows all this: [`TAKES_OVER`].
const PASSED: &str = "GITTEM_HANDOVER";
/// A connection that was just taken gets this long to say what it wants: closed before that, its
/// request would be lost.
const ARRIVE: Duration = Duration::from_millis(250);
/// Requests in progress get this long to finish.
const FINISH: Duration = Duration::from_secs(5);
/// After taking over, a question about code waits this long for the index instead of failing.
const LOADING: Duration = Duration::from_secs(20);

/// What a gm answers to `?`. An older one would start as a hub of its own instead, and change what
/// the running one uses. Another number for another way to pass things on.
const TAKES_OVER: &str = "takes over: 1";
/// How long the next hub waits for the old one to stop: that takes some 20 s at most.
const STOPS: Duration = Duration::from_secs(60);
/// How long a hub started beside this one has to take the sockets, before anything stops.
const TAKE: Duration = Duration::from_secs(30);
/// How long it then has to serve, also when a second one is started.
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
    beside: Option<Pipes>,
}

/// Between a hub and one started beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pipes {
    says: i32,
    hears: i32,
    /// It only shows that it can take over.
    trial: bool,
}

impl Passed {
    /// None: not for this process, whose id is `pid`.
    fn parse(s: &str, pid: u32) -> Option<Passed> {
        let mut parts = s.split('|');
        let whose = parts.next()?;
        if !matches!(whose, "next" | "try") && whose.parse() != Ok(pid) {
            return None;
        }
        let sockets = parts.next()?.split(',').filter_map(|p| {
            let (addr, fd) = p.rsplit_once('=')?;
            Some((addr.parse().ok()?, fd.parse().ok()?))
        });
        let children = parts.next().unwrap_or("").split(',').filter_map(|c| c.parse().ok());
        let pipes = parts.next().and_then(|p| p.split_once(','));
        let pipes = pipes.and_then(|(says, hears)| Some((says.parse().ok()?, hears.parse().ok()?)));
        let beside = pipes.map(|(says, hears)| Pipes { says, hears, trial: whose == "try" });
        if beside.is_none() && whose.parse() != Ok(pid) {
            return None;
        }
        Some(Passed { sockets: sockets.collect(), children: children.collect(), beside })
    }

    fn write(&self, pid: u32) -> String {
        let sockets: Vec<String> = self.sockets.iter().map(|(a, fd)| format!("{a}={fd}")).collect();
        let children: Vec<String> = self.children.iter().map(i32::to_string).collect();
        let (sockets, children) = (sockets.join(","), children.join(","));
        match self.beside {
            None => format!("{pid}|{sockets}|{children}"),
            Some(p) => format!("{}|{sockets}|{children}|{},{}", if p.trial { "try" } else { "next" }, p.says, p.hears),
        }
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
        if s == "?" {
            println!("{TAKES_OVER}");
            std::process::exit(0);
        }
        *GIVEN.lock().unwrap() = Passed::parse(&s, std::process::id());
    }
}

/// Use what was passed on. Call once, before the hub listens or starts a program.
pub fn begin() {
    if let Ok(p) = std::env::current_exe() {
        let _ = PROGRAM.set(p);
    }
    #[cfg(unix)]
    if let Some(p) = GIVEN.lock().unwrap().take() {
        let all = p.sockets.len();
        let taken: Vec<_> = p.sockets.into_iter().filter_map(|(a, fd)| Some((a, unix::socket(fd, a)?))).collect();
        if let Some(pipes) = p.beside {
            // Without all of it, a second hub would start beside the old one, which still serves.
            let (Some(mut says), Some(hears)) = (unix::pipe(pipes.says), unix::pipe(pipes.hears)) else {
                tracing::error!("this hub didn't get what it needs to take over from the one before it");
                std::process::exit(1);
            };
            if taken.len() < all {
                tracing::error!("this hub got {} of the {all} port(s) of the one before it", taken.len());
                std::process::exit(1);
            }
            let _ = std::io::Write::write_all(&mut says, b"1");
            match (unix::heard(hears, STOPS), pipes.trial) {
                // The old hub has stopped and saved what this one reads.
                (unix::Heard::Go, false) => {}
                // It is gone without a word. Nobody else goes on in its place.
                (unix::Heard::End, false) => tracing::warn!("the hub before this one ended without stopping first"),
                // Nobody waits for a trial any more.
                (_, true) => std::process::exit(0),
                (unix::Heard::Nothing, false) => {
                    tracing::error!("the hub before this one didn't stop within {} s", STOPS.as_secs());
                    std::process::exit(1);
                }
            }
            *SAYS_READY.lock().unwrap() = Some(says);
        }
        SOCKETS.lock().unwrap().extend(taken);
        let _ = TOOK_OVER.set(Instant::now());
        unix::reap(p.children);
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

/// What goes on in this hub's place.
pub enum Next {
    /// The installed program, as this process.
    Exec,
    /// A process that has the sockets and waits for this one to stop.
    #[cfg(unix)]
    Beside(unix::Beside),
    /// What launchd starts once this process ended.
    Service,
}

/// Why the last try to start anew changed nothing, and when. `gm hub restart` tells it.
static FAILED: Mutex<Option<(u64, String)>> = Mutex::new(None);

pub fn failed() -> Option<serde_json::Value> {
    FAILED.lock().unwrap().as_ref().map(|(at, why)| serde_json::json!({ "at": at, "why": why }))
}

/// Resolves when a person or the hub itself asks to start anew, and the installed program has shown
/// that it can take over from the hub on `port`. Until then this one serves as before.
pub async fn wanted(port: u16) -> Next {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined2()) {
        loop {
            tokio::select! {
                _ = s.recv() => {}
                () = asked().notified() => {}
            }
            match next(port).await {
                Ok(n) => return n,
                // The hub that runs is better than one that doesn't start.
                Err(e) => {
                    tracing::error!("the hub goes on as it was: {e:#}");
                    *FAILED.lock().unwrap() = Some((crate::sysdetect::now_ms(), format!("{e:#}")));
                }
            }
        }
    }
    std::future::pending().await
}

#[cfg(unix)]
async fn next(port: u16) -> anyhow::Result<Next> {
    use anyhow::Context;
    let version = run(None).await?;
    // Beside launchd's own hub, a second one would be nobody's to start again.
    let service = crate::hub_service::is_service(port).context("it isn't known whether launchd runs it")?;
    // Only on macOS does it go on as the process that is started here.
    let trial = service || !cfg!(target_os = "macos");
    let cant = || format!("{version} can't take over");
    let knows = run(Some("?")).await.with_context(cant)?;
    anyhow::ensure!(knows == TAKES_OVER, "{} from a hub that runs: `gm hub stop`, then start it again", cant());
    let beside = unix::Beside::start(trial, TAKE).await.with_context(cant)?;
    tracing::info!("handing over to {version}");
    Ok(match (service, trial) {
        (true, _) => Next::Service,
        (_, true) => Next::Exec,
        _ => Next::Beside(beside),
    })
}

/// What the installed program prints for `--version`, when it starts; with `passed` given to it.
#[cfg(unix)]
async fn run(passed: Option<&str>) -> anyhow::Result<String> {
    let p = PROGRAM.get().ok_or_else(|| anyhow::anyhow!("it isn't known which program this is"))?;
    let mut c = tokio::process::Command::new(p);
    c.arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).envs(passed.map(|v| (PASSED, v)));
    let o = tokio::time::timeout(Duration::from_secs(10), c.output())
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

/// Let `next` go on in this hub's place. Returns only when that failed.
#[cfg(unix)]
pub async fn replace(next: Next) -> anyhow::Error {
    let mut beside = match next {
        Next::Exec => return unix::replace().into(),
        Next::Service => {
            tracing::info!("launchd starts the new hub");
            // It does so after a failure only: see the service file.
            std::process::exit(1);
        }
        Next::Beside(b) => b,
    };
    let until = Instant::now() + READY;
    let left = || until.saturating_duration_since(Instant::now());
    let id = beside.id();
    match beside.serves(left()).await {
        Some(true) => gone_over(id),
        None => {
            tracing::warn!("the new hub (process {id}) doesn't serve yet; it has the ports now");
            gone_over(id)
        }
        Some(false) => tracing::warn!("the new hub (process {id}) ended before it served: once more"),
    }
    // Something else may have ended the first one.
    match unix::Beside::start(false, left().min(TAKE)).await {
        Ok(mut b) => match b.serves(left()).await {
            Some(false) => anyhow::anyhow!("the new hub ended before it served: what it printed is in the log"),
            _ => gone_over(b.id()),
        },
        Err(e) => e,
    }
}
#[cfg(not(unix))]
pub async fn replace(_: Next) -> anyhow::Error {
    std::io::Error::from(std::io::ErrorKind::Unsupported).into()
}

/// The hub is another process now.
#[cfg(unix)]
fn gone_over(to: u32) -> ! {
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        println!("The hub goes on in the background as process {to}; `gm hub stop` stops it.");
    }
    std::process::exit(0);
}

#[cfg(unix)]
mod unix {
    use super::{PASSED, PROGRAM, Passed, Pipes, SOCKETS};
    use std::io::Read;
    use std::net::SocketAddr;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;
    use std::time::Duration;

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

    /// The socket with this number, if it is the one that was passed on to listen on `addr`.
    pub fn socket(fd: i32, addr: SocketAddr) -> Option<std::net::TcpListener> {
        let (mut is, mut size) = (0i32, size_of::<i32>() as libc::socklen_t);
        // SAFETY: it writes one number of the size it is told, or reports an error.
        let asked = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_TYPE, (&raw mut is).cast(), &mut size) };
        if !inherited(fd) || asked != 0 || is != libc::SOCK_STREAM {
            return None;
        }
        // macOS doesn't say whether a socket listens: one that does has an address and no peer.
        // SAFETY: both only look at an open socket, and don't close it.
        let (l, c) = unsafe { (std::net::TcpListener::from_raw_fd(fd), std::net::TcpStream::from_raw_fd(fd)) };
        let (l, c) = (std::mem::ManuallyDrop::new(l), std::mem::ManuallyDrop::new(c));
        let at = l.local_addr().ok()?;
        let same = at.ip() == addr.ip() && (at.port() == addr.port() || addr.port() == 0);
        // The process before this one left it open for this one alone, and nothing here has taken
        // it yet: it is owned from here on.
        (same && c.peer_addr().is_err() && close_on_exec(fd, true)).then(|| std::mem::ManuallyDrop::into_inner(l))
    }

    /// The pipe with this number, if it is one that was passed on.
    pub fn pipe(fd: i32) -> Option<std::fs::File> {
        // SAFETY: zeros are a valid `stat`, and fstat fills it or reports an error.
        let mut is: libc::stat = unsafe { std::mem::zeroed() };
        let fifo = unsafe { libc::fstat(fd, &mut is) } == 0 && is.st_mode & libc::S_IFMT == libc::S_IFIFO;
        // SAFETY: as in `socket`.
        (inherited(fd) && fifo && close_on_exec(fd, true)).then(|| unsafe { std::fs::File::from_raw_fd(fd) })
    }

    pub enum Heard {
        Go,
        /// The other end is closed: the hub there has ended.
        End,
        Nothing,
    }

    /// What the hub at the other end says within `wait`.
    pub fn heard(mut hears: std::fs::File, wait: Duration) -> Heard {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(hears.read_exact(&mut [0u8]).is_ok()));
        match told.recv_timeout(wait) {
            Ok(true) => Heard::Go,
            Ok(false) => Heard::End,
            Err(_) => Heard::Nothing,
        }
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
        let passed = Passed { sockets: open.map(|(a, l)| (*a, l.as_raw_fd())).collect(), children, beside: None };
        let mut c = std::process::Command::new(program);
        c.args(std::env::args_os().skip(1)).env(PASSED, passed.write(std::process::id())).exec()
    }

    /// A hub started beside this one, which has the sockets and waits. Dropped before
    /// [`Beside::serves`], it is ended: it has changed nothing yet.
    pub struct Beside {
        pub(super) process: std::process::Child,
        pub(super) says: std::io::PipeReader,
        go: Option<std::io::PipeWriter>,
    }

    impl Drop for Beside {
        fn drop(&mut self) {
            if self.go.is_some() {
                let _ = self.process.kill();
                let _ = self.process.wait();
            }
        }
    }

    impl Beside {
        /// Start the installed program with this process's sockets and arguments, and wait until it
        /// has taken the sockets.
        pub async fn start(trial: bool, wait: Duration) -> anyhow::Result<Beside> {
            let program = PROGRAM.get().ok_or_else(|| anyhow::anyhow!("it isn't known which program this is"))?;
            let args: Vec<_> = std::env::args_os().skip(1).collect();
            let new = Beside::spawn(program, &args, &SOCKETS.lock().unwrap(), trial)?;
            match new.says(wait).await {
                Some(true) => Ok(new),
                Some(false) => anyhow::bail!("it ended before it had the hub's ports"),
                None => anyhow::bail!("it didn't say within {} s that it has the hub's ports", wait.as_secs()),
            }
        }

        /// In a session of its own.
        pub(super) fn spawn(
            program: &std::path::Path,
            args: &[std::ffi::OsString],
            sockets: &[(SocketAddr, std::net::TcpListener)],
            trial: bool,
        ) -> std::io::Result<Beside> {
            let ((says, to_say), (to_hear, go)) = (std::io::pipe()?, std::io::pipe()?);
            let passed = Passed {
                sockets: sockets.iter().map(|(a, l)| (*a, l.as_raw_fd())).collect(),
                children: Vec::new(),
                beside: Some(Pipes { says: to_say.as_raw_fd(), hears: to_hear.as_raw_fd(), trial }),
            };
            let open: Vec<i32> =
                passed.sockets.iter().map(|(_, fd)| *fd).chain([to_say.as_raw_fd(), to_hear.as_raw_fd()]).collect();
            let mut c = std::process::Command::new(program);
            c.args(args).env(PASSED, passed.write(std::process::id())).stdin(std::process::Stdio::null());
            // In the new process only: another program this one starts right now doesn't get them.
            let keep = move || {
                // SAFETY: a system call without arguments; it fails for the leader of a group, which
                // a process just started isn't.
                unsafe { libc::setsid() };
                match open.iter().all(|fd| close_on_exec(*fd, false)) {
                    true => Ok(()),
                    false => Err(std::io::Error::last_os_error()),
                }
            };
            // SAFETY: between fork and exec, `keep` only makes system calls.
            unsafe { c.pre_exec(keep) };
            Ok(Beside { process: c.spawn()?, says, go: Some(go) })
        }

        pub fn id(&self) -> u32 {
            self.process.id()
        }

        /// Whether it says that it is one step further: false when it closed the pipe without that,
        /// None when it did neither in `wait`, or when that can't be read.
        pub(super) async fn says(&self, wait: Duration) -> Option<bool> {
            let mut says = self.says.try_clone().ok()?;
            let said = tokio::task::spawn_blocking(move || says.read(&mut [0u8]));
            let said = tokio::time::timeout(wait, said).await.ok()?.ok()?;
            said.ok().map(|n| n == 1)
        }

        /// This hub has stopped: let it go on, and wait until it serves. False only when it has
        /// ended: while it lives it has the ports, and another one beside it would take requests too.
        pub async fn serves(&mut self, wait: Duration) -> Option<bool> {
            if let Some(mut go) = self.go.take() {
                let _ = std::io::Write::write_all(&mut go, b"1");
            }
            let says = self.says(wait).await;
            if says == Some(true) {
                return says;
            }
            // The pipe closes a moment before the process is gone.
            for _ in 0..20 {
                if let Ok(Some(_)) = self.process.try_wait() {
                    return Some(false);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            None
        }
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
            beside: None,
        };
        let s = p.write(7);
        assert_eq!(Passed::parse(&s, 7), Some(p));
        assert_eq!(Passed::parse(&s, 8), None, "another process");
        assert_eq!(Passed::parse("7||", 7), Some(Passed::default()));
        assert_eq!(Passed::parse("", 7), None);
        for trial in [false, true] {
            let sockets = vec![("127.0.0.1:7420".parse().unwrap(), 9)];
            let p = Passed { sockets, children: vec![], beside: Some(Pipes { says: 5, hears: 6, trial }) };
            assert_eq!(Passed::parse(&p.write(7), 8), Some(p), "beside the hub 7");
        }
        assert_eq!(Passed::parse("next|127.0.0.1:7420=9|", 8), None, "without the pipes");
    }

    #[cfg(unix)]
    #[test]
    fn hears_go_the_end_or_nothing() {
        let heard = |wait, then: fn(std::io::PipeWriter) -> Option<std::io::PipeWriter>| {
            let (r, w) = std::io::pipe().unwrap();
            let _open = then(w);
            unix::heard(std::os::fd::OwnedFd::from(r).into(), wait)
        };
        let long = Duration::from_secs(60);
        let go = |mut w: std::io::PipeWriter| std::io::Write::write_all(&mut w, b"1").ok().map(|()| w);
        assert!(matches!(heard(long, go), unix::Heard::Go));
        assert!(matches!(heard(long, |_| None), unix::Heard::End));
        assert!(matches!(heard(Duration::from_millis(50), Some), unix::Heard::Nothing));
    }

    /// A number can mean another file by the time it is looked at: that one stays as it is.
    #[cfg(unix)]
    #[test]
    fn only_what_was_passed_on_is_taken() {
        use std::os::fd::{AsRawFd, IntoRawFd};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let connected = std::net::TcpStream::connect(addr).unwrap();
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let (_r, w) = std::io::pipe().unwrap();
        let (ls, cs, fs, ws) = (l.as_raw_fd(), connected.as_raw_fd(), file.as_raw_fd(), w.as_raw_fd());
        assert!(unix::socket(ls, addr).is_none() && unix::pipe(ws).is_none(), "its own");
        for fd in [ls, cs, fs, ws] {
            // SAFETY: it only marks a file this test has open.
            assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFD, 0) }, 0);
        }
        assert!([cs, fs, ws].iter().all(|fd| unix::socket(*fd, addr).is_none()));
        assert!([ls, cs, fs].iter().all(|fd| unix::pipe(*fd).is_none()));
        let other = SocketAddr::from(([127, 0, 0, 1], addr.port() ^ 1));
        assert!(unix::socket(ls, other).is_none(), "another port");
        let other = SocketAddr::from(([127, 0, 0, 2], addr.port()));
        assert!(unix::socket(ls, other).is_none(), "another address");
        let own = connected.local_addr().unwrap();
        assert!(unix::socket(cs, own).is_none(), "a connection");
        assert!(file.metadata().is_ok() && l.local_addr().is_ok() && connected.peer_addr().is_ok(), "all still open");
        assert_eq!(unix::socket(l.into_raw_fd(), addr).unwrap().local_addr().unwrap(), addr);
        assert!(unix::pipe(w.into_raw_fd()).is_some());
    }

    /// The new program gets the sockets, and the old one hears how far it is, or that it ended.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_started_beside_this_one_says_how_far_it_is() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let sockets = [(l.local_addr().unwrap(), l)];
        let start = |script: &str| {
            let fds =
                "fd=${GITTEM_HANDOVER#*=}; fd=${fd%%|*}; io=${GITTEM_HANDOVER##*|}; says=${io%,*}; hears=${io#*,}; ";
            unix::Beside::spawn("/bin/sh".as_ref(), &["-c".into(), format!("{fds}{script}").into()], &sockets, false)
                .unwrap()
        };
        let long = Duration::from_secs(60);
        // It says so only when the socket is open there, and goes on only when it is told to.
        let b = start("test -e /dev/fd/$fd && printf 1 >/dev/fd/$says && head -c 1 </dev/fd/$hears >/dev/fd/$says");
        assert_eq!(b.says(long).await, Some(true));
        assert_eq!(b.says(Duration::from_millis(50)).await, None, "it waits");
        drop(b);
        let mut b = start("printf 1 >/dev/fd/$says; head -c 1 </dev/fd/$hears >/dev/fd/$says");
        assert_eq!(b.says(long).await, Some(true));
        assert_eq!(b.serves(long).await, Some(true));
        assert_eq!(start("exit 3").says(long).await, Some(false));
        assert_eq!(start("exit 3").serves(long).await, Some(false));
        // What it says can't be read, or the pipe is closed: it may serve all the same.
        for unreadable in [false, true] {
            let mut b = start("exec sleep 600");
            let (r, w) = std::io::pipe().unwrap();
            b.says = if unreadable { std::os::fd::OwnedFd::from(w).into() } else { r };
            assert_eq!(b.serves(long).await, None, "unreadable: {unreadable}");
            b.process.kill().unwrap();
            b.process.wait().unwrap();
        }
        // One that isn't wanted after all is ended.
        let b = start("printf 1 >/dev/fd/$says; exec sleep 600");
        assert_eq!(b.says(long).await, Some(true));
        let id = b.id() as i32;
        drop(b);
        // SAFETY: signal 0 only asks whether the process is there.
        assert_eq!(unsafe { libc::kill(id, 0) }, -1);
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
