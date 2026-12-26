//! The commits of a branch, read one at a time. A branch of a few hundred commits with generated
//! files in them has gigabytes of patches: read as one text, for three branches at once, they took
//! 51 GB and the system ended the hub. And branches share commits: what was read once isn't again.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use super::{Added, Found, Rules, hits, shown};
use crate::git;
use crate::text::hash;

/// Commits of a branch that are read, newest first.
const MAX_COMMITS: &str = "--max-count=200";
/// A file with more changed text than this in one commit is generated or data. A checkout's own
/// files are read up to the same size.
const MAX_TEXT: usize = crate::checks::MAX_FILE_BYTES as usize;
/// Change it when the scan finds more than before: every commit is read again.
const SCAN: u32 = 1;

type Gone = HashSet<(Option<String>, String)>;

/// A patch without context lines, read line by line.
#[derive(Default)]
pub(super) struct Patch {
    files: Vec<Added>,
    gone: Gone,
    pub commit: Option<String>,
    /// Lines of the hunk still to come, and the number of the next added one.
    old: usize,
    new: usize,
    at: usize,
    open: bool,
    /// Text taken out of the file so far.
    out: usize,
}

impl Patch {
    /// Inside a hunk its counts say what a line is: an added `++ b/x` looks like a header.
    pub(super) fn line(&mut self, l: &str) {
        if self.new > 0
            && let Some(t) = l.strip_prefix('+')
        {
            self.new -= 1;
            if self.open
                && let Some(f) = self.files.last_mut()
            {
                if f.text.len() + t.len() > MAX_TEXT {
                    self.files.pop();
                    self.open = false;
                } else {
                    f.at.push(self.at);
                    f.text.push_str(t.trim_end_matches('\r'));
                    f.text.push('\n');
                }
            }
            self.at += 1;
        } else if self.old > 0
            && let Some(t) = l.strip_prefix('-')
        {
            self.old -= 1;
            self.out += t.len();
            if self.out <= MAX_TEXT {
                self.gone.insert((self.commit.clone(), t.trim().to_string()));
            }
        } else if l.starts_with("diff --git ") {
            (self.open, self.out) = (false, 0);
        } else if let Some(p) = l.strip_prefix("+++ ") {
            self.open = false;
            if let Some(path) = git::diff_path(p, "b/") {
                self.files.push(Added { path, commit: self.commit.clone(), ..Default::default() });
                self.open = true;
            }
        } else if l.starts_with("@@ ") {
            let mut w = l.split(' ').skip(1);
            let mut side = || {
                let s = w.next().unwrap_or("").trim_start_matches(['-', '+']);
                let (a, n) = s.split_once(',').unwrap_or((s, "1"));
                (a.parse().unwrap_or(1), n.parse().unwrap_or(0))
            };
            (_, self.old) = side();
            (self.at, self.new) = side();
        }
    }

    pub(super) fn take(&mut self) -> (Vec<Added>, Gone) {
        (self.open, self.old, self.new) = (false, 0, 0);
        (std::mem::take(&mut self.files), std::mem::take(&mut self.gone))
    }
}

/// The commits of `base..tip` that aren't merges, newest first.
pub(super) fn commits(root: &Path, base: &str, tip: &str) -> Vec<String> {
    let range = format!("{base}..{tip}");
    let out = git::read(root, &["rev-list", "--no-merges", MAX_COMMITS, &range]).unwrap_or_default();
    out.lines().map(String::from).collect()
}

