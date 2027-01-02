//! After edits: the checkers' new errors in the change, notes on code that changed, the tests
//! that use it, and, at `stop`, what the change still needs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::inbox::inbox;
use super::notes::{stale_item, stale_notes};
use super::turn::Checkout;
use super::users::users_of;
use super::{Hub, Item, Touched, count, list};
use crate::checks::Kind;
use crate::git;
use crate::hub::diag;
use crate::index::CodeIndex;
use crate::notes::State;
use crate::text::hash;

/// New type and lint errors in the change (vs its base), once the project's checkers have run
/// after this session's last edits (X11). The hub checks a worktree when its edits go quiet; the
/// edit itself is too early to wait for that, so the verdict comes with the session's next
/// moment. Silent for a session that edited nothing here that a checker looks at.
pub(super) fn problems(hub: &Hub, root: &Path, edited: &HashMap<PathBuf, u64>) -> Vec<Item> {
    let mine = checkable(root, edited);
    if mine.is_empty() || !diag::auto_enabled(root) {
        return Vec::new();
    }
    let Some(st) = hub.diag.get(root) else { return Vec::new() };
    let Some(r) = &st.report else { return Vec::new() };
    // Errors in files edited after the check started may already be gone.
    let since = started(&st);
    let unchecked: HashSet<&str> = mine.iter().filter(|(_, t)| *t > since).map(|(f, _)| f.as_str()).collect();
    let ours: HashSet<&str> = mine.iter().map(|(f, _)| f.as_str()).collect();
    let mut errs: Vec<&crate::diagnostics::Diag> =
        r.new.iter().filter(|d| d.severity == "error" && !unchecked.contains(d.path.as_str())).collect();
    if errs.is_empty() {
        return Vec::new();
    }
    errs.sort_by_key(|d| (!ours.contains(d.path.as_str()), d.path.clone(), d.line));
    // One error checked twice (a crate's lib and test targets) is one error.
    let mut seen = HashSet::new();
    errs.retain(|d| seen.insert((d.path.clone(), d.line, d.code.clone(), d.message.clone())));
    let n = errs.len();
    let list: Vec<String> = errs
        .iter()
        .take(5)
        .map(|d| {
            let msg: String = d.message.lines().next().unwrap_or("").chars().take(140).collect();
            format!(
                "`{}:{}` {msg} ({}{})",
                d.path,
                d.line,
                d.tool,
                if d.code.is_empty() { String::new() } else { format!(" {}", d.code) }
            )
        })
        .collect();
    let elsewhere = errs.iter().filter(|d| !ours.contains(d.path.as_str())).count();
    vec![Item {
        key: format!("problems:{}", root.display()),
        kind: "diagnostics",
        text: format!(
            "{} in the change{}: {}{}",
            count(n, "new type or lint error"),
            match elsewhere {
                0 => String::new(),
                e if e == n => format!(", in {} you didn't edit", if n == 1 { "a file" } else { "files" }),
                e => format!(" ({e} in files you didn't edit)"),
            },
            list.join("; "),
            if n > 5 { format!("; and {} more", n - 5) } else { String::new() }
        ),
        reason: "the project's own checkers ran after your last edit, compared with the base; `check_changes` lists them all".into(),
    }]
}

pub(super) fn edited(hub: &Hub, idx: &CodeIndex, root: &Path, rel: &str, touched: &[Touched], items: &mut Vec<Item>) {
    let quals: Vec<String> = touched
        .iter()
        .map(|t| match &t.container {
            Some(c) if c != &t.name => format!("{c}.{}", t.name),
            _ => t.name.clone(),
        })
        .collect();
    let v = hub.context.notes(idx, root);
    if !v.notes.is_empty() {
        for (n, r) in stale_notes(idx, root, &v, &[rel.to_string()], if quals.is_empty() { None } else { Some(&quals) })
        {
            if r.state != State::Moved {
                items.push(stale_item(&n, &r));
            }
        }
        // The edit may have written the first such place the agent sees.
        super::notes::pattern_notes(&v, (idx, root), rel, &quals, items);
    }
    let mut tests: Vec<String> = Vec::new();
    let mut what: Vec<String> = Vec::new();
    for t in touched.iter().take(3) {
        let Some(u) = users_of(idx, rel, t).filter(|u| !u.unsettled) else { continue };
        what.push(u.name.clone());
        for f in u.linked.into_iter().chain(u.by_name) {
            if crate::impact::is_test_path(&f) && !tests.contains(&f) {
                tests.push(f);
            }
        }
    }
    if what.is_empty() {
        for d in idx.dependents(rel) {
            if crate::impact::is_test_path(d) && !tests.iter().any(|t| t == d) {
                tests.push(d.to_string());
            }
        }
        what.push(rel.to_string());
    }
    if crate::impact::is_test_path(rel) {
        return;
    }
    if tests.is_empty() {
        return;
    }
    items.push(Item {
        key: format!("tests:{rel}#{}", what.join(",")),
        kind: "tests",
        text: format!(
            "{} test file{} use{} {}: {}. `gm test --affected` runs every test the change reaches",
            tests.len(),
            if tests.len() == 1 { "" } else { "s" },
            if tests.len() == 1 { "s" } else { "" },
            list(&what, 3),
            list(&tests, 5)
        ),
        reason: "you changed it".into(),
    });
}

