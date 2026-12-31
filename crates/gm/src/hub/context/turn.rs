//! The end of a turn: what the session's change in each checkout still needs, within one deadline
//! for all of it. Checkouts are looked at side by side, in steps that say what they found as they
//! finish, so what is known when time runs out is said, and so is what isn't known.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::{Item, Project, Request, change, generated, left, lesson, list, overlap, place, testing};
use crate::cancel::Until;
use crate::hub::SharedHub;
use crate::index::CodeIndex;

/// For all of a turn's end, from the hook's question on.
const LIMIT: Duration = Duration::from_secs(4);
/// For the checkers' verdict on the last edits: past it, the next moment brings it.
const CHECKERS: Duration = Duration::from_millis(1500);
/// Lanes at once, whatever the number of checkouts, besides those that wait for the checkers.
const AT_ONCE: usize = 8;

/// What a checkout's change is asked, in the order it is said.
const STEPS: [Step; 13] = [
    Step { name: "checkers", lane: 0, run: |c| change::verdict(c, CHECKERS) },
    Step { name: "rules", lane: 1, run: change::rules },
    Step { name: "dropped", lane: 3, run: change::dropped },
    Step { name: "changelog", lane: 2, run: change::changelog },
    Step { name: "docs", lane: 2, run: change::docs },
    Step { name: "notes", lane: 3, run: change::notes },
    Step { name: "inbox", lane: 3, run: change::messages },
    Step { name: "tests", lane: 3, run: |c| items(|i| testing::untested(&c.idx, &c.root, &c.edited, c.tested, i)) },
    Step { name: "base", lane: 3, run: |c| items(|i| overlap::base_moved(&c.root, i)) },
    Step { name: "migrations", lane: 3, run: |c| items(|i| overlap::migrations(&c.hub, &c.p, &c.root, None, i)) },
    Step { name: "generated", lane: 3, run: |c| items(|i| generated::left(&c.hub, c.session(), &c.root, i)) },
    Step { name: "lesson", lane: 3, run: lesson },
    Step { name: "left", lane: 4, run: |c| items(|i| left::stop(&c.hub, &c.req, &c.p.id, &c.root, i)) },
];
/// The one about the session, not a checkout's change: its things still running elsewhere.
const LEFT: usize = STEPS.len() - 1;
/// Those `gm check` answers too.
const CHECKED: [&str; 4] = ["rules", "dropped", "changelog", "docs"];

struct Step {
    name: &'static str,
    /// Steps of one lane run one after another, so they share what they read.
    lane: u8,
    run: fn(&Checkout) -> Vec<Item>,
}

/// A checkout the session changed.
pub(super) struct Checkout {
    pub hub: SharedHub,
    pub req: Arc<Request>,
    pub p: Arc<Project>,
    pub idx: Arc<CodeIndex>,
    pub root: PathBuf,
    pub edited: HashMap<PathBuf, u64>,
    /// When the session last ran tests there.
    pub tested: u64,
    /// The one the answer is for.
    pub main: bool,
    pub until: Until,
}

impl Checkout {
    pub fn session(&self) -> &str {
        self.req.session.as_deref().unwrap_or("")
    }

    /// The session's files, as the checkout names them.
    pub fn mine(&self) -> HashSet<String> {
        let rel = |f: &PathBuf| f.strip_prefix(&self.root).ok().map(|r| r.to_string_lossy().replace('\\', "/"));
        self.edited.keys().filter_map(rel).collect()
    }
}

fn items(f: impl FnOnce(&mut Vec<Item>)) -> Vec<Item> {
    let mut out = vec![];
    f(&mut out);
    out
}

fn lesson(c: &Checkout) -> Vec<Item> {
    if !c.main {
        return vec![];
    }
    let history = c.hub.context.history(&c.p, &c.idx);
    let since = c.hub.context.started(c.session()).unwrap_or(u64::MAX);
    items(|i| lesson::offer(&c.root, history.as_deref(), &c.edited, since, i))
}

