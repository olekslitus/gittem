//! Whether type checkers, linters or a language server fit into the budget before they start. What
//! each took the last time in its project says what it will need: stopping one that has grown to
//! gigabytes only means that its work is done over.
//!
//! Checkers nobody uses at the moment make room, the longest unused first. A background check
//! waits its turn otherwise, and one someone asked for waits a short time. One that finds no room
//! doesn't run, and says so.
//!
//! Checkers stay loaded between checks only while those of all worktrees in use fit together.
//! Otherwise they would push each other out, and each would start cold minutes later.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::hub::state::Hub;

/// What to expect of a type checker or language server never measured: this part of the budget.
pub const UNKNOWN: u64 = 4;
/// And of a linter.
pub const UNKNOWN_LINTER: u64 = 16;
/// What to remember of one that ended before anyone looked at it: looks come each second.
const QUICK: (Duration, u64) = (Duration::from_secs(3), 256 << 20);
/// A background check doesn't take the place of one that was used just now: two worktrees edited
/// in turns would start theirs over with every edit. It stays for as long as its last run took,
/// within these: what is quickly started again soon makes room.
const RECENT: (Duration, Duration) = (Duration::from_secs(10), Duration::from_secs(60));
/// A background check that found no room for this long is left to whoever asks.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long someone who asked waits for room.
const ASKED_PATIENCE: Duration = Duration::from_secs(30);
/// A worktree checked this lately is in use. A checker stopped and started again within this did
/// its work twice.
const IN_USE: Duration = Duration::from_secs(5 * 60);
/// A server grows for a while after it says it is ready.
const GROWS: Duration = Duration::from_secs(60);

/// What holds memory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Who {
    /// A checker of a worktree, by its label ([`crate::diagnostics::label`]).
    Checks(PathBuf, String),
    /// The language server of a folder in a checkout: (checkout, folder).
    Server(PathBuf, PathBuf),
    /// .NET's compiler server, which all worktrees share.
    Compiler,
}

/// Something that is about to start.
#[derive(Debug, Clone)]
pub struct Need {
    pub who: Who,
    /// Whose size it is remembered as.
    pub like: String,
    /// The part of the budget to expect when it was never measured.
    pub unknown: u64,
    /// It can stay loaded between checks.
    pub stays: bool,
}

/// How much someone wants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Nobody waits for it.
    Background,
    /// Someone waits, and can do without.
    Asked,
    /// It starts, whatever runs.
    Must,
}

/// How checkers that got room are to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Taken {
    /// They may stay loaded for the next check.
    pub keep: bool,
    /// Together they are over the budget.
    pub one_by_one: bool,
}

/// What the checkers and language servers hold, and how often one had to make room.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Checkers {
    pub allowed_mb: u64,
    pub used_mb: u64,
    /// Checkers stopped for memory since the hub started.
    pub stopped: u64,
    /// Of these, started again for the same worktree within 5 minutes.
    pub again: u64,
}

#[derive(Debug)]
struct Claim {
    /// Whose size it is remembered as.
    like: String,
    unknown: u64,
    server: bool,
    running: bool,
    now: u64,
    peak: u64,
    began: Instant,
    used: Instant,
    /// How long its last run took.
    took: Duration,
}

#[derive(Default)]
struct State {
    claims: HashMap<Who, Claim>,
    /// Held by checkers of no claim: those that check a base commit for someone who asked.
    loose: u64,
    /// The most each project's took; read from disk when first needed.
    known: Option<HashMap<String, u64>>,
    /// Checkers that can stay loaded, with their size's name and when each last had work.
    lately: HashMap<Who, (String, Instant)>,
    /// When a checker was stopped for memory.
    gone: HashMap<Who, Instant>,
    stopped: u64,
    again: u64,
}

#[derive(Default)]
pub struct Room {
    state: Mutex<State>,
    freed: Condvar,
}

/// Another holder, as [`decide`] sees it.
#[derive(Debug, Clone)]
struct Held {
    who: Who,
    bytes: u64,
    running: bool,
    idle: Duration,
    /// Not used for long enough to make room for one nobody waits for.
    rests: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Start, once these are stopped.
    Start(Vec<Who>),
    Wait,
}

