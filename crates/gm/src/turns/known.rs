//! Which commands are heavy: those the project lists under `[heavy]`, and those that ran as heavy
//! work before and took a while. How long they took tells the ones that wait how long it will be.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Kind;
use crate::sysdetect::now_ms;

/// One that ended sooner, from a warm cache say, isn't worth waiting for others.
const WORTH_MS: u64 = 20_000;
const RUNS: usize = 5;
const KEEP: usize = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    kind: Kind,
    /// Its last runs, ms.
    took: Vec<u64>,
    at: u64,
}

type All = BTreeMap<String, Known>;

/// A command line with heavy work in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heavy {
    pub kind: Kind,
    /// The project says so; else it was seen before.
    pub listed: bool,
    /// The part that is.
    pub command: String,
}

#[derive(Deserialize, Default)]
struct ProjectFile {
    #[serde(default)]
    heavy: Option<Lists>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Lists {
    cpu: Vec<String>,
    memory: Vec<String>,
}

/// The simple commands of a line without what runs them (`nice`, `timeout 600`, `sh -c`).
fn parts(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut lines = vec![(line.to_string(), 0)];
    while let Some((line, depth)) = lines.pop() {
        for c in crate::text::shell_commands(&line) {
            let words: Vec<&str> = c.words.iter().map(String::as_str).collect();
            let rest = crate::text::peel(&words, c.background).rest;
            let shell = rest.first().is_some_and(|p| matches!(p.rsplit('/').next(), Some("sh" | "bash" | "zsh")));
            let inner = rest.iter().position(|a| a.starts_with('-') && a.contains('c')).and_then(|i| rest.get(i + 1));
            match inner.filter(|_| shell && depth < 3) {
                Some(inner) => lines.push((inner.to_string(), depth + 1)),
                None if !rest.is_empty() => out.push(rest.join(" ")),
                None => {}
            }
        }
    }
    out
}

/// A command line as people read it: what `sh -c` runs, when that is all it does.
pub(super) fn shown(line: &str) -> String {
    let line = line.trim();
    if let [c] = crate::text::shell_commands(line).as_slice()
        && let [sh, "-c", inner] = c.words.iter().map(String::as_str).collect::<Vec<_>>()[..]
        && matches!(sh, "sh" | "bash" | "zsh")
    {
        return inner.trim().to_string();
    }
    line.to_string()
}

/// What a run is remembered by: its one command that does something.
fn key(cwd: &Path, line: &str) -> Option<String> {
    let mut p = parts(line);
    p.retain(|c| c != "cd" && !c.starts_with("cd "));
    let [one] = p.as_slice() else { return None };
    Some(id(cwd, one))
}

fn id(cwd: &Path, command: &str) -> String {
    let root = crate::up::git_root(cwd).unwrap_or_else(|| cwd.to_path_buf());
    format!("{} {command}", crate::parse_cache::repo_id(&root))
}

fn read(dir: &Path) -> All {
    std::fs::read(dir.join("known.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn typical(k: &Known) -> Option<u64> {
    let mut t = k.took.clone();
    t.sort_unstable();
    t.get(t.len() / 2).copied()
}

/// How long the command usually takes, ms.
pub fn estimate(dir: &Path, cwd: &Path, command: &str) -> Option<u64> {
    let all = read(dir);
    if all.is_empty() {
        return None;
    }
    typical(all.get(&key(cwd, command)?)?)
}

/// Remember a run that succeeded.
pub fn record(dir: &Path, cwd: &Path, command: &str, kind: Kind, ms: u64) {
    let Some(key) = key(cwd, command) else { return };
    let Ok(_queue) = super::locked(dir) else { return };
    let mut all = read(dir);
    let k = all.entry(key).or_insert(Known { kind, took: vec![], at: 0 });
    (k.kind, k.at) = (kind, now_ms());
    k.took.push(ms);
    if k.took.len() > RUNS {
        k.took.remove(0);
    }
    while all.len() > KEEP {
        let Some(old) = all.iter().min_by_key(|(_, k)| k.at).map(|(n, _)| n.clone()) else { break };
        all.remove(&old);
    }
    let new = dir.join("known.new");
    if let Ok(text) = serde_json::to_vec(&all)
        && std::fs::write(&new, text).is_ok()
    {
        let _ = std::fs::rename(new, dir.join("known.json"));
    }
}

/// The heavy command in a line, when the project lists it: `[heavy]` in gittem.toml.
pub fn listed(root: &Path, line: &str) -> Option<Heavy> {
    let text = crate::config::project(root, "heavy");
    if text.is_empty() {
        return None;
    }
    let lists = serde_yaml_ng::from_str::<ProjectFile>(&text).ok()?.heavy?;
    let parts = parts(line);
    // What needs the memory first: a line with both kinds needs it.
    [(Kind::Memory, &lists.memory), (Kind::Cpu, &lists.cpu)].into_iter().find_map(|(kind, globs)| {
        let is = |c: &&String| globs.iter().any(|g| crate::secrets::glob_match(g, c));
        parts.iter().find(is).map(|c| Heavy { kind, listed: true, command: c.clone() })
    })
}

/// The same, or one that ran as heavy work before and took long enough to wait for.
pub fn heavy(dir: &Path, root: &Path, line: &str) -> Option<Heavy> {
    if let Some(h) = listed(root, line) {
        return Some(h);
    }
    let all = read(dir);
    if all.is_empty() {
        return None;
    }
    let prefix = id(root, "");
    parts(line).into_iter().find_map(|command| {
        let k = all.get(&format!("{prefix}{command}"))?;
        (typical(k)? >= WORTH_MS).then_some(Heavy { kind: k.kind, listed: false, command })
    })
}