/// What kind an item is that says a check wasn't done in time.
pub(super) const UNFINISHED: &str = "unfinished";

/// Nothing comes of an edit's check when it hasn't started by then: the watcher waits 400 ms.
const SOON: u64 = 1500;

/// The checkers' verdict on the last edits, waiting a little for a check that is due. One that
/// isn't there in time is said to be missing, which is not the same as finding nothing.
pub(super) fn verdict(c: &Checkout, wait: Duration) -> Vec<Item> {
    let wait = wait.min(c.until.at.saturating_duration_since(Instant::now()));
    let missing = await_checkers(&c.hub, &c.root, &c.edited, wait);
    // Their own keys: being told after an edit doesn't take it off the list before stopping.
    let mut items = problems(&c.hub, &c.root, &c.edited);
    for i in &mut items {
        i.key = format!("stop-{}", i.key);
    }
    if let Some(why) = missing {
        items.push(Item {
            key: format!("unfinished:{}", c.root.display()),
            kind: UNFINISHED,
            text: "The type check of your last edits isn't finished, so errors in them aren't known yet. New ones are said at your next step; `check_changes` waits for them.".into(),
            reason: why,
        });
    } else {
        items.extend(unanswered(&c.hub, &c.root, &c.edited));
    }
    items
}

/// A checker the project uses that gave no answer on the change: without a word, that reads as
/// no errors.
fn unanswered(hub: &Hub, root: &Path, edited: &HashMap<PathBuf, u64>) -> Option<Item> {
    let last_edit = checkable(root, edited).iter().map(|x| x.1).max()?;
    let st = hub.diag.get(root)?;
    // A check from before the last edits says nothing about them.
    if !diag::auto_enabled(root) || st.stale || st.error.is_some() || started(&st) < last_edit {
        return None;
    }
    let places: Vec<String> =
        st.report.iter().flat_map(|r| &r.runs).filter(|r| r.unanswered()).map(|r| r.place()).collect();
    (!places.is_empty()).then(|| Item {
        key: format!("unanswered:{}", root.display()),
        kind: "diagnostics",
        text: format!(
            "Your change isn't fully checked: {} failed or isn't installed, so type or lint errors can be missing. `gm diag` says why.",
            places.join(", ")
        ),
        reason: "the project uses this checker, and it gave no answer on your change".into(),
    })
}

/// Edits a checker would look at, as the checkout names them, with when they were made.
fn checkable(root: &Path, edited: &HashMap<PathBuf, u64>) -> Vec<(String, u64)> {
    edited
        .iter()
        .filter(|(f, _)| crate::diagnostics::checkable(f))
        .filter_map(|(f, t)| f.strip_prefix(root).ok().map(|r| (r.to_string_lossy().replace('\\', "/"), *t)))
        .collect()
}

fn started(s: &diag::WtState) -> u64 {
    s.report.as_ref().map_or(0, |r| s.at.saturating_sub(r.ms))
}

/// Wait for a check that has seen the last edits. Why there is none, if one is still to come.
fn await_checkers(hub: &Hub, root: &Path, edited: &HashMap<PathBuf, u64>, wait: Duration) -> Option<String> {
    let last_edit = checkable(root, edited).iter().map(|x| x.1).max()?;
    if !diag::auto_enabled(root) {
        return None;
    }
    let began = Instant::now();
    loop {
        let s = hub.diag.get(root)?;
        if !s.running && s.report.is_some() && started(&s) >= last_edit {
            return None;
        }
        let left = wait.saturating_sub(began.elapsed());
        if !s.running {
            // It wasn't let start: for want of memory.
            if let Some(why) = s.error.as_ref().filter(|_| s.stale) {
                return Some(why.clone());
            }
            if crate::sysdetect::now_ms().saturating_sub(last_edit) > SOON {
                return None;
            }
        } else if began.elapsed() > Duration::from_millis(300)
            && let Some(why) = hub.diag.longer_than(root, left)
        {
            return Some(why);
        }
        if left.is_zero() || crate::cancel::check().is_err() {
            return s.running.then(|| "it was still running when the turn ended".into());
        }
        std::thread::sleep(Duration::from_millis(50).min(left));
    }
}