/// Read what each of `commits` changed, one after the other. Returns whether all were read.
pub(super) fn read(root: &Path, commits: &[String], mut each: impl FnMut(&str, Vec<Added>, Gone)) -> bool {
    if commits.is_empty() {
        return true;
    }
    let mut c = git::read_command(root);
    c.args([
        "log",
        "-p",
        "-U0",
        "--no-ext-diff",
        "--no-textconv",
        "--relative",
        "--no-walk=unsorted",
        "--format=%x00%H",
    ]);
    let Ok(mut child) = c.arg("--stdin").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    else {
        return false;
    };
    if let Some(mut i) = child.stdin.take() {
        // Two hundred ids fit in the pipe: writing them doesn't wait for git to read.
        let _ = i.write_all((commits.join("\n") + "\n").as_bytes());
    }
    let mut patch = Patch::default();
    let mut buf = Vec::new();
    if let Some(o) = child.stdout.take() {
        let mut o = BufReader::new(o);
        loop {
            buf.clear();
            if !o.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                break;
            }
            let l = String::from_utf8_lossy(buf.strip_suffix(b"\n").unwrap_or(&buf));
            if let Some(id) = l.strip_prefix('\0') {
                if let Some(c) = patch.commit.take() {
                    let (files, gone) = patch.take();
                    each(&c, files, gone);
                }
                patch.commit = Some(id.to_string());
            } else {
                patch.line(&l);
            }
            // A minified file can be one line of many megabytes.
            buf.shrink_to(MAX_TEXT);
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    if ok && let Some(c) = patch.commit.take() {
        let (files, gone) = patch.take();
        each(&c, files, gone);
    }
    ok
}

/// A credential a commit adds. Of its value only a hash is kept.
#[derive(Clone)]
pub(super) struct Kept {
    pub value: u64,
    /// Said to be made up.
    pub allowed: bool,
    pub found: Found,
}

/// What each commit adds, by the rules it was read with. Most add nothing.
type Seen = HashMap<u64, HashMap<String, Arc<Vec<Kept>>>>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// The credentials that `commits` add, in their order.
pub(super) fn scanned(root: &Path, rules: &Rules, commits: &[String]) -> Vec<Kept> {
    // One branch at a time: the next one finds the commits it shares with this one.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let by = rules_of(root);
    let file = clean_file(by);
    let known = |c: &String| SEEN.lock().unwrap().get_or_insert_default().get(&by).and_then(|m| m.get(c).cloned());
    if SEEN.lock().unwrap().get_or_insert_default().get(&by).is_none() {
        let clean = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let clean = clean.lines().filter(|l| l.len() >= 40).map(|l| (l.to_string(), Arc::default())).collect();
        SEEN.lock().unwrap().get_or_insert_default().insert(by, clean);
    }
    let new: Vec<String> = commits.iter().filter(|c| known(c).is_none()).cloned().collect();
    let mut clean = String::new();
    read(root, &new, |c, files, gone| {
        let kept: Vec<Kept> = hits(rules, &files, &gone, None)
            .iter()
            .map(|r| Kept {
                value: hash(&r.hit.value),
                allowed: rules.allowed(r),
                found: shown(r, None, r.commit.clone()),
            })
            .filter(|k| k.allowed || k.found.sure)
            .collect();
        if kept.is_empty() {
            clean.push_str(&format!("{c}\n"));
        }
        SEEN.lock().unwrap().get_or_insert_default().entry(by).or_default().insert(c.to_string(), Arc::new(kept));
    });
    if let Some(f) = file.filter(|_| !clean.is_empty()) {
        let _ = f.parent().map(std::fs::create_dir_all);
        let open = std::fs::File::options().create(true).append(true).open(f);
        let _ = open.and_then(|mut f| f.write_all(clean.as_bytes()));
    }
    commits.iter().filter_map(known).flat_map(|k| k.to_vec()).collect()
}

/// Everything that decides what is a credential here.
fn rules_of(root: &Path) -> u64 {
    let files = [".gitleaks.toml", ".gitleaksignore", crate::config::FILE, ".gittem/gittem.toml"];
    let text: Vec<String> = files.iter().map(|f| std::fs::read_to_string(root.join(f)).unwrap_or_default()).collect();
    hash(&format!("{SCAN}\0{}", text.join("\0")))
}

/// Commits that add none, kept over restarts. Not from tests, which must not write to ~/.gittem.
fn clean_file(rules: u64) -> Option<PathBuf> {
    (!cfg!(test)).then(|| crate::sysdetect::gittem_dir().join("cache/credentials").join(format!("{rules:x}")))
}
