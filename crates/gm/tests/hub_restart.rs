//! `gm hub restart` with real hubs that have a project: what answers afterwards, and what is left
//! when the new program can't take over. Each hub has a home, a port and a copy of gm of its own.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const GM: &str = env!("CARGO_BIN_EXE_gm");
/// For a machine with a lot to do. Nothing waits this long when all is well.
const LONG: Duration = Duration::from_secs(120);

struct Hub {
    dir: PathBuf,
    port: u16,
    first: Option<Child>,
}

impl Hub {
    /// A home, a port and a gm for a hub.
    fn prepare(tag: &str) -> Hub {
        let dir = std::env::temp_dir().join(format!("gm-restart-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let hub = Hub { dir, port, first: None };
        hub.install(None);
        hub
    }

    /// A hub with one project, and then a second: with each one it adds, it changes what it watches.
    fn start(tag: &str) -> Hub {
        let mut hub = Hub::prepare(tag);
        let port = hub.port;
        for name in ["shop", "stock"] {
            let repo = hub.dir.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            std::fs::write(repo.join("cart.py"), "def total():\n    return 1\n").unwrap();
            let author = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
            for args in [&["init", "-q", "-b", "main"][..], &["add", "."], &["commit", "-qm", "init"]] {
                assert!(hub.command("git").current_dir(&repo).args(author).args(args).status().unwrap().success());
            }
        }
        let log = std::fs::File::create(hub.dir.join("log")).unwrap();
        let mut first = hub.command(hub.gm());
        first
            .args(["hub", "--listen", &format!("127.0.0.1:{port}"), "--repo"])
            .arg(hub.dir.join("shop"))
            .stdout(log.try_clone().unwrap())
            .stderr(log);
        hub.first = Some(first.spawn().unwrap());
        hub.until("the hub answers", |h| h.info().is_some());
        let body = serde_json::json!({ "path": hub.dir.join("stock") }).to_string();
        hub.ask("POST", "/api/projects", &body).expect("a second project");
        hub
    }

    fn gm(&self) -> PathBuf {
        self.dir.join("bin/gm")
    }

    /// Put gm where the hub starts it from, or a script in its place.
    fn install(&self, script: Option<&str>) {
        let new = self.dir.join("bin/new");
        match script {
            Some(s) => {
                // Written by another process: see `files::write_program`.
                let write = r#"cat > "$1" && chmod 755 "$1""#;
                let mut sh =
                    Command::new("sh").args(["-c", write, "sh"]).arg(&new).stdin(Stdio::piped()).spawn().unwrap();
                sh.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
                assert!(sh.wait().unwrap().success());
            }
            None => assert!(Command::new("cp").args([Path::new(GM), &new]).status().unwrap().success()),
        }
        std::fs::rename(new, self.gm()).unwrap();
    }

    /// A program that knows only this test's home and hub.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let home = self.dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut c = Command::new(program);
        c.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("TMPDIR", &self.dir)
            .env("GITTEM_HOME", home.join(".gittem"))
            .env("HOME", home)
            .env("GITTEM_HUB", format!("http://127.0.0.1:{}", self.port))
            .env("GITTEM_SECRETS_KEYSTORE", "file")
            .env("GITTEM_OFFLINE", "1")
            .env("GITTEM_FETCH", "off")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null());
        c
    }

    fn ask(&self, method: &str, path: &str, body: &str) -> Option<Value> {
        let token = std::fs::read_to_string(self.dir.join("home/.gittem/hub.token")).ok()?;
        let mut c = std::net::TcpStream::connect(("127.0.0.1", self.port)).ok()?;
        c.set_read_timeout(Some(LONG)).unwrap();
        let (host, token, len) = (self.port, token.trim(), body.len());
        write!(
            c,
            "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{host}\r\nAuthorization: Bearer {token}\r\n\
             Content-Type: application/json\r\nContent-Length: {len}\r\n\r\n{body}"
        )
        .ok()?;
        let mut said = String::new();
        c.read_to_string(&mut said).ok()?;
        let (head, body) = said.split_once("\r\n\r\n")?;
        let code = head.split_whitespace().nth(1)?;
        code.starts_with('2').then(|| serde_json::from_str(body).ok())?
    }

    fn info(&self) -> Option<Value> {
        self.ask("GET", "/api/hub", "")
    }

    fn projects(&self) -> Vec<String> {
        let info = self.info().expect("the hub answers");
        let mut paths: Vec<_> =
            info["projects"].as_array().unwrap().iter().map(|p| p["path"].as_str().unwrap().to_string()).collect();
        paths.sort();
        paths
    }

    /// The processes that are hubs of this test.
    fn hubs(&self) -> Vec<u64> {
        let o = Command::new("ps").args(["-axww", "-o", "pid=,command="]).output().unwrap();
        let (gm, text) = (format!("{} hub --listen", self.gm().display()), String::from_utf8_lossy(&o.stdout));
        text.lines().filter(|l| l.contains(&gm)).filter_map(|l| l.split_whitespace().next()?.parse().ok()).collect()
    }

    /// By the gm this test was built with: the installed one may be a script by now.
    fn restart(&self) -> Output {
        self.command(GM).args(["hub", "restart", "--port", &self.port.to_string()]).output().unwrap()
    }