/// Whether something that needs `need` starts beside `held` and `loose` bytes more.
fn decide(mut held: Vec<Held>, loose: u64, need: u64, budget: u64, want: Want) -> Verdict {
    let mut sum = loose + held.iter().map(|h| h.bytes).sum::<u64>();
    held.retain(|h| h.bytes > 0 && !h.running && (want != Want::Background || h.rests));
    held.sort_by_key(|h| std::cmp::Reverse(h.idle));
    let mut stop = Vec::new();
    for h in held {
        if sum + need <= budget {
            break;
        }
        sum -= h.bytes;
        stop.push(h.who);
    }
    // One that is over the budget by itself runs alone.
    if sum + need <= budget || sum == 0 || want == Want::Must { Verdict::Start(stop) } else { Verdict::Wait }
}

/// What to remember after a run that took `peak`, when `known` was the most before. One that
/// took less counts slowly: the next may have a base to check too.
fn learn(known: Option<u64>, peak: u64, complete: bool) -> Option<u64> {
    match known {
        _ if peak == 0 => known,
        Some(k) if peak < k => Some(if complete { k - (k - peak) / 4 } else { k }),
        _ => Some(peak),
    }
}

fn read() -> HashMap<String, u64> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn file() -> PathBuf {
    crate::sysdetect::gittem_dir().join("run").join("checker-memory.json")
}

impl State {
    fn known(&mut self) -> &mut HashMap<String, u64> {
        self.known.get_or_insert_with(read)
    }

    fn remember(&mut self, like: &str, peak: u64, complete: bool) {
        let known = self.known();
        let old = known.get(like).copied();
        let Some(new) = learn(old, peak, complete) else { return };
        known.insert(like.to_string(), new);
        // Written only when it says something else, and only this: another hub may write there too.
        if old.is_none_or(|o| o.abs_diff(new) > o / 20) {
            static WRITES: Mutex<()> = Mutex::new(());
            let _one = WRITES.lock().unwrap();
            let mut all = read();
            all.insert(like.to_string(), new);
            if let Ok(text) = serde_json::to_string(&all) {
                crate::files::save(&file(), text);
            }
        }
    }
}

impl State {
    fn size(&mut self, like: &str, unknown: u64, budget: u64) -> u64 {
        self.known().get(like).copied().unwrap_or(budget / unknown)
    }

    /// How checkers with these needs are to run, and the most they hold at a time.
    fn plan(&mut self, needs: &[Need], budget: u64) -> (Taken, u64) {
        let sizes: Vec<u64> = needs.iter().map(|n| self.size(&n.like, n.unknown, budget)).collect();
        let total: u64 = sizes.iter().sum();
        // Measured first, then kept: until then nobody knows whether they fit.
        let measured = needs.iter().filter(|n| n.stays).all(|n| self.known().contains_key(&n.like));
        self.lately.retain(|_, (_, at)| at.elapsed() < IN_USE);
        for n in needs.iter().filter(|n| n.stays) {
            self.lately.insert(n.who.clone(), (n.like.clone(), Instant::now()));
        }
        let known = &*self.known.get_or_insert_with(read);
        let in_use: u64 = self.lately.values().map(|(like, _)| known.get(like).copied().unwrap_or(0)).sum();
        let servers: u64 = self.claims.values().filter(|c| c.server).map(|c| c.now).sum();
        let one_by_one = needs.len() > 1 && total > budget;
        let keep = measured && total <= budget / 2 && in_use + servers <= budget;
        let most = if one_by_one { sizes.into_iter().max().unwrap_or(0) } else { total };
        (Taken { keep, one_by_one }, most)
    }

    fn stopped(&mut self, who: &Who) {
        if matches!(who, Who::Checks(..)) {
            self.stopped += 1;
            self.gone.insert(who.clone(), Instant::now());
        }
    }
}

impl Room {
    /// Takes room for these, which run together. Why they don't start, when there was none.
    /// `over`: no longer worth waiting.
    pub fn take(&self, hub: &Hub, needs: &[Need], want: Want, over: &dyn Fn() -> bool) -> Result<Taken, String> {
        self.take_of(super::budget(crate::hub::memory::machine()), needs, want, over, &|w| match w {
            Who::Checks(wt, label) => hub.diag.stop_checker(wt, label),
            Who::Server(root, unit) => {
                hub.lsp.stop_unit(root, unit);
                true
            }
            Who::Compiler => crate::compiler_server::stop_unused(),
        })
    }

