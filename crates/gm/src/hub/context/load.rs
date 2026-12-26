//! An overloaded machine, said before a test run and after one that ran out of time: what fails
//! then may be the machine's doing. Several agents on one machine make this ordinary, and only
//! the hub sees all of them.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use super::{Hub, Item, Request, Session, heard_of};
use crate::machine::overload::{self, Overload};
use crate::sysdetect::now_ms;

/// A test run nobody saw the end of (its agent was stopped) isn't running for ever.
const LONGEST: u64 = 30 * 60_000;

/// What a session knows of the machine's load.
#[derive(Default)]
pub(super) struct Load {
    /// Its test run: since when, and in which checkout.
    running: Option<(u64, PathBuf)>,
    /// It was told, and the machine has been overloaded at each of its test runs since.
    told: bool,
}

/// Note where the session runs tests, or that it no longer does.
pub(super) fn track(hub: &Hub, req: &Request, root: Option<&Path>) {
    let Some(s) = req.session.as_deref().filter(|s| !s.is_empty()) else { return };
    let mut sessions = hub.context.sessions.lock().unwrap();
    match req.moment.as_str() {
        "tests" => {
            if let Some(r) = root {
                heard_of(&mut sessions, s).load.running = Some((now_ms(), r.to_path_buf()));
            }
        }
        "tested" | "failed" | "prompt" | "stop" => {
            if let Some(ss) = sessions.get_mut(s) {
                ss.load.running = None;
            }
        }
        _ => {}
    }
}

/// Before a test run on an overloaded machine: once, until a run finds it no longer is.
pub(super) fn before(hub: &Hub, req: &Request, root: &Path, items: &mut Vec<Item>) {
    let over = overload::now();
    let me = req.session.as_deref().filter(|s| !s.is_empty());
    let mut others = vec![];
    {
        let mut sessions = hub.context.sessions.lock().unwrap();
        if let Some(s) = me {
            let mine = &mut heard_of(&mut sessions, s).load;
            let told = std::mem::replace(&mut mine.told, over.is_some());
            if told && !req.repeat {
                return;
            }
        }
        if over.is_some() {
            others = running(sessions.iter().filter(|(k, _)| Some(k.as_str()) != me).map(|(_, s)| s), root);
        }
    }
    let Some(o) = over else { return };
    let who = match others.as_slice() {
        [] => String::new(),
        [one] => format!(" Another session is running tests: {one}."),
        many => format!(" {} other sessions are running tests: {}.", many.len(), many[..many.len().min(3)].join(", ")),
    };
    let elsewhere = free(hub).map(|n| format!(", or run them on `{n}`, which is free (`run_job`)")).unwrap_or_default();
    items.push(Item {
        // Each time it gets overloaded again is another one.
        key: format!("overload:{}", now_ms()),
        kind: "machine",
        text: format!("This machine is overloaded ({o}).{who} A test that times out now says little about the code."),
        reason: format!("run only the tests the change reaches (`gm test --affected`){elsewhere}"),
    });
}

/// The test runs of these sessions, the longest first: "`../shop-wt`, for 6 min".
fn running<'a>(sessions: impl Iterator<Item = &'a Session>, root: &Path) -> Vec<String> {
    let now = now_ms();
    let mut runs: Vec<(u64, &PathBuf)> = sessions
        .filter_map(|s| s.load.running.as_ref())
        .map(|(at, dir)| (now.saturating_sub(*at), dir))
        .filter(|(ms, _)| *ms < LONGEST)
        .collect();
    runs.sort_by_key(|(ms, _)| std::cmp::Reverse(*ms));
    let place = |dir: &Path| match (dir.parent() == root.parent(), dir.file_name()) {
        _ if dir == root => "in this checkout".to_string(),
        (true, Some(n)) => format!("in `../{}`", n.to_string_lossy()),
        _ => format!("in `{}`", dir.display()),
    };
    let time =
        |ms: u64| if ms < 90_000 { "just started".into() } else { format!("for {} min", (ms + 30_000) / 60_000) };
    runs.into_iter().map(|(ms, dir)| format!("{}, {}", place(dir), time(ms))).collect()
}

/// Another connected machine with little to do, which takes jobs.
fn free(hub: &Hub) -> Option<String> {
    let here = crate::sysdetect::host_name();
    let idle = |n: &super::super::state::NodeView| n.cpu_usage < 50.0 && n.load < f64::from(n.cpus) / 2.0;
    hub.nodes()
        .into_iter()
        .find(|n| n.status == "online" && n.runs_jobs && !n.hub && n.hostname != here && idle(n))
        .map(|n| n.name)
}

