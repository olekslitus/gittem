//! .NET's compiler server, one for all worktrees: it has the compiler and the framework loaded, so
//! a build takes less time, by half when it compiles several projects. Builds start one by themselves, which then belongs to
//! nobody. The hub starts its own instead: it is counted with the checkers, runs at a lower
//! priority, and stops when no check has used it for a while. `hub.compiler_server = false` in the
//! person's `gittem.toml` turns it off.
//!
//! A build that finds the server gone compiles by itself, or starts one that ends after ten
//! minutes without work.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::background;
use crate::hub::helpers::{Helper, Who};

const IDLE: Duration = Duration::from_secs(5 * 60);
/// How long a new one may take until it listens.
const STARTS: Duration = Duration::from_secs(3);
/// It works for whoever waits too, so it gives way less than a background check.
const NICE: i32 = 5;

/// Set by the hub, which looks after the servers. A command that ends has none.
pub static LOOKED_AFTER: AtomicBool = AtomicBool::new(false);

struct Server {
    child: Child,
    pipe: String,
    used: Instant,
    /// Builds that use it now.
    users: usize,
}

impl Server {
    fn stop(mut self) {
        background::end(self.child.id());
        let _ = self.child.wait();
        for s in sockets(&self.pipe) {
            let _ = std::fs::remove_file(s);
        }
    }
}

/// By SDK: a server only takes work from the compiler it came with.
static SERVERS: Mutex<Option<HashMap<PathBuf, Server>>> = Mutex::new(None);

/// Those that didn't start: tried once, not by each check.
static FAILED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A build that uses a server, until dropped.
pub struct Use(PathBuf);

impl Drop for Use {
    fn drop(&mut self) {
        if let Some(s) = SERVERS.lock().unwrap().as_mut().and_then(|all| all.get_mut(&self.0)) {
            (s.users, s.used) = (s.users.saturating_sub(1), Instant::now());
        }
    }
}

/// Whether .NET checks here share a server.
pub fn on() -> bool {
    let set = || crate::resources::load_config(&crate::sysdetect::gittem_dir()).ok()?.compiler_server;
    LOOKED_AFTER.load(Ordering::Relaxed) && set() != Some(false)
}

/// Have `cmd`, which runs the tool called `tool` in `dir`, use the shared server, started if it
/// doesn't run. None: it has to do without.
pub fn attach(cmd: &mut Command, tool: &str, dir: &Path) -> Option<Use> {
    if tool != "dotnet-build" || !on() {
        return None;
    }
    let (pipe, using) = start(Path::new(cmd.get_program()), dir)?;
    cmd.args(["-p:UseSharedCompilation=true".to_string(), format!("-p:SharedCompilationId={pipe}")]);
    Some(using)
}

/// Where a server may listen: the compiler names a socket in `/tmp`, .NET one in the temporary
/// folder.
fn sockets(pipe: &str) -> [PathBuf; 2] {
    [Path::new("/tmp").join(pipe), std::env::temp_dir().join(format!("CoreFxPipe_{pipe}"))]
}

fn listens(pipe: &str) -> bool {
    sockets(pipe).iter().any(|s| s.exists())
}

