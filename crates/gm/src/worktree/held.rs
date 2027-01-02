//! What `gm down --purge` deletes, and the work it must not take along. Only what gittem made goes,
//! by name, and the removed worktrees a person was asked about; anything else stays, also what
//! comes while it deletes. gittem's data folder has the files of worktrees on disk images (macOS)
//! and the trash of removed ones, of every repository, also those the hub no longer has: while it
//! has a worktree, or something that can't be looked at, nothing goes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{Meta, TrashEntry, image, lock, read_json, remove, spare};
use crate::git;

/// What is in folders that someone may still want.
#[derive(Debug, Default, PartialEq)]
pub struct Held {
    /// By where it is: worktrees with their files there, and what couldn't be looked at.
    pub worktrees: BTreeMap<PathBuf, Item>,
    pub trash: Vec<Trashed>,
    /// What gittem made, which goes.
    pub own: Vec<PathBuf>,
    /// What it keeps for each repository, of which [`delete_state`] leaves some.
    pub states: Vec<PathBuf>,
    /// What it didn't, which stays.
    pub foreign: Vec<PathBuf>,
}

/// What gittem keeps in its data folder, in this version and earlier ones.
const DATA: &[&str] = &[
    "agent-processes",
    "agent-runs.json",
    "base",
    "build",
    "build-cache",
    "build-cache.yaml",
    "cache",
    "ci-logs",
    "cmdfail",
    "context-ledger.1.jsonl",
    "context-ledger.jsonl",
    "coverage",
    "extensions",
    "github-apps",
    "hub-context-history.json",
    "hub-effects.json",
    "hub-events-passed-on.json",
    "hub-feedback.json",
    "hub-identity.json",
    "hub-inbox.json",
    "hub-mcp-keys.json",
    "hub-projects.json",
    "hub-state.json",
    "hub-stats.json",
    "hub-watches-seen.json",
    "hub-watches.json",
    "hub.log",
    "hub.token",
    "logs",
    "node",
    "resources-state.json",
    "resources.yaml",
    "run",
    "secrets",
    "services-running.json",
    "state",
    "stats.yaml",
    "team",
    "testruns",
    "turns",
    "verified",
    "worktrees",
];

/// What it keeps there for one repository, in `worktrees/<name>-<key>`.
const REPOSITORY: &[&str] =
    &["images", "local-files.json", "meta", "setup", "slots.json", "slots.lock", "template", "trash"];

/// What gittem keeps in a repository's `.gittem/`.
const SETTINGS: &[&str] = &[
    "changelog.yaml",
    "changes",
    "checks.yaml",
    "ci.yaml",
    "docs.yaml",
    "extensions",
    "generate.yaml",
    "gittem.toml",
    "licenses.yaml",
    "notes",
    "project.yaml",
    "quarantine.yaml",
    "secrets.yaml",
    "services.yaml",
    "verified-keys",
    "worktrees.yaml",
];

/// A folder gittem keeps things in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Folder<'a> {
    Data(&'a Path),
    /// A repository's `.gittem/`.
    Settings(&'a Path),
}

impl<'a> Folder<'a> {
    fn path(self) -> &'a Path {
        match self {
            Folder::Data(p) | Folder::Settings(p) => p,
        }
    }

    fn names(self) -> &'static [&'static str] {
        match self {
            Folder::Data(_) => DATA,
            Folder::Settings(_) => SETTINGS,
        }
    }
}

/// Whether gittem made `entry`, one of `names` in a folder of its own. Not when it's a link: what it
/// leads to may be anything.
fn made(entry: &Path, names: &[&str]) -> bool {
    let name = entry.file_name().unwrap_or_default().to_string_lossy();
    (names.contains(&&*name) || name == ".DS_Store") && !entry.is_symlink()
}

#[derive(Debug, PartialEq)]
pub struct Item {
    pub what: String,
    /// What to do about it, once what is needed of it is kept.
    pub how: String,
}

/// A removed worktree that `gm worktree restore` can still bring back.
#[derive(Debug, PartialEq)]
pub struct Trashed {
    /// Its folder in the trash.
    pub at: PathBuf,
    /// Where it was, and what it has.
    pub what: String,
    /// The command that brings it back, and where to run it.
    pub how: String,
    /// It has, or may have, something that is nowhere else.
    pub work: bool,
}