    /// `stop` says whether there was something to stop.
    fn take_of(
        &self,
        budget: u64,
        needs: &[Need],
        want: Want,
        over: &dyn Fn() -> bool,
        stop: &dyn Fn(&Who) -> bool,
    ) -> Result<Taken, String> {
        let since = Instant::now();
        let patience = if want == Want::Asked { ASKED_PATIENCE } else { PATIENCE };
        let mine = |w: &Who| needs.iter().any(|n| n.who == *w);
        let mut st = self.state.lock().unwrap();
        loop {
            let (taken, need) = st.plan(needs, budget);
            let known = st.known.as_ref().unwrap();
            let expect = |c: &Claim| {
                let grows = c.running || (c.server && c.began.elapsed() < GROWS);
                if grows { c.now.max(known.get(&c.like).copied().unwrap_or(budget / c.unknown)) } else { c.now }
            };
            // The first of a project says what the rest will take.
            let first = needs.iter().any(|n| {
                !known.contains_key(&n.like) && st.claims.iter().any(|(w, c)| !mine(w) && c.running && c.like == n.like)
            });
            let others = st.claims.iter().filter(|(w, _)| !mine(w)).map(|(w, c)| Held {
                who: w.clone(),
                bytes: expect(c),
                running: c.running,
                idle: c.used.elapsed(),
                rests: c.used.elapsed() >= c.took.clamp(RECENT.0, RECENT.1),
            });
            let verdict = if first && want == Want::Background {
                Verdict::Wait
            } else {
                decide(others.collect(), st.loose, need, budget, want)
            };
            match verdict {
                Verdict::Start(gone) => {
                    for w in &gone {
                        st.claims.remove(w);
                    }
                    let now = Instant::now();
                    for n in needs {
                        if st.gone.remove(&n.who).is_some_and(|t| t.elapsed() < IN_USE) {
                            st.again += 1;
                        }
                        let c = st.claims.entry(n.who.clone()).or_insert_with(|| Claim {
                            like: n.like.clone(),
                            unknown: n.unknown,
                            server: matches!(n.who, Who::Server(..)),
                            running: true,
                            now: 0,
                            peak: 0,
                            began: now,
                            used: now,
                            took: Duration::ZERO,
                        });
                        (c.running, c.peak, c.began, c.used) = (true, 0, now, now);
                    }
                    drop(st);
                    for w in &gone {
                        tracing::debug!("helpers: {w:?} makes room for {:?}", needs.first().map(|n| &n.who));
                        if stop(w) {
                            self.stopped(w);
                        }
                    }
                    return Ok(taken);
                }
                Verdict::Wait if over() => return Ok(taken),
                Verdict::Wait if since.elapsed() >= patience => {
                    return Err(if want == Want::Asked {
                        let gb = budget as f64 / (1u64 << 30) as f64;
                        format!(
                            "not checked: no memory free. Other checks use the {gb:.1} GB gittem gives checkers; ask again in a minute"
                        )
                    } else {
                        "not checked in the background: other checkers take the memory gittem gives them".into()
                    });
                }
                Verdict::Wait => st = self.freed.wait_timeout(st, Duration::from_millis(500)).unwrap().0,
            }
        }
    }

    /// One was stopped for memory.
    pub fn stopped(&self, who: &Who) {
        self.state.lock().unwrap().stopped(who);
    }

    /// It is done. `complete`: it did all its work. `stays`: it is still loaded, and may make room
    /// for others.
    pub fn done(&self, who: &Who, complete: bool, stays: bool) {
        let mut st = self.state.lock().unwrap();
        let Some(c) = st.claims.get_mut(who) else { return };
        (c.running, c.used, c.took) = (false, Instant::now(), c.began.elapsed());
        let (server, took) = (c.server, c.took);
        let (like, mut peak) = (c.like.clone(), c.peak);
        let known = st.known().get(&like).copied();
        if !stays {
            st.claims.get_mut(who).unwrap().now = 0;
        } else if peak == 0 {
            // Over before the first look: what stays of it isn't known yet.
            st.claims.get_mut(who).unwrap().now = known.unwrap_or(0);
        }
        if complete && !server && !stays && peak == 0 && known.is_none() && took < QUICK.0 {
            peak = QUICK.1;
        }
        // One that was stopped hadn't grown to its size: for a project nobody knows, that says nothing.
        if complete || server || known.is_some() {
            st.remember(&like, peak, complete);
        }
        drop(st);
        self.freed.notify_all();
    }