/// The compiler server of the SDK that builds `dir` (a `global.json` may choose it).
fn server_of(dotnet: &Path, dir: &Path) -> Option<PathBuf> {
    let ask = |arg: &str| {
        let o = Command::new(dotnet).arg(arg).current_dir(dir).stdin(Stdio::null()).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let version = ask("--version")?.trim().to_string();
    // `11.0.100 [/usr/share/dotnet/sdk]`
    let all = ask("--list-sdks")?;
    let at = all.lines().find_map(|l| l.strip_prefix(&version)?.trim().strip_prefix('[')?.strip_suffix(']'))?;
    let dll = Path::new(at).join(&version).join("Roslyn/bincore/VBCSCompiler.dll");
    dll.is_file().then_some(dll)
}

fn start(dotnet: &Path, dir: &Path) -> Option<(String, Use)> {
    let dll = server_of(dotnet, dir)?;
    // Held while it starts: two builds at once share one.
    let mut servers = SERVERS.lock().unwrap();
    let all = servers.get_or_insert_default();
    if let Some(s) = all.get_mut(&dll) {
        if matches!(s.child.try_wait(), Ok(None)) {
            (s.users, s.used) = (s.users + 1, Instant::now());
            return Some((s.pipe.clone(), Use(dll)));
        }
        all.remove(&dll);
    }
    if FAILED.lock().unwrap().contains(&dll) {
        return None;
    }
    // Short: a socket's path may have about 100 characters.
    let pipe = format!("gm{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let mut cmd = Command::new(dotnet);
    cmd.arg("exec").arg(&dll).arg(format!("-pipename:{pipe}")).current_dir(std::env::temp_dir());
    cmd.env("PATH", crate::toolchain::path_env()).env("DOTNET_CLI_TELEMETRY_OPTOUT", "1");
    if std::env::var_os("DOTNET_PROCESSOR_COUNT").is_none() {
        cmd.env("DOTNET_PROCESSOR_COUNT", (background::threads() * 2).to_string());
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    background::lower(&mut cmd, NICE);
    let child = cmd.spawn().ok()?;
    crate::hub::helpers::end_first(child.id());
    let mut s = Server { child, pipe: pipe.clone(), used: Instant::now(), users: 1 };
    // A build that finds nobody listening would start one of its own.
    let since = Instant::now();
    while cfg!(unix) && !listens(&pipe) {
        if since.elapsed() > STARTS || !matches!(s.child.try_wait(), Ok(None)) {
            s.stop();
            tracing::warn!("the compiler server doesn't start: {}", dll.display());
            FAILED.lock().unwrap().push(dll);
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    tracing::info!("compiler server started: {}", dll.display());
    all.insert(dll.clone(), s);
    Some((pipe, Use(dll)))
}

fn stop_where(stop: impl Fn(&Server) -> bool) -> bool {
    let gone: Vec<Server> = match SERVERS.lock().unwrap().as_mut() {
        Some(all) => all.extract_if(|_, s| stop(s)).map(|(_, s)| s).collect(),
        None => return false,
    };
    let any = !gone.is_empty();
    gone.into_iter().for_each(Server::stop);
    any
}

/// Stop those no check has used for a while, or all unused ones once they are turned off.
pub fn stop_idle() {
    if running() > 0 {
        let off = !on();
        stop_where(|s| s.users == 0 && (off || s.used.elapsed() >= IDLE));
    }
}

/// Stop those no build uses now. Whether there was one.
pub fn stop_unused() -> bool {
    stop_where(|s| s.users == 0)
}

pub fn stop_pid(pid: u32) -> bool {
    stop_where(|s| s.child.id() == pid)
}

/// The hub ends.
pub fn stop_all() {
    stop_where(|_| true);
}

pub fn running() -> usize {
    SERVERS.lock().unwrap().as_ref().map_or(0, HashMap::len)
}

pub fn helpers() -> Vec<Helper> {
    let of = |s: &Server| Helper { pid: s.child.id(), who: Who::Compiler, idle: s.used.elapsed(), busy: s.users > 0 };
    SERVERS.lock().unwrap().as_ref().map(|all| all.values().map(of).collect()).unwrap_or_default()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn builds_share_one_server_that_ends_when_nobody_needs_it() {
        let t = std::env::temp_dir().join(format!("gm-vbcs-{}", uuid::Uuid::new_v4()));
        let sdk = t.join("sdk/9.0.1/Roslyn/bincore");
        std::fs::create_dir_all(&sdk).unwrap();
        std::fs::write(sdk.join("VBCSCompiler.dll"), "").unwrap();
        let dotnet = t.join("dotnet");
        let script = format!(
            "#!/bin/sh\ncase $1 in\n--version) echo 9.0.1;;\n--list-sdks) echo '8.0.4 [/old]'; echo '9.0.1 [{0}/sdk]';;\nexec) echo x >> {0}/starts; : > /tmp/${{3#-pipename:}}; exec sleep 60;;\nesac\n",
            t.display()
        );
        std::fs::write(&dotnet, script).unwrap();
        std::fs::set_permissions(&dotnet, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let starts = || std::fs::read_to_string(t.join("starts")).unwrap_or_default().lines().count();

        // Two worktrees at once.
        let both: Vec<_> = std::thread::scope(|s| {
            let hs = [0, 1].map(|_| s.spawn(|| start(&dotnet, &t).expect("a server")));
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!((starts(), running()), (1, 1));
        assert_eq!(both[0].0, both[1].0);
        assert!(listens(&both[0].0));
        assert!(helpers()[0].busy && !stop_unused(), "in use");
        let pipe = both[0].0.clone();
        drop(both);
        assert!(!helpers()[0].busy && stop_unused());
        assert!(running() == 0 && !listens(&pipe));

        // One that ended is started anew; an SDK without one does without.
        drop(start(&dotnet, &t).unwrap());
        let pid = helpers()[0].pid;
        background::end(pid);
        std::thread::sleep(Duration::from_millis(200));
        drop(start(&dotnet, &t).unwrap());
        assert!(starts() == 3 && helpers()[0].pid != pid);
        stop_all();
        // One that never listens costs the wait once.
        let mute =
            std::fs::read_to_string(&dotnet).unwrap().replace(": > /tmp/${3#-pipename:}; exec sleep 60", "exit 1");
        std::fs::write(&dotnet, mute).unwrap();
        assert!(start(&dotnet, &t).is_none() && start(&dotnet, &t).is_none());
        assert_eq!((starts(), running()), (4, 0));
        std::fs::remove_file(sdk.join("VBCSCompiler.dll")).unwrap();
        assert!(start(&dotnet, &t).is_none());
        std::fs::remove_dir_all(&t).unwrap();
    }
}