impl Held {
    /// The worktrees with what to do about each, on lines of their own after `indent`.
    pub fn lines(&self, indent: &str) -> String {
        let line = |(p, i): (&PathBuf, &Item)| format!("\n{indent}{}: {}\n{indent}  {}", p.display(), i.what, i.how);
        self.worktrees.iter().map(line).collect()
    }

    pub fn trashed_work(&self) -> impl Iterator<Item = &Trashed> {
        self.trash.iter().filter(|t| t.work)
    }

    fn add(&mut self, at: &Path, what: impl Into<String>, how: impl Into<String>) {
        self.worktrees.entry(real(at)).or_insert(Item { what: what.into(), how: how.into() });
    }

    /// A checkout whose files are at `at`.
    fn checkout(&mut self, at: &Path) {
        let how = if at.join(".git").is_dir() {
            "a repository of its own: move it to another folder".into()
        } else {
            let main = git::read_trimmed(at, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
            let main = main.and_then(|m| Some(format!("in {}", Path::new(&m).parent()?.display())));
            let main = main.unwrap_or_else(|| "in its repository".into());
            format!("{main}: gm worktree rm {}", crate::down::quoted(&real(at)))
        };
        self.add(at, changes(at), how);
    }

    fn unreadable(&mut self, at: &Path, why: &str) {
        self.add(at, why, "look at it, and delete it when you know that you don't need it");
    }
}

/// What [`delete`] on `folders` would take along, or find there. Looks into every folder that would
/// go; without `deep`, only at what gittem keeps of worktrees.
pub fn held(folders: &[Folder], deep: bool) -> Held {
    let mut out = Held::default();
    for f in folders {
        let (own, foreign): (Vec<_>, Vec<_>) =
            entries(f.path(), &mut out).into_iter().partition(|e| made(e, f.names()));
        out.foreign.extend(foreign);
        if let Folder::Data(data) = *f {
            if data.join(".git").symlink_metadata().is_ok() {
                // GITTEM_HOME can name any folder. What is called `build` there may be the project's.
                out.checkout(data);
                continue;
            }
            let worktrees = data.join("worktrees");
            if worktrees.is_symlink() {
                let how = "put the folder it leads to back in its place, or delete the link when you don't need it";
                out.add(data, "`worktrees` in it is a link, and gittem keeps worktrees' files there", how);
                continue;
            }
            for state in entries(&data.join("worktrees"), &mut out) {
                of_repository(&state, &mut out);
            }
        }
        let worktrees = matches!(f, Folder::Data(_)).then(|| f.path().join("worktrees"));
        for e in own.into_iter().filter(|e| Some(e) != worktrees.as_ref()) {
            if deep || matches!(f, Folder::Settings(_)) {
                checkouts(&e, &mut out);
            }
            out.own.push(e);
        }
    }
    out
}

/// Every checkout of a git repository at or below `dir`, and every other data folder of gittem's;
/// links aren't followed.
fn checkouts(dir: &Path, out: &mut Held) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if !d.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        if d.join(".git").symlink_metadata().is_ok() {
            out.checkout(&d);
        } else if d.join("hub.token").symlink_metadata().is_ok() || d.join("hub-projects.json").is_file() {
            out.unreadable(&d, "a data folder of another gittem setup, which can have worktrees' files");
        } else if d.parent().is_some_and(|p| p.ends_with("worktrees")) && is_state(&d) {
            out.unreadable(&d, "what another gittem setup keeps of a repository, which can have worktrees' files");
        } else {
            stack.extend(entries(&d, out));
        }
    }
}

/// Whether `dir` is what gittem keeps for one repository, `<name>-<key>`, and not a folder or a
/// checkout that someone has beside those.
fn is_state(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let key = name.rsplit_once('-').map_or("", |(_, key)| key);
    key.len() == 8
        && key.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        && !dir.is_symlink()
        && dir.join(".git").symlink_metadata().is_err()
        && REPOSITORY.iter().any(|own| dir.join(own).symlink_metadata().is_ok())
}

