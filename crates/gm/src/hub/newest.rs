//! Which commit a question about code is answered from. A project's index is of its checkout, and
//! where all work happens in worktrees nobody updates that one: it can be hundreds of commits
//! behind. Someone asking from a worktree (`at=latest`) then gets an index of the default branch
//! as last fetched, and any question can name a commit (`at=<commit>`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::projects::Project;
use crate::git;
use crate::index::CodeIndex;

/// `at` for the newer of the project's checkout and its default branch.
pub const LATEST: &str = "latest";
/// Commits an index may be behind the default branch before another is built.
const FAR: usize = 20;
/// Indexes of commits kept per project, and how long after their last use.
const KEPT: usize = 2;
const UNUSED: Duration = Duration::from_secs(600);

/// An index of a commit, and when it was last used.
type Kept = (Arc<CodeIndex>, Instant);
/// One project's. Held while one is built, so two questions don't build the same.
type Indexes = Arc<Mutex<Vec<Kept>>>;
static INDEXES: Mutex<Option<HashMap<String, Indexes>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Commits on `to` that aren't on `from`.
fn ahead(root: &Path, from: &str, to: &str) -> Option<usize> {
    git::read_trimmed(root, &["rev-list", "--count", &format!("{from}..{to}")])?.parse().ok()
}

fn commit(root: &Path, rev: &str) -> Option<String> {
    let rev = format!("{rev}^{{commit}}");
    git::read_trimmed(root, &["rev-parse", "--verify", "-q", "--end-of-options", &rev]).filter(|s| !s.is_empty())
}

/// The default branch's commit, when the project's checkout is far behind it and has nothing of
/// its own: what someone changed there is in no commit.
fn newer(root: &Path, idx: &CodeIndex) -> Option<(String, String)> {
    let here = idx.commit.as_deref()?;
    let branch = crate::branches::default_ref(root)?.name;
    let tip = commit(root, &branch)?;
    let far = tip != here && ahead(root, here, &tip)? >= FAR && ahead(root, &tip, here)? == 0;
    let status = crate::gitstate::status(root)?;
    let unused = crate::gitstate::entries(&status).iter().all(|e| e.untracked());
    (far && unused).then_some((tip, branch))
}

/// The index to answer from. Blocking: it may ask git, and build an index of a commit first.
pub fn index_at(p: &Project, idx: Arc<CodeIndex>, at: &str) -> Result<Arc<CodeIndex>, String> {
    let latest = at == LATEST;
    let (sha, branch) = match at {
        "" => return Ok(idx),
        LATEST => match newer(&p.path, &idx) {
            Some((tip, branch)) => (tip, Some(branch)),
            None => return Ok(idx),
        },
        rev => commit(&p.path, rev).ok_or_else(|| format!("no commit `{rev}` in {}", p.name)).map(|sha| (sha, None))?,
    };
    let of = lock(&INDEXES).get_or_insert_default().entry(p.id.clone()).or_default().clone();
    let mut kept = lock(&of);
    // One a little older than the default branch still answers for it.
    let near = |i: &CodeIndex| {
        i.commit.as_deref().is_some_and(|c| c == sha || latest && ahead(&p.path, c, &sha).is_some_and(|n| n < FAR))
    };
    if let Some(k) = kept.iter_mut().find(|k| near(&k.0)) {
        k.1 = Instant::now();
        return Ok(k.0.clone());
    }
    // The oldest goes first: it isn't in memory while this one is built.
    kept.sort_by_key(|k| std::cmp::Reverse(k.1));
    kept.truncate(KEPT - 1);
    let mut new = CodeIndex::build_at(&p.path, &sha).map_err(|e| e.to_string())?;
    new.branch = branch;
    let new = Arc::new(new);
    tracing::info!("{}: indexed commit {} in {} ms", p.id, &sha[..10], new.duration_ms);
    kept.push((new.clone(), Instant::now()));
    Ok(new)
}

/// Drops the indexes of commits nobody asked about lately. Whether there were any.
pub fn drop_unused() -> bool {
    let mut all = lock(&INDEXES);
    let mut dropped = false;
    for of in all.get_or_insert_default().values() {
        // One that is being built is in use.
        if let Ok(mut kept) = of.try_lock() {
            let n = kept.len();
            kept.retain(|k| k.1.elapsed() < UNUSED);
            dropped |= kept.len() < n;
        }
    }
    dropped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkout_left_behind_is_answered_from_the_default_branch() {
        let up = std::env::temp_dir().join(format!("gm-newest-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&up).unwrap();
        let sh = |dir: &Path, cmd: &str| {
            let env = "export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t;";
            let o = std::process::Command::new("sh").current_dir(dir).args(["-c", &format!("{env}{cmd}")]).output();
            let o = o.unwrap();
            assert!(o.status.success(), "{cmd}: {}", String::from_utf8_lossy(&o.stderr));
        };
        sh(&up, "git init -q -b main && echo 'def old_way(): pass' > a.py && git add . && git commit -qm one");
        let down = up.with_extension("clone");
        sh(&up, &format!("git clone -q . {}", down.display()));
        let commits = |n: usize| {
            sh(&up, &format!("for i in $(seq {n}); do echo \"def way_$i(): pass\" >> a.py; git commit -qam $i; done"));
            sh(&down, "git fetch -q");
        };
        let p = Project::new("newest-test".into(), "t".into(), down.clone(), 0);
        let idx = Arc::new(CodeIndex::build(&down).unwrap());
        let has = |at: &str, name: &str| !index_at(&p, idx.clone(), at).unwrap().search(name, 5).is_empty();

        commits(FAR - 1);
        assert!(!has(LATEST, "way_1"), "a little behind: the checkout's own files");
        commits(1);
        assert!(has(LATEST, "way_1") && !has("", "way_1"));
        assert!(has("origin/main", "way_1") && !has("HEAD", "way_1"), "a commit someone names");
        assert!(index_at(&p, idx.clone(), "nothing").is_err() && index_at(&p, idx.clone(), "--all").is_err());

        // Someone works in the checkout: it is what they mean.
        std::fs::write(down.join("a.py"), "def mine(): pass\n").unwrap();
        crate::gitstate::touched_all();
        assert!(!has(LATEST, "way_1"));
        for d in [&up, &down] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}
