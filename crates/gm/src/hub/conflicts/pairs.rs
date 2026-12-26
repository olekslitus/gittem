//! Which pieces of work collide, two by two.
//!
//! Work that started from the target is compared by what each changed since. Two branches that
//! share commits of their own (one stacked on the other, or both on a third) are compared from
//! where they part: from the target, everything they share would look like a collision, and what
//! the upper one built on the lower one would too. They conflict where both views say so: work that
//! merged the target since they parted has the target's changes in the one, and not in the other.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::{Diff, FileOverlap, Overlap, Work, diff_checkout, diff_into, generated, merge};
use crate::gitstate;
use crate::text::hash;

/// The pairs every reader gets: the worst ones overall, and the worst of each piece of work, so
/// that no work's own conflicts are missing because others have more.
const WORST: usize = 200;
const WORST_OF_EACH: usize = 40;
/// A branch with more commits of its own than this isn't followed to where others part from it.
const MAX_OWN: usize = 3000;

/// One piece of work, as the pairs need it.
pub(super) struct Side<'a> {
    pub work: &'a Work,
    pub dir: &'a Path,
    /// The commit of a pull request without a checkout; None: the checkout as it is.
    pub commit: Option<&'a str>,
    /// Changes when the work does.
    pub sig: &'a str,
    /// What it changed since it left its target, with the target's current line numbers.
    pub diff: &'a Diff,
}

/// What a side changed since a commit it shares with others, by (work, its signature, commit).
type Parts = HashMap<(String, String, String), Arc<Diff>>;
static PARTS: Mutex<Option<HashMap<String, Parts>>> = Mutex::new(None);

/// The side's own commits, newest first.
fn own_commits(s: &Side) -> Vec<String> {
    let Some(from) = s.diff.merge_base.as_deref() else { return vec![] };
    let Some(head) = s.commit.map(String::from).or_else(|| gitstate::head(s.dir)) else { return vec![] };
    let (range, most) = (format!("{from}..{head}"), format!("-n{MAX_OWN}"));
    gitstate::fixed(s.dir, &["rev-list", "--topo-order", &most, &range])
        .map(|t| t.lines().map(String::from).collect())
        .unwrap_or_default()
}

fn since(s: &Side, from: &str) -> Diff {
    let bare = Diff { lines_only: true, ..Diff::default() };
    let mut d = match s.commit {
        Some(c) if c == from => bare,
        Some(c) => diff_into(bare, s.dir, from, Some(c), &[]),
        None => diff_checkout(bare, s.dir, from),
    };
    // Files not in git yet, as the diff against the target has them.
    for (f, h) in &s.diff.added {
        if *h == super::untracked(&s.work.id, f) {
            d.files.entry(f.clone()).or_default();
            d.added.insert(f.clone(), *h);
        }
    }
    d
}