    /// As if something of this name had been measured.
    #[cfg(test)]
    pub fn knows(&self, like: &str, bytes: u64) {
        self.state.lock().unwrap().known().insert(like.into(), bytes);
    }

    pub fn view(&self) -> Checkers {
        let st = self.state.lock().unwrap();
        let used = st.loose + st.claims.values().map(|c| c.now).sum::<u64>();
        Checkers {
            allowed_mb: super::budget(crate::hub::memory::machine()) >> 20,
            used_mb: used >> 20,
            stopped: st.stopped,
            again: st.again,
        }
    }

    /// Someone uses it.
    pub fn used(&self, who: &Who) {
        if let Some(c) = self.state.lock().unwrap().claims.get_mut(who) {
            c.used = Instant::now();
        }
    }

    /// Whose check it is that runs in `dir` and is called `label`. One in no worktree checks the
    /// base of one, in its place.
    pub fn at(&self, dir: &Path, label: &str) -> Option<Who> {
        let st = self.state.lock().unwrap();
        let of = |w: &&Who| matches!(w, Who::Checks(wt, l) if l == label && dir.starts_with(wt));
        let runs =
            |(w, c): (&Who, &Claim)| (c.running && matches!(w, Who::Checks(_, l) if l == label)).then(|| w.clone());
        let inside = |w: &Who| matches!(w, Who::Checks(wt, _) if dir.starts_with(wt));
        let found = st.claims.keys().find(of).cloned();
        found.or_else(|| if st.claims.keys().any(inside) { None } else { st.claims.iter().find_map(runs) })
    }

    /// What each holds now.
    pub fn measured(&self, sizes: &HashMap<Who, u64>, loose: u64) {
        let mut st = self.state.lock().unwrap();
        // One that no check claims any more still holds its memory.
        let unclaimed = sizes.iter().filter(|(w, _)| !st.claims.contains_key(w)).map(|(_, b)| b).sum::<u64>();
        st.loose = loose + unclaimed;
        // Most checks are over between two looks: what stays of them says what they take.
        let mut grown = Vec::new();
        for (w, c) in &mut st.claims {
            c.now = sizes.get(w).copied().unwrap_or(0);
            c.peak = c.peak.max(c.now);
            grown.push((c.like.clone(), c.peak, c.server || !c.running));
        }
        for (like, peak, settled) in grown {
            // The first run of a project counts when it is over: until then it still grows.
            if settled || st.known().contains_key(&like) {
                st.remember(&like, peak, false);
            }
        }
        st.claims.retain(|_, c| c.running || c.now > 0 || c.began.elapsed() < GROWS);
        drop(st);
        self.freed.notify_all();
    }

    /// Something runs whose size isn't known yet.
    pub fn learns(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        let State { claims, known: Some(known), .. } = &mut *st else { return false };
        claims.values().any(|c| c.running && !known.contains_key(&c.like))
    }