    fn until(&self, what: &str, is: impl Fn(&Hub) -> bool) {
        let begun = Instant::now();
        while !is(self) {
            assert!(begun.elapsed() < LONG, "{what}: not within {LONG:?}\n{}", self.log());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        for pid in self.hubs() {
            let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
        // Ended just now, or by a restart.
        let _ = self.first.take().map(|mut f| f.wait());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_restarted_hub_is_a_new_one_with_the_same_port_and_projects() {
    let hub = Hub::start("works");
    let all = hub.projects();
    assert_eq!(all.len(), 2);
    // The second time, a hub hands over that got its port from another.
    for _ in 0..2 {
        let was = hub.info().unwrap();
        let o = hub.restart();
        assert!(o.status.success(), "{}\n{}", said(&o), hub.log());
        let now = hub.info().expect("the same port answers");
        assert_ne!(now["started_at"], was["started_at"]);
        assert_eq!(now["pid"] == was["pid"], !cfg!(target_os = "macos"), "a new process only on macOS");
        assert_eq!(hub.projects(), all);
        hub.until("one hub is left", |h| h.hubs() == [now["pid"].as_u64().unwrap()]);
    }
}

#[test]
fn a_hub_that_cant_be_replaced_goes_on() {
    let hub = Hub::start("fails");
    let hub_dir = hub.dir.clone();
    let (was, all) = (hub.info().unwrap(), hub.projects());
    // What each says for its version, and whether it can take over. None may run as a hub: another
    // gm would then change what the running one uses.
    let script = |version: &str, takes_over: &str, hub: &str| {
        let started = hub_dir.join("started").display().to_string();
        format!(
            "#!/bin/sh\nif [ \"$1\" != --version ]; then touch '{started}'; {hub}; fi\n\
             if [ \"$GITTEM_HANDOVER\" = '?' ]; then {takes_over}; else {version}; fi\n"
        )
    };
    let cases = [
        (script("exit 1", "exit 1", "exit 1"), "--version failed", false),
        // An older gm, which knows nothing of this.
        (script("echo gm 0.1.1", "echo gm 0.1.1", "exit 0"), "gm 0.1.1 can't take over", false),
        // It starts, and ends without taking the hub's ports.
        (script("echo gm 9.9.9", "echo takes over: 1", "exit 3"), "gm 9.9.9 can't take over", true),
    ];
    for (script, why, starts) in cases {
        hub.install(Some(&script));
        let o = hub.restart();
        assert!(!o.status.success());
        let text = said(&o);
        assert!(text.contains("goes on as it was") && text.contains(why), "{text}\n{}", hub.log());
        let now = hub.info().expect("the old hub still answers");
        assert_eq!((&now["pid"], &now["started_at"]), (&was["pid"], &was["started_at"]));
        assert_eq!(hub.projects(), all);
        assert_eq!(hub.hubs(), [was["pid"].as_u64().unwrap()]);
        assert_eq!(hub_dir.join("started").exists(), starts, "{why}");
    }
    // With a gm that works, the same hub still hands over.
    hub.install(None);
    let o = hub.restart();
    assert!(o.status.success(), "{}\n{}", said(&o), hub.log());
    assert_ne!(hub.info().expect("the same port answers")["started_at"], was["started_at"]);
    assert_eq!(hub.projects(), all);
}

/// A hub started beside another one, by this test in the other one's place.
struct Beside {
    process: Child,
    says: std::io::PipeReader,
    go: Option<std::io::PipeWriter>,
}

impl Beside {
    fn start(hub: &Hub, whose: &str, with_pipes: bool) -> Beside {
        use std::os::{fd::AsRawFd, unix::process::CommandExt};
        let l = std::net::TcpListener::bind(("127.0.0.1", hub.port)).unwrap();
        let ((says, to_say), (to_hear, go)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
        let (socket, say, hear) = (l.as_raw_fd(), to_say.as_raw_fd(), to_hear.as_raw_fd());
        let addr = format!("127.0.0.1:{}", hub.port);
        let mut c = hub.command(hub.gm());
        c.args(["hub", "--listen", &addr]).stdout(Stdio::null()).stderr(Stdio::null());
        c.env("GITTEM_HANDOVER", format!("{whose}|{addr}={socket}||{say},{hear}"));
        let open = if with_pipes { vec![socket, say, hear] } else { vec![socket] };
        // SAFETY: between fork and exec it only makes a system call, on files that are open here.
        unsafe {
            c.pre_exec(move || {
                open.iter().for_each(|fd| {
                    libc::fcntl(*fd, libc::F_SETFD, 0);
                });
                Ok(())
            })
        };
        Beside { process: c.spawn().unwrap(), says, go: Some(go) }
    }

    /// Whether it says that it has the ports, or ends before that.
    fn took_them(&mut self) -> bool {
        self.says.read_exact(&mut [0u8]).is_ok()
    }
}

/// The hub that started it can end at any moment: then a trial ends too, and only the one that was
/// to go on in its place does.
#[test]
fn a_hub_beside_one_that_is_gone_goes_on_only_when_it_was_meant_to() {
    let hub = Hub::prepare("beside");
    let state = || hub.dir.join("home/.gittem/hub.token").exists();
    let mut trial = Beside::start(&hub, "try", true);
    assert!(trial.took_them());
    drop(trial.go.take());
    assert!(trial.process.wait().unwrap().success());
    let mut without = Beside::start(&hub, "next", false);
    assert!(!without.took_them() && !without.process.wait().unwrap().success());
    assert!(!state() && hub.info().is_none(), "neither has changed anything");

    let mut next = Beside::start(&hub, "next", true);
    assert!(next.took_them());
    assert!(!state(), "it waits");
    drop(next.go.take());
    assert!(next.took_them(), "it says that it serves");
    hub.until("it answers", |h| h.info().is_some());
    let _ = next.process.kill();
    let _ = next.process.wait();
}