/// Every pair of `sides` that changes a file in common, the likeliest conflicts first.
pub(super) fn find(
    project: &str,
    sides: &[Side],
    in_flight: &BTreeMap<String, Vec<String>>,
    outputs: &generated::Outputs,
    attributes: &merge::Attributes,
) -> (Vec<Overlap>, Related) {
    let own: Vec<Vec<String>> = sides.iter().map(own_commits).collect();
    let sets: Vec<HashSet<&str>> = own.iter().map(|c| c.iter().map(String::as_str).collect()).collect();
    // The newest commit of its own that one has in common with the other.
    let parting = |i: usize, j: usize| own[i].iter().find(|c| sets[j].contains(c.as_str()));
    let mut parted: BTreeMap<(usize, usize), &str> = BTreeMap::new();
    for i in 0..sides.len() {
        for j in i + 1..sides.len() {
            if sides[i].diff.target == sides[j].diff.target
                && let Some(c) = parting(i, j)
            {
                parted.insert((i, j), c);
            }
        }
    }
    let parts = parts(project, sides, &parted);

    let at: HashMap<&str, usize> = sides.iter().enumerate().map(|(i, s)| (s.work.id.as_str(), i)).collect();
    let mut pairs: BTreeMap<(usize, usize), Vec<FileOverlap>> = BTreeMap::new();
    let mut met: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (path, ids) in in_flight.iter().filter(|(p, ids)| ids.len() > 1 && !outputs.settles(p)) {
        let who: Vec<usize> = ids.iter().map(|id| at[id.as_str()]).filter(|i| !sides[*i].diff.mass).collect();
        for (n, &x) in who.iter().enumerate() {
            for &y in &who[n + 1..] {
                let (i, j) = (x.min(y), x.max(y));
                let (a, b) = (&sides[i], &sides[j]);
                // Work aimed at different branches (a hotfix on main, a feature on develop) meets later, if ever.
                if a.diff.target != b.diff.target || parted.contains_key(&(i, j)) {
                    continue;
                }
                met.insert((i, j));
                // None: the same change on both (cherry-picked).
                let Some(m) = merge::meet(a.diff, b.diff, path, attributes) else { continue };
                let mut fo = FileOverlap { path: path.clone(), kind: m.kind, ranges: m.ranges };
                if fo.kind != "file" && (a.work.base_conflicts.contains(path) || b.work.base_conflicts.contains(path)) {
                    fo.kind = "rebase";
                }
                pairs.entry((i, j)).or_default().push(fo);
            }
        }
    }
    for (&(i, j), &from) in &parted {
        let (Some(a), Some(b)) = (parts.get(&(i, from)), parts.get(&(j, from))) else { continue };
        if a.mass || b.mass {
            continue;
        }
        let (few, many) = if a.files.len() <= b.files.len() { (a, b) } else { (b, a) };
        let (x, y) = (&sides[i], &sides[j]);
        for path in few.files.keys().filter(|p| many.files.contains_key(*p) && !outputs.settles(p)) {
            // Both may have merged the target since they parted: what it changed is neither's own.
            if !x.diff.files.contains_key(path) || !y.diff.files.contains_key(path) {
                continue;
            }
            let Some(m) = merge::meet(a, b, path, attributes) else { continue };
            let Some(whole) = merge::meet(x.diff, y.diff, path, attributes) else { continue };
            let kind = match (m.kind, whole.kind) {
                ("file", _) | (_, "file") => "file",
                _ if x.work.base_conflicts.contains(path) || y.work.base_conflicts.contains(path) => "rebase",
                (k, _) => k,
            };
            let ranges = if kind == "file" { vec![] } else { whole.ranges };
            pairs.entry((i, j)).or_default().push(FileOverlap { path: path.clone(), kind, ranges });
        }
    }

    let mut related = Related::new();
    let mut relate = |i: usize, j: usize, how| {
        let (a, b) = (&sides[i].work.id, &sides[j].work.id);
        related.entry(a.clone()).or_default().insert(b.clone(), how);
        related.entry(b.clone()).or_default().insert(a.clone(), how);
    };
    parted.keys().for_each(|&(i, j)| relate(i, j, "stacked"));
    let hunks: Vec<HashSet<u64>> = sides.iter().map(|s| hunks(s.diff)).collect();
    let copies: HashSet<(usize, usize)> = met.into_iter().filter(|&(i, j)| is_copy(&hunks[i], &hunks[j])).collect();
    copies.iter().for_each(|&(i, j)| relate(i, j, "copy"));
    let mut overlaps: Vec<Overlap> = pairs
        .into_iter()
        .map(|((i, j), mut files)| {
            files.sort_by_key(|f| (matches!(f.kind, "file" | "rebase"), f.path.clone()));
            let conflict = files.iter().any(FileOverlap::conflicts) && !copies.contains(&(i, j));
            let risk = if conflict { "high" } else { "low" };
            Overlap { a: sides[i].work.id.clone(), b: sides[j].work.id.clone(), risk, files }
        })
        .collect();
    overlaps.sort_by_key(|o| {
        (
            o.risk != "high",
            std::cmp::Reverse(o.files.iter().filter(|f| f.conflicts()).count()),
            std::cmp::Reverse(o.files.len()),
        )
    });
    (overlaps, related)
}

/// Per piece of work, the other work that is partly the same work, and how. `stacked`: they share
/// commits of their own. `copy`: most of what the smaller one changes is in the other too, in
/// commits of its own (rebased, cherry-picked, begun again on a new branch): one of the two is
/// merged, so where they differ is no conflict to settle.
pub type Related = BTreeMap<String, BTreeMap<String, &'static str>>;

/// What a side changes, as hashes of its hunks with their file.
fn hunks(d: &Diff) -> HashSet<u64> {
    let of = |(f, h): (&String, u64)| hash(&format!("{f}:{h}"));
    let changed = d.files.iter().flat_map(|(f, rs)| rs.iter().map(move |r| (f, r.2)));
    changed.chain(d.added.iter().map(|(f, h)| (f, *h))).map(of).collect()
}

/// A single hunk in common is a fix both picked; more, and most of the smaller side, isn't chance.
fn is_copy(a: &HashSet<u64>, b: &HashSet<u64>) -> bool {
    let both = a.intersection(b).count();
    both >= 3 && both * 2 > a.len().min(b.len())
}