    pub fn is_empty(&self) -> bool {
        self.state.lock().unwrap().claims.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn who(n: &str) -> Who {
        Who::Checks(n.into(), "tsc ".into())
    }

    fn held(n: &str, gb: u64, running: bool, idle: u64) -> Held {
        Held { who: who(n), bytes: gb * GB, running, idle: Duration::from_secs(idle), rests: idle >= 30 }
    }

    #[test]
    fn the_longest_unused_make_room_and_running_ones_dont() {
        let two = || vec![held("a", 4, false, 40), held("b", 3, false, 90)];
        assert_eq!(decide(two(), 0, GB, 8 * GB, Want::Background), Verdict::Start(vec![]), "it fits");
        assert_eq!(decide(two(), 0, 4 * GB, 8 * GB, Want::Background), Verdict::Start(vec![who("b")]));
        assert_eq!(decide(two(), 0, 7 * GB, 8 * GB, Want::Background), Verdict::Start(vec![who("b"), who("a")]));
        assert_eq!(decide(vec![held("a", 4, true, 90)], 0, 5 * GB, 8 * GB, Want::Background), Verdict::Wait);
        assert_eq!(decide(vec![], 4 * GB, 5 * GB, 8 * GB, Want::Background), Verdict::Wait);
        // Used a moment ago: whoever nobody waits for doesn't push it out.
        assert_eq!(decide(vec![held("a", 4, false, 5)], 0, 5 * GB, 8 * GB, Want::Background), Verdict::Wait);
        let asked = |held| decide(held, 0, 5 * GB, 8 * GB, Want::Asked);
        assert_eq!(asked(vec![held("a", 4, false, 5)]), Verdict::Start(vec![who("a")]));
        // Someone waits: not for longer than one that runs, but beside it is no room either.
        assert_eq!(asked(vec![held("a", 4, true, 5)]), Verdict::Wait);
        assert_eq!(decide(vec![held("a", 4, true, 5)], 0, 5 * GB, 8 * GB, Want::Must), Verdict::Start(vec![]));
        // More than the budget by itself: alone.
        assert_eq!(decide(vec![], 0, 20 * GB, 8 * GB, Want::Background), Verdict::Start(vec![]));
        assert_eq!(decide(vec![held("a", 1, true, 90)], 0, 20 * GB, 8 * GB, Want::Background), Verdict::Wait);
    }

    #[test]
    fn remembers_the_most_and_forgets_slowly() {
        assert_eq!(learn(None, 0, true), None, "ended before it was measured");
        assert_eq!(learn(Some(4), 0, true), Some(4));
        assert_eq!(learn(Some(4), 6, false), Some(6));
        assert_eq!(learn(Some(8), 4, true), Some(7));
        assert_eq!(learn(Some(8), 4, false), Some(8), "it was stopped before it had grown");
    }

    fn need(wt: &str, label: &str, like: &str) -> Need {
        let who = Who::Checks(wt.into(), label.into());
        Need { who, like: format!("{like} {label}"), unknown: UNKNOWN, stays: label.starts_with("tsc") }
    }

    #[test]
    fn the_second_worktree_waits_for_the_first_by_what_the_project_took() {
        let room = Room::default();
        let like = format!("checks {}", uuid::Uuid::new_v4());
        let of = |wt: &str| [need(wt, "tsc ", &like)];
        let (a, b, c) = (of("/a"), of("/b"), of("/c"));
        let none = |_: &Who| -> bool { panic!("nothing is to stop") };
        let never = || false;
        let take = |n: &[Need], over: &dyn Fn() -> bool| room.take_of(8 * GB, n, Want::Background, over, &none);
        let claimed = |n: &[Need]| room.state.lock().unwrap().claims.contains_key(&n[0].who);
        assert!(!take(&a, &never).unwrap().keep, "measured before it may stay");
        // Nobody knows yet what one takes: the first is measured before a second begins.
        assert!(room.learns());
        take(&b, &|| true).unwrap();
        assert!(!claimed(&b));
        // Nor does its size a moment after it began say so.
        room.measured(&HashMap::from([(a[0].who.clone(), GB / 100)]), 0);
        assert!(room.learns());
        take(&b, &|| true).unwrap();
        assert!(!claimed(&b));
        room.measured(&HashMap::from([(a[0].who.clone(), 5 * GB)]), 0);
        room.done(&a[0].who, true, true);
        assert!(!room.learns());
        // Another worktree of the project is expected to take as much, and `a` was used just now.
        let t = Instant::now();
        take(&b, &|| t.elapsed() > Duration::from_millis(100)).unwrap();
        assert!(!claimed(&b), "it gave up: nothing is held for it");
        std::thread::scope(|s| {
            let waits = s.spawn(|| room.take_of(8 * GB, &b, Want::Background, &never, &none));
            std::thread::sleep(Duration::from_millis(100));
            assert!(!waits.is_finished());
            room.state.lock().unwrap().claims.get_mut(&a[0].who).unwrap().began -= GROWS;
            room.measured(&HashMap::new(), 0);
            assert!(waits.join().unwrap().is_ok(), "the first ended");
        });
        // `b` has only begun, and counts as what it will take: someone who asks waits as well.
        take(&c, &|| true).unwrap();
        room.take_of(8 * GB, &c, Want::Asked, &|| true, &none).unwrap();
        assert!(!claimed(&c));
        room.take_of(8 * GB, &c, Want::Must, &never, &none).unwrap();
        assert!(claimed(&c));
        assert_eq!(room.at(Path::new("/b/src"), "tsc "), Some(b[0].who.clone()));
        assert_eq!(room.at(Path::new("/b/src"), "ruff "), None);
        assert!(room.at(Path::new("/snapshot"), "tsc ").is_some(), "the base, in place of one that runs");
        // A hub started later knows it too.
        assert_eq!(State::default().known().get(&a[0].like), Some(&(5 * GB)));
    }

    /// Runs a check that holds these sizes at its most, as `run_loop` does.
    fn check(room: &Room, needs: &[Need], gb: &[u64], want: Want, stops: &Mutex<Vec<Who>>) -> Taken {
        let stop = |w: &Who| {
            stops.lock().unwrap().push(w.clone());
            true
        };
        let taken = room.take_of(8 * GB, needs, want, &|| false, &stop).unwrap();
        let sizes = needs.iter().zip(gb).map(|(n, gb)| (n.who.clone(), gb * GB)).collect();
        room.measured(&sizes, 0);
        for n in needs {
            room.done(&n.who, true, taken.keep && n.stays);
        }
        taken
    }

    #[test]
    fn only_what_fits_beside_the_other_worktrees_stays_loaded() {
        let stops = Mutex::new(vec![]);
        let run = |gb: &[u64], labels: &[&str], n: usize| -> (Vec<Taken>, Room) {
            let (room, like) = (Room::default(), format!("checks {}", uuid::Uuid::new_v4()));
            let all = |wt: usize| -> Vec<Need> { labels.iter().map(|l| need(&format!("/{wt}"), l, &like)).collect() };
            check(&room, &all(0), gb, Want::Background, &stops);
            for i in 0..n {
                check(&room, &all(i), gb, Want::Background, &stops);
            }
            ((0..n).map(|i| check(&room, &all(i), gb, Want::Background, &stops)).collect(), room)
        };
        let (few, _) = run(&[2], &["tsc "], 4);
        assert!(few.iter().all(|t| t.keep), "four of 2 GB in 8 GB: {few:?}");
        // More than half the budget: each check starts them, and none is stopped for another.
        let (big, room) = run(&[3, 2], &["tsc ", "dotnet-build "], 4);
        assert!(big.iter().all(|t| !t.keep && !t.one_by_one), "{big:?}");
        assert!(stops.lock().unwrap().is_empty());
        assert_eq!((room.view().stopped, room.view().again), (0, 0));
        // Over the budget together: one after the other, which needs room for the larger only.
        let (over, _) = run(&[6, 5], &["tsc ", "dotnet-build "], 1);
        assert_eq!(over, [Taken { keep: false, one_by_one: true }]);
    }

    #[test]
    fn a_checker_is_counted_when_it_does_its_work_twice() {
        let (room, like) = (Room::default(), format!("checks {}", uuid::Uuid::new_v4()));
        let stops = Mutex::new(vec![]);
        let [a, b] = ["/a", "/b"].map(|wt| [need(wt, "tsc ", &like)]);
        check(&room, &a, &[4], Want::Asked, &stops);
        assert!(check(&room, &a, &[4], Want::Asked, &stops).keep);
        room.measured(&HashMap::from([(a[0].who.clone(), 6 * GB)]), 0);
        // It has grown, and the other worktree's needs its place.
        check(&room, &b, &[4], Want::Asked, &stops);
        assert_eq!(*stops.lock().unwrap(), [a[0].who.clone()]);
        assert_eq!((room.view().stopped, room.view().again), (1, 0));
        check(&room, &a, &[4], Want::Asked, &stops);
        assert_eq!((room.view().stopped, room.view().again), (1, 1));
    }

    #[test]
    fn a_change_that_calls_for_no_checker_needs_no_room() {
        let take = |want| Room::default().take_of(8 * GB, &[], want, &|| false, &|_| false);
        assert!(take(Want::Background).is_ok() && take(Want::Asked).is_ok());
    }

    #[test]
    fn one_that_is_over_at_once_is_known_too() {
        let (room, like) = (Room::default(), format!("checks {}", uuid::Uuid::new_v4()));
        let a = [need("/a", "tsc ", &like)];
        let take = || room.take_of(8 * GB, &a, Want::Background, &|| false, &|_| false).unwrap();
        assert!(!take().keep);
        room.done(&a[0].who, true, false);
        assert!(take().keep, "a small project's checker stays loaded from its second check on");
    }
}