/// What gittem keeps for one repository: `<data>/worktrees/<name>-<key>`.
fn of_repository(state: &Path, out: &mut Held) {
    if !is_state(state) {
        return out.foreign.push(state.to_path_buf());
    }
    let (own, foreign): (Vec<_>, Vec<_>) = entries(state, out).into_iter().partition(|e| made(e, REPOSITORY));
    // Someone moved a part of it elsewhere. Worktrees may depend on it, and it may be shared.
    if let Some(link) = foreign.iter().find(|e| e.is_symlink() && REPOSITORY.iter().any(|own| e.ends_with(own))) {
        let how = "put the folder it leads to back in its place, or delete the link when you don't need it";
        let name = link.file_name().unwrap_or_default().to_string_lossy();
        return out.add(state, format!("`{name}` in it is a link, and gittem keeps worktrees' files there"), how);
    }
    out.foreign.extend(foreign);
    out.states.push(state.to_path_buf());
    // Nobody's work belongs there, but a checkout is never gittem's to delete. In the template are
    // gittem's own copies.
    own.iter().filter(|e| e.ends_with("setup")).for_each(|e| checkouts(e, out));
    for e in entries(&state.join("template"), out) {
        let name = e.file_name().unwrap_or_default().to_string_lossy();
        let copies =
            ["gen-", remove::DELETING].iter().any(|own| name.starts_with(own)) || name == "spare" || name == "old";
        if !copies {
            checkouts(&e, out);
        }
    }
    let mut images = Vec::new();
    for f in entries(&state.join("meta"), out) {
        if f.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(m) = read_json::<Meta>(&f) else {
            out.unreadable(&f, "gittem's record of a worktree, and it can't be read");
            continue;
        };
        let path = PathBuf::from(&m.path);
        // Without an image its files are where its path says: found there, when that goes.
        let Some(i) = m.image.map(PathBuf::from) else { continue };
        if i.try_exists().unwrap_or(true) {
            if image::mounted_at(&i).is_ok_and(|at| at.is_some_and(|at| same(&at, &path))) {
                out.checkout(&path);
            } else {
                let what = format!("its files are in {}, which isn't mounted, so they can't be looked at", i.display());
                out.add(&path, what, "gm worktree mount, in its repository");
            }
        }
        images.push(i);
    }
    images.extend(spare::on_image(state).map(|(i, _)| i));
    let copying = spare::being_made(state);
    for i in entries(&state.join("images"), out) {
        let is_image = i.extension().is_some_and(|e| e == "asif" || e == "sparseimage");
        if !is_image || images.iter().any(|known| same(known, &i)) {
            continue;
        }
        let keep = format!("copy what you need out of it, then delete {}", i.display());
        match image::mounted_at(&i) {
            _ if copying => out.add(&i, "gittem is making a copy of the repository there", "try again in a moment"),
            Ok(Some(at)) => out.add(&at, format!("{}; gittem has no record of it", changes(&at)), keep),
            _ => out.add(&i, "a worktree's files that gittem has no record of", format!("open it, {keep}")),
        }
    }
    let name = state.file_name().unwrap_or_default().to_string_lossy();
    let name = name.rsplit_once('-').map_or(&*name, |(n, _)| n).to_string();
    for t in entries(&state.join("trash"), out) {
        let id = t.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !t.is_dir() || id.starts_with(remove::DELETING) {
            continue;
        }
        match read_json::<TrashEntry>(&t.join("entry.json")) {
            Some(e) => out.trash.push(trashed(t, &e, &name)),
            None => out.unreadable(&t, "a removed worktree without a record of what it had"),
        }
    }
}

fn trashed(at: PathBuf, e: &TrashEntry, repo: &str) -> Trashed {
    let has = match (e.changed, e.clean, &e.branch) {
        (1, ..) => "1 uncommitted change".to_string(),
        (n @ 2.., ..) => format!("{n} uncommitted changes"),
        (_, false, _) => "maybe with uncommitted changes".into(),
        (_, _, None) => "on no branch, so its commits may be nowhere else".into(),
        _ => "nothing uncommitted".into(),
    };
    let branch = e.branch.as_ref().map(|b| format!(" ({b})")).unwrap_or_default();
    Trashed {
        at,
        what: format!("{}{branch}, {has}", e.path),
        how: format!("in the repository {repo}: gm worktree restore {}", e.id),
        work: !e.clean || e.branch.is_none(),
    }
}

/// What the checkout at `path` has that is nowhere else, as far as git can say.
fn changes(path: &Path) -> String {
    let status = match git::try_read(path, &["status", "--porcelain", "--untracked-files=normal"]) {
        Ok(s) => s.lines().filter(|l| !l.is_empty()).count(),
        Err(e) => {
            let e = e.to_string();
            return format!("git can't say what changed in it ({})", e.lines().next().unwrap_or_default());
        }
    };
    let unpushed = git::read_trimmed(path, &["rev-list", "--count", "HEAD", "--not", "--remotes"]);
    let some = |n: usize, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    let mut has = Vec::new();
    if status > 0 {
        has.push(some(status, "uncommitted change", "uncommitted changes"));
    }
    match unpushed.and_then(|n| n.parse().ok()) {
        Some(0) => {}
        Some(n) => has.push(some(n, "commit that isn't pushed", "commits that aren't pushed")),
        None => has.push("maybe commits that aren't pushed".into()),
    }
    if has.is_empty() { "nothing uncommitted or unpushed".into() } else { has.join(", ") }
}