/// The project's rules that fail on what the session edited, what its change must bring along, the
/// contracts it breaks and the tests it weakens.
pub(super) fn rules(c: &Checkout) -> Vec<Item> {
    let root = &c.root;
    let mut items = vec![];
    let Ok(r) = crate::checks::run(root, crate::checks::Mode::Change, None) else { return items };
    // Only what this session's edits broke: the branch may hold other work, and its rules'
    // failures there are for whoever made it.
    let mine = c.mine();
    let failing: Vec<String> = r
        .checks
        .iter()
        .filter(|c| c.status == "fail" && c.def.severity == "error")
        .filter(|c| !matches!(c.def.kind, Kind::ChangeTogether | Kind::ContractBreaks | Kind::WeakenedTests))
        .filter_map(|c| {
            let here: Vec<_> = c.violations.iter().filter(|v| mine.contains(&v.path)).collect();
            let v = here.first()?;
            let at = format!(" ({}{}: {})", v.path, v.line.map(|l| format!(":{l}")).unwrap_or_default(), v.message);
            Some(format!(
                "`{}`: {} violation{} in the files you edited{at}",
                c.def.id,
                here.len(),
                if here.len() == 1 { "" } else { "s" }
            ))
        })
        .collect();
    // What the change must bring along, for the files this session touched.
    let owed: Vec<String> = r
        .checks
        .iter()
        .filter(|c| c.def.kind == crate::checks::Kind::ChangeTogether)
        .flat_map(|c| {
            let missing = c.violations.iter().filter(|v| mine.contains(&v.path));
            let missing = missing.map(|v| format!("`{}`: `{}`: {}", c.def.id, v.path, v.message));
            let open =
                c.note.iter().filter(|n| c.status == "open" && mine.iter().any(|m| n.contains(&format!("`{m}`"))));
            missing.take(3).chain(open.map(|n| format!("`{}`: {n}", c.def.id))).collect::<Vec<_>>()
        })
        .collect();
    if !owed.is_empty() {
        items.push(Item {
            key: format!("owed:{:x}", hash(&owed.join("|"))),
            kind: "checks",
            text: format!("Still open for this change: {}", owed.join("; ")),
            reason: "rules in gittem.toml about what a change comes with; for an exception, \
                     `gittem-allow: <id> <reason>` in the file named"
                .into(),
        });
    }
    // Warnings too: that no user was found here doesn't mean there is none.
    let broken: Vec<String> = r
        .contracts
        .iter()
        .filter(|c| c.open() && mine.contains(&c.path))
        .map(crate::breaking::check::message)
        .collect();
    if !broken.is_empty() && r.checks.iter().any(|c| c.def.kind == Kind::ContractBreaks && c.status == "fail") {
        let more = if broken.len() > 5 { format!("; and {} more", broken.len() - 5) } else { String::new() };
        items.push(Item {
            key: format!("stop-contracts:{:x}", hash(&broken.join("|"))),
            kind: "contract",
            text: format!(
                "The change breaks a contract: {}{more}",
                broken.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
            ),
            reason: crate::breaking::check::MEANT.into(),
        });
    }
    // A test file deleted with `rm` isn't among the edits.
    let deleted =
        |p: &str| !root.join(p).exists() && git::read(root, &["cat-file", "-e", &format!("HEAD:./{p}")]).is_some();
    let weaker: Vec<_> = r.weakened.iter().filter(|w| mine.contains(&w.path) || deleted(&w.path)).cloned().collect();
    if !weaker.is_empty() {
        let lines = crate::weakened::lines(&weaker);
        let more = if lines.len() > 5 { format!("; and {} more", weaker.len() - 5) } else { String::new() };
        items.push(Item {
            key: format!("stop-weakened:{:x}", hash(&lines.join("|"))),
            kind: "tests",
            text: format!(
                "This change weakens tests: {}{more}. Say so when you report the work.",
                lines[..lines.len().min(5)].join("; ")
            ),
            reason: crate::weakened::check::MEANT.into(),
        });
    }
    if !failing.is_empty() {
        items.push(Item {
            key: format!("checks:{:x}", hash(&failing.join("|"))),
            kind: "checks",
            text: format!("Enforced rules fail on the change: {}", failing.join("; ")),
            reason: "`gm check` fails in CI; `check_changes` has every violation".into(),
        });
    }
    items
}