/// What the end of a turn came to.
#[derive(Default)]
pub(super) struct End {
    pub items: Vec<Item>,
    /// How long each step took, in ms: the longest, of several checkouts.
    pub phases: Vec<(&'static str, u64)>,
    /// Steps that weren't finished.
    pub late: Vec<&'static str>,
}

/// The place of a checkout, its files with when they were edited, and when tests last ran there.
pub(super) type Changed = (place::Place, HashMap<PathBuf, u64>, u64);

/// `began`: when the hook asked. `own`: the checkout the agent is in; others are named.
pub(super) fn end(hub: &SharedHub, req: &Request, began: Instant, own: Option<&Path>, of: Vec<Changed>) -> End {
    within(hub, req, began + LIMIT, own, of, &STEPS)
}

/// One message: which checkout and step, and what it found and how long it took.
type Said = (usize, usize, Vec<Item>, u64);

fn within(
    hub: &SharedHub,
    req: &Request,
    at: Instant,
    own: Option<&Path>,
    of: Vec<Changed>,
    steps: &'static [Step],
) -> End {
    let until = Until { at, gone: req.gone.clone() };
    let req = Arc::new(req.clone());
    let began = Instant::now();
    let mut lanes: VecDeque<(usize, Arc<Checkout>, Vec<usize>)> = VecDeque::new();
    let mut open: Vec<(usize, usize)> = vec![];
    let mut roots = vec![];
    for (k, ((p, root), edited, tested)) in of.into_iter().enumerate() {
        roots.push(root.clone());
        let Some(idx) = p.index() else { continue };
        let changed = !edited.is_empty();
        let (hub, req, until) = (hub.clone(), req.clone(), until.clone());
        let c = Arc::new(Checkout { hub, req, p, idx, root, edited, tested, main: k == 0, until });
        let due = |s: &usize| if *s == LEFT { k == 0 } else { changed };
        for lane in 0..=4 {
            let run: Vec<usize> = (0..steps.len()).filter(|s| steps[*s].lane == lane).filter(due).collect();
            if !run.is_empty() {
                open.extend(run.iter().map(|s| (k, *s)));
                lanes.push_back((k, c.clone(), run));
            }
        }
    }
    // Waiting for the checkers takes no other step's turn.
    let (waits, works): (VecDeque<_>, VecDeque<_>) = lanes.into_iter().partition(|(_, _, run)| steps[run[0]].lane == 0);
    let threads = waits.len() + works.len().min(AT_ONCE);
    let lanes: VecDeque<_> = waits.into_iter().chain(works).collect();
    let lanes = Arc::new(Mutex::new(lanes));
    let (tx, rx) = mpsc::channel::<Said>();
    for _ in 0..threads {
        let (lanes, tx, until) = (lanes.clone(), tx.clone(), until.clone());
        std::thread::spawn(move || {
            crate::cancel::scope(until.clone(), || {
                loop {
                    let Some((k, c, run)) = lanes.lock().unwrap().pop_front() else { return };
                    crate::git::memoized(|| {
                        for s in run {
                            if until.over() {
                                return;
                            }
                            let t = Instant::now();
                            let found = (steps[s].run)(&c);
                            // Cut short, it may have found nothing for want of time.
                            if until.over() && found.is_empty() {
                                return;
                            }
                            let _ = tx.send((k, s, found, t.elapsed().as_millis() as u64));
                        }
                    });
                }
            });
        });
    }
    drop(tx);
    let mut said: Vec<Said> = vec![];
    while !open.is_empty() && !until.over() {
        // Short waits: whoever asked may leave meanwhile.
        let wait = until.at.saturating_duration_since(Instant::now()).min(Duration::from_millis(100));
        match rx.recv_timeout(wait) {
            Ok(s) => {
                open.retain(|(k, step)| (*k, *step) != (s.0, s.1));
                said.push(s);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    said.sort_by_key(|(k, s, ..)| (*s == LEFT, *k, *s));
    let mut out = End::default();
    let mut phases: Vec<Option<u64>> = vec![None; steps.len()];
    for (k, s, mut found, ms) in said {
        phases[s] = phases[s].max(Some(ms));
        if s != LEFT && own != Some(roots[k].as_path()) {
            place::name(&mut found, &roots[k]);
        }
        if found.iter().any(|i| i.kind == change::UNFINISHED) {
            out.late.push(steps[s].name);
        }
        out.items.extend(found);
    }
    let spent = began.elapsed().as_millis() as u64;
    let mut unchecked: Vec<String> = vec![];
    for (k, s) in open {
        phases[s] = Some(spent);
        out.late.push(steps[s].name);
        let root = roots[k].display().to_string();
        if CHECKED.contains(&steps[s].name) && !unchecked.contains(&root) {
            unchecked.push(root);
        }
    }
    out.late.sort_unstable();
    out.late.dedup();
    out.phases = steps.iter().zip(phases).filter_map(|(s, ms)| Some((s.name, ms?))).collect();
    if !unchecked.is_empty() {
        out.items.push(Item {
            key: format!("unchecked:{}", unchecked.join("|")),
            kind: "checks",
            text: format!("Your edits in {} weren't checked in full: run `gm check` there", list(&unchecked, 5)),
            reason: "the project's checks took more time than the end of a turn has".into(),
        });
    }
    out
}

/// Tells the work for a request that whoever asked has left, once dropped.
pub struct Leaves(pub Arc<AtomicBool>);

impl Drop for Leaves {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::Hub;
    use crate::sysdetect::now_ms;

    const SLOW: [Step; 4] = [
        Step { name: "rules", lane: 1, run: slow },
        Step { name: "notes", lane: 3, run: |c| said(&c.root) },
        Step { name: "docs", lane: 2, run: |_| vec![] },
        Step { name: "tests", lane: 3, run: |_| vec![] },
    ];

    fn slow(_: &Checkout) -> Vec<Item> {
        // As the real ones do, it asks now and then whether to go on.
        while crate::cancel::check().is_ok() {
            std::thread::sleep(Duration::from_millis(10));
        }
        STOPPED.fetch_add(1, Ordering::SeqCst);
        vec![]
    }
    static STOPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn said(root: &Path) -> Vec<Item> {
        std::thread::sleep(Duration::from_millis(150));
        let text = format!("a note in {}", root.file_name().unwrap().to_string_lossy());
        vec![Item { key: "n".into(), kind: "note", text, reason: String::new() }]
    }

    /// A project per checkout: what matters here is that there are three.
    fn three(hub: &SharedHub, t: &Path) -> Vec<Changed> {
        ["a", "b", "c"]
            .map(|n| {
                let d = t.join(n);
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("x.py"), "x = 1\n").unwrap();
                crate::git::run(&d, &["init", "-q"]).unwrap();
                let p = hub.add_project(d.to_str().unwrap(), None, true).unwrap();
                hub.reindex_project(&p).unwrap();
                let root = d.canonicalize().unwrap();
                let edited = [(root.join("x.py"), now_ms())].into();
                ((p, root), edited, 0)
            })
            .into()
    }

    #[test]
    fn a_turn_ends_in_time_and_says_what_wasnt_checked() {
        let t = std::env::temp_dir().join(format!("gm-turn-{}", uuid::Uuid::new_v4()));
        let hub = Hub::new("t".into(), "tok".into(), None);
        let of = three(&hub, &t);
        let own = of[0].0.1.clone();
        let req = Request { moment: "stop".into(), session: Some("s".into()), ..Default::default() };
        let began = Instant::now();
        let end = within(&hub, &req, began + Duration::from_millis(700), Some(&own), of, &SLOW);
        assert!(began.elapsed() < Duration::from_millis(1500), "{:?}", began.elapsed());
        // The slow step of one checkout costs neither the others nor what the quick steps found.
        let texts: Vec<&str> = end.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts[0], "a note in a", "the agent's own checkout first, not named");
        assert!(texts[1].starts_with("In `") && texts[1].ends_with("a note in b"), "{texts:?}");
        assert!(texts[2].ends_with("a note in c"));
        assert!(texts[3].contains("weren't checked in full"), "{texts:?}");
        assert_eq!(end.late, ["rules"]);
        let took: HashMap<_, _> = end.phases.iter().copied().collect();
        assert!(took["rules"] >= 500 && took["notes"] >= 150 && took["docs"] < 100, "{took:?}");
        // And its work ends, rather than going on for nobody.
        let until = Instant::now() + Duration::from_secs(10);
        while STOPPED.load(Ordering::SeqCst) < 3 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(STOPPED.load(Ordering::SeqCst) >= 3);

        // The agent's client hung up: at once, whatever is left of the time.
        let gone = Leaves(req.gone.clone());
        let of = vec![((hub.projects().remove(0), own.clone()), [(own.join("x.py"), now_ms())].into(), 0)];
        let began = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(gone);
        });
        within(&hub, &req, began + Duration::from_secs(30), None, of, &SLOW);
        assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
        std::fs::remove_dir_all(&t).unwrap();
    }
}