/// The run itself was ended for taking too long, before it could say which test failed.
static CUT_OFF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^.{0,40}\bcommand timed out\b|\btimed out after \d|\btimeout: sending signal").unwrap()
});

pub(super) fn cut_off(req: &Request, items: &mut Vec<Item>) {
    let out = req.output.as_deref().unwrap_or("");
    if req.failed == Some(false) || !CUT_OFF.is_match(out) || !crate::testruns::parse(out).failed.is_empty() {
        return;
    }
    if let Some(o) = overload::now() {
        items.push(said(o));
    }
}

fn said(o: Overload) -> Item {
    Item {
        key: format!("cut-off:{}", now_ms()),
        kind: "machine",
        text: format!(
            "The run was stopped for taking too long while this machine was overloaded ({o}), so it says little about whether a test is slow or hangs."
        ),
        reason: "run fewer of the tests, or run them again when it's less busy, before changing code for it".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::answer;
    use super::*;
    use crate::machine::overload::tests::LOAD;

    #[test]
    fn an_overloaded_machine_is_told_once_and_takes_the_blame_for_timeouts() {
        let top = std::env::temp_dir().join(format!("gm-load-{}", uuid::Uuid::new_v4()));
        let (main, other) = (top.join("shop"), top.join("garden"));
        std::fs::create_dir_all(&main).unwrap();
        std::fs::write(main.join("test_a.py"), "def test_a():\n    pass\n").unwrap();
        let git = |args: &[&str]| {
            crate::git::run(&main, &[&["-c", "user.name=t", "-c", "user.email=t@localhost"], args].concat()).unwrap();
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "init"]);
        git(&["remote", "add", "origin", main.to_str().unwrap()]);
        git(&["worktree", "add", "-q", "-b", "garden", other.to_str().unwrap()]);
        let hub = Hub::new("t".into(), "tok".into(), None);
        let p = hub.add_project(main.to_str().unwrap(), None, true).unwrap();
        hub.reindex_project(&p).unwrap();
        for l in crate::hub::worktrees::list(&main) {
            hub.upsert_worktree(&p.id, crate::hub::worktrees::inspect(&l, None, None));
        }
        let ask = |session: &str, dir: &Path, moment: &str, output: &str| {
            let req = Request {
                moment: moment.into(),
                session: Some(session.into()),
                cwd: Some(dir.to_string_lossy().into()),
                command: Some("pytest -q".into()),
                output: Some(output.into()),
                failed: (moment == "tested").then_some(!output.contains(" passed")),
                ..Default::default()
            };
            answer(&hub, &req).text
        };
        let slow = "FAILED test_a.py::test_a - Failed: Timeout >5.0s\n1 failed in 5.10s\n";

        LOAD.set(Some(12.0));
        assert_eq!(ask("b", &other, "tests", ""), "");
        assert_eq!(ask("a", &main, "tests", ""), "", "busy, not overloaded");
        LOAD.set(Some(104.0));
        let said = ask("a", &main, "tests", "");
        assert!(said.contains("overloaded (load 104 on 10 cores)"), "{said}");
        assert!(said.contains("Another session is running tests: in `../garden`, just started."), "{said}");
        assert_eq!(ask("a", &main, "tests", ""), "", "once");
        let said = ask("a", &main, "tested", slow);
        assert!(said.contains("`test_a.py::test_a`: this machine: it timed out while"), "{said}");
        let wrong = "FAILED test_a.py::test_a - AssertionError: timed out is False\n1 failed in 5.10s\n";
        let said = ask("a", &main, "tested", wrong);
        assert!(!said.contains("this machine"), "a wrong result is one under any load: {said}");
        let said = ask("a", &main, "tested", "Command timed out after 2m 0s\n");
        assert!(said.contains("stopped for taking too long while"), "{said}");

        // The other one's run ended, and the machine had a rest in between.
        ask("b", &other, "tested", "1 passed in 0.10s\n");
        LOAD.set(Some(5.0));
        assert!(!ask("a", &main, "tests", "").contains("overloaded"));
        LOAD.set(Some(90.0));
        let said = ask("a", &main, "tests", "");
        assert!(said.contains("load 90") && !said.contains("garden"), "{said}");
        // Only the wrong result counts against the test, not the timeout.
        let flaky = crate::testruns::flaky(&main);
        assert_eq!(flaky.iter().map(|f| f.fails).collect::<Vec<_>>(), [1], "{flaky:?}");
        LOAD.set(None);
        std::fs::remove_dir_all(&top).unwrap();
    }
}