pub(super) fn dropped(c: &Checkout) -> Vec<Item> {
    let root = &c.root;
    let mut items = vec![];
    let base = crate::checks::resolve_base(root, None, None);
    // A change of the base's that merging this would lose. Whoever settles the conflict often isn't
    // who deleted the file, so it's asked of any session that worked on the branch.
    if !c.edited.is_empty()
        && let Some(d) = base.base.as_deref().and_then(|b| crate::dropped::check(root, b, None))
    {
        let asked: Vec<String> = d.files.iter().take(3).map(|f| f.ask(&d.base)).collect();
        if !asked.is_empty() {
            items.push(Item {
                key: format!("dropped:{:x}", hash(&asked.join("|"))),
                kind: "dropped",
                text: asked.join(" "),
                reason: "git doesn't ask again once the base is merged; `gm base` lists every such file".into(),
            });
        }
    }
    items
}

pub(super) fn changelog(c: &Checkout) -> Vec<Item> {
    let root = &c.root;
    if !root.join(".gittem/changes").is_dir() {
        return vec![];
    }
    let Ok(d) = crate::changelog::diff(root, None, None) else { return vec![] };
    if crate::cancel::check().is_err() {
        return vec![];
    }
    let c = crate::changelog::check(root, &d);
    if c.ok {
        return vec![];
    }
    let mut items = vec![];
    let hint = c
        .draft
        .as_ref()
        .map(|d| format!(" A draft: \"{}\"", d.text.chars().take(200).collect::<String>()))
        .unwrap_or_default();
    items.push(Item {
        key: format!("changelog:{:x}", hash(&c.problems.join("|"))),
        kind: "changelog",
        text: format!("{}{hint}", c.problems.join(" ")),
        reason: "the change moves the public surface; the `changelog` tool or `gm changelog add` writes the entry"
            .into(),
    });
    items
}

pub(super) fn docs(c: &Checkout) -> Vec<Item> {
    let mut items = vec![];
    let Ok(found) = crate::docs::breaks(&c.root, Some(&c.idx), None) else { return items };
    let breaks: Vec<String> = found
        .iter()
        .filter(|b| !b.fixed)
        .map(|b| {
            format!(
                "`{}`:{} names `{}`{}",
                b.doc,
                b.line,
                b.path,
                b.renamed_to.as_ref().map(|t| format!(" (now `{t}`)")).unwrap_or_else(|| " (deleted)".into())
            )
        })
        .collect();
    if !breaks.is_empty() {
        items.push(Item {
            key: format!("docbreaks:{:x}", hash(&breaks.join("|"))),
            kind: "docs",
            text: format!(
                "Docs reference files this change removes or renames: {}",
                breaks.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
            ),
            reason: "`gm docs check --fix` rewrites renamed ones".into(),
        });
    }
    items
}

fn changed_files(root: &Path) -> Vec<String> {
    let base = crate::checks::resolve_base(root, None, None);
    crate::checks::changed_files(root, &base).unwrap_or_default()
}

/// Notes on code the change touched.
pub(super) fn notes(c: &Checkout) -> Vec<Item> {
    let (idx, root) = (&c.idx, &c.root);
    let mut items = vec![];
    let v = c.hub.context.notes(idx, root);
    if !v.notes.is_empty() {
        let stale = stale_notes(idx, root, &v, &changed_files(root), None);
        for (n, r) in stale.iter().filter(|(_, r)| r.state != State::Moved).take(5) {
            // Its own key: being told after the edit doesn't take it off the list before stopping.
            let mut i = stale_item(n, r);
            i.key = format!("stop-{}", i.key);
            items.push(i);
        }
        let moved: Vec<String> = stale
            .iter()
            .filter(|(_, r)| r.state == State::Moved)
            .map(|(n, r)| format!("`{}` → `{}`", n.front.anchor, r.moved_to.as_deref().unwrap_or("?")))
            .collect();
        if !moved.is_empty() {
            items.push(Item {
                key: format!("notes-moved:{:x}", hash(&moved.join("|"))),
                kind: "note",
                text: format!(
                    "Notes whose code this change moved: {}. `gm notes check --fix` updates their anchors",
                    moved.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                ),
                reason: "so the notes keep reaching whoever works on that code".into(),
            });
        }
    }
    items
}