/// Leaves out of a side's diff the files whose every change its target has by now, line for line:
/// the branch, or a part of it, was merged as one squashed commit, which git can't tell.
pub(super) fn leave_out_landed(d: &mut Diff, target: &Diff) {
    let landed = |f: &String| {
        if let Some(h) = d.added.get(f) {
            return target.added.get(f) == Some(h);
        }
        let same = d.ids.get(f).is_some_and(|i| target.ids.get(f) == Some(i));
        let theirs = target.files.get(f).map_or(&[][..], |r| &r[..]);
        let ours = &d.files[f];
        same || (!ours.is_empty() && ours.iter().all(|r| theirs.contains(r)))
    };
    let gone: Vec<String> = d.files.keys().filter(|f| landed(f)).cloned().collect();
    for f in &gone {
        d.files.remove(f);
        d.added.remove(f);
        d.deleted.remove(f);
    }
    if !gone.is_empty() && d.files.is_empty() {
        d.names = Arc::default();
        d.migrations = Default::default();
    }
}

/// The diffs from where pairs part, a few at a time; those of the last report are kept.
fn parts<'a>(
    project: &str,
    sides: &[Side],
    parted: &BTreeMap<(usize, usize), &'a str>,
) -> HashMap<(usize, &'a str), Arc<Diff>> {
    let mut wanted: Vec<(usize, &str)> = parted.iter().flat_map(|(&(i, j), &c)| [(i, c), (j, c)]).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let key = |(i, c): (usize, &str)| (sides[i].work.id.clone(), sides[i].sig.to_string(), c.to_string());
    let known = PARTS.lock().unwrap().get_or_insert_default().remove(project).unwrap_or_default();
    let (next, out) = (Mutex::new(wanted.iter()), Mutex::new(HashMap::new()));
    std::thread::scope(|sc| {
        for _ in 0..3 {
            sc.spawn(|| {
                loop {
                    let Some(&(i, c)) = next.lock().unwrap().next() else { break };
                    let d = known.get(&key((i, c))).cloned().unwrap_or_else(|| Arc::new(since(&sides[i], c)));
                    out.lock().unwrap().insert((i, c), d);
                }
            });
        }
    });
    let out = out.into_inner().unwrap();
    let keep = out.iter().map(|(&w, d)| (key(w), d.clone())).collect();
    PARTS.lock().unwrap().get_or_insert_default().insert(project.to_string(), keep);
    out
}

/// Counts of each piece of work, over all pairs: (likely conflicts, the same files only).
pub(super) fn count(overlaps: &[Overlap]) -> HashMap<&str, (usize, usize)> {
    let mut of: HashMap<&str, (usize, usize)> = HashMap::new();
    for o in overlaps {
        for id in [&o.a, &o.b] {
            let n = of.entry(id).or_default();
            if o.risk == "high" { n.0 += 1 } else { n.1 += 1 }
        }
    }
    of
}

/// `overlaps`, sorted worst first, without the ones nobody would get to.
pub(super) fn keep_worst(overlaps: Vec<Overlap>) -> Vec<Overlap> {
    let mut of: HashMap<String, usize> = HashMap::new();
    let mut keep = |(n, o): &(usize, Overlap)| {
        let few = [&o.a, &o.b].map(|id| {
            let k = of.entry(id.clone()).or_default();
            *k += 1;
            *k <= WORST_OF_EACH
        });
        *n < WORST || few[0] || few[1]
    };
    overlaps.into_iter().enumerate().filter(|x| keep(x)).map(|(_, o)| o).collect()
}

/// How one piece of work changes a file.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Change {
    pub id: String,
    pub added: u32,
    pub removed: u32,
    /// The first ranges it changes, numbered as the commit it started from.
    pub lines: Vec<[u32; 2]>,
    /// Equal for work that leaves the file in the same state: one change, on stacked branches.
    #[serde(skip)]
    pub version: u64,
}

/// What each of `ids` changes in `path`, from the last report's diffs.
pub fn changes_to(project: &str, path: &str, ids: &[String]) -> Vec<Change> {
    let cache = super::CACHE.lock().unwrap();
    let Some(diffs) = cache.as_ref().and_then(|c| c.get(project)) else { return vec![] };
    ids.iter()
        .filter_map(|id| {
            let (_, d) = diffs.get(id)?;
            let ranges = d.files.get(path)?;
            let hunks = d.moves.get(path).map_or(&[][..], |m| &m[..]);
            let version = d.added.get(path).or_else(|| d.ids.get(path)).copied();
            Some(Change {
                id: id.clone(),
                added: hunks.iter().map(|h| h.3).sum(),
                removed: hunks.iter().map(|h| h.1).sum(),
                lines: ranges.iter().take(5).map(|r| [r.0, r.1]).collect(),
                version: version.unwrap_or_else(|| hash(&format!("{id}:{path}"))),
            })
        })
        .collect()
}
