//! The queue with real locks and processes, in folders of its own.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("gm-turns-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn ticket(&self, command: &str, kind: Kind, expected: Option<u64>) -> Ticket {
        let job =
            Job { command: command.into(), cwd: "/w/shop".into(), kind, since: now_ms(), expected, ..Job::default() };
        Ticket::take(&self.0, job).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_big_machine_has_more_turns() {
    assert_eq!([4, 8, 22, 48, 64].map(for_cores), [1, 1, 1, 2, 2]);
}

#[test]
fn jobs_run_in_order_and_are_told_what_they_wait_for() {
    let d = Dir::new();
    let mut a = d.ticket("cargo build", Kind::Cpu, Some(60_000));
    let mut b = d.ticket("pnpm build", Kind::Cpu, Some(30_000));
    let mut c = d.ticket("go build", Kind::Cpu, None);
    // Before the first has started, the second leaves the turn to it.
    assert!(b.ask(1).unwrap().unwrap().contains("others are first; 1 more before this one"));
    assert_eq!(a.ask(1).unwrap(), None);
    let said = c.ask(1).unwrap().unwrap();
    assert!(said.starts_with("waiting for a turn: `cargo build` in shop, for 0 s; 1 more before"), "{said}");
    assert!(said.ends_with("about 2 min to go") || said.ends_with("about 89 s to go"), "{said}");
    let v = view(&d.0, 1);
    assert_eq!((v.running.len(), v.waiting.len()), (1, 2));
    assert!(v.text.contains("waiting, 2 in line: `go build`"), "{}", v.text);
    drop(a);
    assert!(c.ask(1).unwrap().is_some());
    assert_eq!(b.ask(1).unwrap(), None);
    // It has never run before, so nobody can say how long those after it wait.
    drop(b);
    assert_eq!(c.ask(1).unwrap(), None);
    let mut e = d.ticket("make", Kind::Cpu, None);
    assert!(!e.ask(1).unwrap().unwrap().contains("to go"));
    // Two at once, or no queue at all.
    assert_eq!(e.ask(2).unwrap(), None);
    assert_eq!(d.ticket("make", Kind::Cpu, None).ask(0).unwrap(), None);
}

#[test]
fn work_that_takes_the_memory_never_runs_twice_at_once() {
    let d = Dir::new();
    let mut a = d.ticket("a", Kind::Memory, None);
    let mut b = d.ticket("b", Kind::Memory, None);
    let mut c = d.ticket("c", Kind::Cpu, None);
    assert_eq!(a.ask(2).unwrap(), None);
    assert!(b.ask(2).unwrap().is_some());
    // The other turn isn't kept free for it.
    assert_eq!(c.ask(2).unwrap(), None);
    drop(a);
    assert_eq!(b.ask(2).unwrap(), None);
}

/// Not a test by itself: a job in a process of its own that can be killed.
#[test]
#[ignore = "run by the test below"]
fn as_a_job() {
    let mut t = Ticket::take(Path::new(&std::env::var("GM_TEST_TURNS").unwrap()), Job::default()).unwrap();
    t.wait(1, |_| {}).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_killed_job_gives_up_its_turn() {
    let d = Dir::new();
    let mut job = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "turns::tests::as_a_job"])
        .env("GM_TEST_TURNS", &d.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while view(&d.0, 1).running.is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut mine = d.ticket("mine", Kind::Cpu, None);
    assert!(mine.ask(1).unwrap().is_some());
    job.kill().unwrap();
    job.wait().unwrap();
    assert_eq!(mine.ask(1).unwrap(), None);
    assert_eq!(view(&d.0, 1).running.len(), 1);
}

#[test]
fn many_at_once_never_pass_the_limit() {
    let d = Dir::new();
    let (on, most, done) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let mut t = d.ticket("x", Kind::Cpu, None);
                t.wait(2, |_| {}).unwrap();
                most.fetch_max(on.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                on.fetch_sub(1, Ordering::SeqCst);
                done.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
    assert_eq!((most.into_inner(), done.into_inner()), (2, 8));
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1, "only the queue's lock is left");
}

#[test]
fn knows_heavy_work_from_the_project_and_from_before() {
    let d = Dir::new();
    let root = d.0.join("shop");
    std::fs::create_dir_all(&root).unwrap();
    crate::git::run(&root, &["init", "-q"]).unwrap();
    let root = crate::up::git_root(&root).unwrap();
    std::fs::write(root.join("gittem.toml"), "[heavy]\ncpu = [\"make all*\"]\nmemory = [\"pnpm e2e\"]\n").unwrap();
    let is = |line: &str| heavy(&d.0, &root, line).map(|h| (h.kind, h.listed, h.command));
    assert_eq!(is("nice -n 5 make all -j8 2>&1 | tail -3"), Some((Kind::Cpu, true, "make all -j8".into())));
    assert_eq!(is("make all && pnpm e2e").unwrap().0, Kind::Memory);
    assert_eq!(is("make fmt"), None);
    // Wrapped already.
    assert_eq!(is("gm run --heavy cpu --no-secrets -- sh -c 'make all'"), None);

    assert_eq!(known::shown("sh -c 'make all | tail -3'"), "make all | tail -3");
    assert_eq!(known::shown("sh build.sh"), "sh build.sh");

    assert_eq!(is("cargo build --release"), None);
    record(&d.0, &root, "sh -c 'cd web && cargo build --release'", Kind::Cpu, 90_000);
    assert_eq!(is("bash -c 'cargo build --release'"), Some((Kind::Cpu, false, "cargo build --release".into())));
    assert_eq!(estimate(&d.0, &root, "cargo build --release"), Some(90_000));
    assert_eq!(is("cargo build"), None);
    // One that is quick by now needs no turn.
    for _ in 0..3 {
        record(&d.0, &root, "cargo build --release", Kind::Cpu, 800);
    }
    assert_eq!(is("cargo build --release"), None);
}