pub(super) fn messages(c: &Checkout) -> Vec<Item> {
    let mut items = vec![];
    if let Some(b) = git::read_trimmed(&c.root, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|b| b != "HEAD") {
        inbox(&c.hub, &c.p, &c.root, &b, &changed_files(&c.root), &mut items);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::diag::WtState;
    use crate::sysdetect::now_ms;

    /// The end of a turn waits only for a check that may still come in time, and says so when it
    /// doesn't.
    #[test]
    fn waits_for_a_check_only_while_it_may_come() {
        let hub = Hub::new("t".into(), "tok".into(), None);
        let root = std::env::temp_dir().join(format!("gm-await-{}", uuid::Uuid::new_v4()));
        let ask = |file: &str, ago: u64| {
            let edited = [(root.join(file), now_ms() - ago)].into();
            let t = Instant::now();
            (await_checkers(&hub, &root, &edited, Duration::from_millis(900)), t.elapsed())
        };
        let quick = Duration::from_millis(250);
        let report = |ms| Some(crate::diagnostics::Report { ms, ..Default::default() });
        let idle = WtState { at: now_ms() - 60_000, report: report(50), ..Default::default() };
        hub.diag.set(&root, idle.clone(), None, Duration::ZERO);

        let (why, took) = ask("README.md", 100);
        assert!(why.is_none() && took < quick, "no checker reads it: {why:?} {took:?}");
        let (why, took) = ask("src/a.py", 5_000);
        assert!(why.is_none() && took < quick, "nothing is coming: {why:?} {took:?}");
        hub.diag.set(&root, WtState { at: now_ms(), ..idle.clone() }, None, Duration::ZERO);
        let (why, took) = ask("src/a.py", 1_000);
        assert!(why.is_none() && took < quick, "it has seen the edit: {why:?} {took:?}");

        let short = WtState { stale: true, error: Some("not enough memory".into()), ..idle.clone() };
        hub.diag.set(&root, short, None, Duration::ZERO);
        let (why, took) = ask("src/a.py", 100);
        assert!(why.as_deref() == Some("not enough memory") && took < quick, "{why:?} {took:?}");

        let runs = WtState { running: true, ..idle };
        hub.diag.set(&root, runs.clone(), None, Duration::ZERO);
        let (why, took) = ask("src/a.py", 100);
        assert!(why.is_some_and(|w| w.contains("waits for other checks")) && took < quick * 3, "{took:?}");
        hub.diag.set(&root, runs.clone(), Some(Duration::from_secs(1)), Duration::from_secs(40));
        let (why, took) = ask("src/a.py", 100);
        assert!(why.is_some_and(|w| w.contains("took 40")) && took < quick * 3, "{took:?}");
        // How long it takes isn't known: worth the wait, and no longer than that.
        hub.diag.set(&root, runs, Some(Duration::ZERO), Duration::ZERO);
        let (why, took) = ask("src/a.py", 100);
        assert!(why.is_some() && took >= Duration::from_millis(850) && took < Duration::from_secs(3), "{took:?}");
    }

    #[test]
    fn says_which_checker_gave_no_answer() {
        let hub = Hub::new("t".into(), "tok".into(), None);
        let root = std::env::temp_dir().join(format!("gm-unanswered-{}", uuid::Uuid::new_v4()));
        let run = |tool: &str, status: &str, suggested: bool| crate::diagnostics::ToolRun {
            tool: tool.into(),
            job: "typecheck".into(),
            lang: "python".into(),
            unit: String::new(),
            status: status.into(),
            ms: 1,
            errors: 0,
            warnings: 0,
            detail: None,
            suggested,
        };
        let ask = |runs, file: &str, edited_ago: u64| {
            let report = Some(crate::diagnostics::Report { runs, ..Default::default() });
            hub.diag.set(&root, WtState { at: now_ms() - 500, report, ..Default::default() }, None, Duration::ZERO);
            unanswered(&hub, &root, &[(root.join(file), now_ms() - edited_ago)].into()).map(|i| i.text)
        };
        let said = |runs, file: &str| ask(runs, file, 1_000);
        let failed = || vec![run("ruff", "ran", false), run("ty", "failed", false)];
        assert!(said(failed(), "src/a.py").is_some_and(|t| t.contains(": ty in . failed")));
        assert!(said(failed(), "README.md").is_none(), "no checker reads it");
        assert!(ask(failed(), "src/a.py", 100).is_none(), "that check is from before the edit");
        assert!(said(vec![run("ruff", "ran", false), run("ty", "missing", true)], "src/a.py").is_none());
    }
}