/// The entries of `dir`, none when it doesn't exist. One that can't be read may hold anything.
fn entries(dir: &Path, out: &mut Held) -> Vec<PathBuf> {
    let read = std::fs::read_dir(dir).and_then(|d| d.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>());
    match read {
        Ok(mut v) => {
            v.sort();
            v
        }
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Vec::new(),
        Err(e) => {
            out.unreadable(dir, &format!("can't be read ({e})"));
            Vec::new()
        }
    }
}

pub fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

pub fn same(a: &Path, b: &Path) -> bool {
    real(a) == real(b)
}

/// Delete what gittem made in `folder`: what `found` has of it, and of removed worktrees those in
/// `asked`; then the folder, when nothing else is in it. What came since isn't in either, and stays.
pub fn delete(folder: Folder, found: &Held, asked: &[Trashed]) -> anyhow::Result<()> {
    let dir = folder.path();
    if let Folder::Data(data) = folder {
        let worktrees = data.join("worktrees");
        for state in found.states.iter().filter(|s| s.starts_with(&worktrees) && is_state(s)) {
            delete_state(state, asked)?;
        }
        if !worktrees.is_symlink() {
            remove_empty(&worktrees)?;
        }
    }
    for e in found.own.iter().filter(|e| e.starts_with(dir)) {
        remove_all(e)?;
    }
    remove_empty(dir)
}

/// What gittem keeps for one repository, except images and removed worktrees nobody asked about.
fn delete_state(state: &Path, asked: &[Trashed]) -> anyhow::Result<()> {
    for t in asked.iter().filter(|t| t.at.starts_with(state)) {
        remove_all(&t.at)?;
    }
    let template = state.join("template");
    if template.is_dir() {
        // Held while it goes: a new worktree takes the ready copy, and a build writes here. When
        // one is at it, the folder stays.
        let locks = (lock(&template.join("build.lock"), true, false), lock(&template.join("spare.lock"), true, false));
        if let (Some(_build), Some(_spare)) = &locks {
            if let Some((image, mount)) = spare::on_image(state) {
                image::detach(&mount, true)?;
                let _ = std::fs::remove_dir(&mount);
                remove_all(&image)?;
            }
            remove_all(&template)?;
        }
    }
    let meta = state.join("meta");
    if meta.is_dir() {
        for f in std::fs::read_dir(&meta)? {
            let f = f?.path();
            // The record of a worktree whose image is there says where it's mounted.
            let image = read_json::<Meta>(&f).map(|m| m.image);
            if image.is_some_and(|i| i.is_none_or(|i| !Path::new(&i).try_exists().unwrap_or(true))) {
                remove_all(&f)?;
            }
        }
    }
    for own in ["setup", "local-files.json", "slots.json", "slots.lock"] {
        remove_all(&state.join(own))?;
    }
    for dir in ["meta", "images", "trash"] {
        remove_empty(&state.join(dir))?;
    }
    remove_empty(state)
}

fn remove_all(p: &Path) -> anyhow::Result<()> {
    let gone = match p.symlink_metadata() {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
        Err(e) => Err(e),
    };
    match gone {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(anyhow::anyhow!("deleting {}: {e}", p.display())),
        _ => Ok(()),
    }
}

/// Delete a folder if nothing is in it but what Finder leaves.
fn remove_empty(dir: &Path) -> anyhow::Result<()> {
    let why = |e: std::io::Error| anyhow::anyhow!("deleting {}: {e}", dir.display());
    let left = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        d => d.and_then(|d| d.map(|e| e.map(|e| e.file_name())).collect::<Result<Vec<_>, _>>()).map_err(why)?,
    };
    if left.iter().any(|n| n != ".DS_Store") {
        return Ok(());
    }
    remove_all(&dir.join(".DS_Store"))?;
    match std::fs::remove_dir(dir) {
        // Something came just now: it stays.
        Err(e) if !matches!(e.kind(), std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound) => {
            Err(why(e))
        }
        _ => Ok(()),
    }
}
