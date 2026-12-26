//! Claude Code's session files, read for numbers: which tools it called and how they ended. No
//! text, path or command of a session leaves this file.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use super::Counts;

/// Where Claude Code keeps its sessions.
pub fn folder() -> Option<PathBuf> {
    let set = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    Some(set("CLAUDE_CONFIG_DIR").or_else(|| Some(set("HOME")?.join(".claude")))?.join("projects"))
}

/// What one agent did: a session's own agent, or a subagent of it.
#[derive(Debug, Clone)]
pub struct File {
    pub session: String,
    /// The subagent's id, as its hooks give it.
    pub subagent: Option<String>,
    pub path: PathBuf,
    pub size: u64,
    /// When it last changed, ms.
    pub changed: u64,
}

fn jsonl(dir: &Path) -> Vec<PathBuf> {
    let read = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    read.filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect()
}

/// The agents that did something since `since` (ms).
pub fn files(folder: &Path, since: u64) -> Vec<File> {
    let mut out = Vec::new();
    let mut add = |session: &str, subagent: Option<String>, path: PathBuf| {
        let Ok(m) = path.metadata() else { return };
        let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let changed = at.map_or(0, |d| d.as_millis() as u64);
        if changed >= since {
            out.push(File { session: session.to_string(), subagent, path, size: m.len(), changed });
        }
    };
    let name = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    for dir in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        for path in jsonl(&dir.path()) {
            add(&name(&path), None, path);
        }
        // A session's folder stays when its own file is gone.
        for session in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            for path in jsonl(&session.path().join("subagents")) {
                let id = name(&path);
                add(&name(&session.path()), Some(id.strip_prefix("agent-").unwrap_or(&id).to_string()), path);
            }
        }
    }
    out
}

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct Usage {
    input_tokens: u64,
    cache_creation_input_tokens: u64,
    output_tokens: u64,
}

/// The folder an agent started in: the first its file names.
pub fn started_in(path: &Path) -> Option<PathBuf> {
    #[derive(Deserialize)]
    struct Where {
        cwd: PathBuf,
    }
    let f = BufReader::new(std::fs::File::open(path).ok()?);
    f.lines()
        .take(200)
        .map_while(Result::ok)
        .filter(|l| l.contains("\"cwd\""))
        .find_map(|l| Some(serde_json::from_str::<Where>(&l).ok()?.cwd))
}

/// A tool call whose answer hasn't come yet.
enum Call {
    Edit,
    Commit,
    Merge,
    Gittem,
    Other,
}

/// What one agent (the session's own, or a subagent) has done so far.
#[derive(Default)]
struct Reader {
    c: Counts,
    models: HashMap<String, u32>,
    open: HashMap<String, Call>,
    /// The parts of files it read, by file.
    read: HashMap<String, HashSet<String>>,
    asked: HashSet<String>,
    usage: HashMap<String, Usage>,
    last_at: Option<i64>,
}

/// The commands in a shell line, each without what it is piped into.
fn commands(line: &str) -> impl Iterator<Item = &str> {
    line.split(['\n', ';'])
        .flat_map(|s| s.split("&&"))
        .flat_map(|s| s.split("||"))
        .map(|s| s.split('|').next().unwrap_or("").trim())
        .filter(|s| !s.is_empty())
}

fn starts(cmd: &str, with: &[&str]) -> bool {
    let mut words = cmd.split_whitespace();
    with.iter().all(|w| words.next() == Some(w))
}

/// `git -C dir commit` as `commit`.
fn git_verb(cmd: &str) -> Option<&str> {
    let mut words = cmd.split_whitespace();
    if words.next() != Some("git") {
        return None;
    }
    while let Some(w) = words.next() {
        match w {
            "-C" | "-c" => {
                words.next();
            }
            w if w.starts_with('-') => {}
            w => return Some(w),
        }
    }
    None
}

impl Reader {
    fn shell(&mut self, line: &str) -> Call {
        let mut call = Call::Other;
        let mut searched = false;
        for cmd in commands(line) {
            searched |= ["rg", "grep", "ugrep"].iter().any(|t| starts(cmd, &[t])) || git_verb(cmd) == Some("grep");
            let ci = [
                &["gh", "run", "watch"][..],
                &["gh", "run", "view"],
                &["gh", "run", "list"],
                &["gh", "pr", "checks"],
                &["gh", "pr", "view"],
            ];
            if ci.iter().any(|c| starts(cmd, c)) && !self.asked.insert(cmd.to_string()) {
                self.c.polls += 1;
            }
            match git_verb(cmd) {
                Some("commit") => call = Call::Commit,
                Some("merge" | "rebase" | "pull" | "cherry-pick") if !matches!(call, Call::Commit) => {
                    call = Call::Merge
                }
                _ => {}
            }
        }
        self.c.searches += u32::from(searched);
        call
    }

    fn called(&mut self, name: &str, input: &Value) -> Call {
        self.c.calls += 1;
        let file = || input["file_path"].as_str().unwrap_or("").to_string();
        match name {
            "Bash" => return self.shell(input["command"].as_str().unwrap_or("")),
            "Grep" => self.c.searches += 1,
            "Read" => {
                let part = format!("{}:{}:{}", input["offset"], input["limit"], input["pages"]);
                if !self.read.entry(file()).or_default().insert(part) {
                    self.c.rereads += 1;
                }
            }
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                self.c.edits += 1;
                self.read.remove(&file());
                return Call::Edit;
            }
            n if n.starts_with("mcp__") && n.contains("gittem") => {
                self.c.gittem = true;
                self.c.gittem_calls += 1;
                return Call::Gittem;
            }
            _ => {}
        }
        Call::Other
    }

    fn answered(&mut self, b: &Value) {
        let failed = b["is_error"].as_bool() == Some(true);
        self.c.failed += u32::from(failed);
        match b["tool_use_id"].as_str().and_then(|id| self.open.remove(id)) {
            Some(Call::Edit) => self.c.edits_failed += u32::from(failed),
            Some(Call::Commit) => self.c.commits += u32::from(!failed),
            Some(Call::Gittem) => self.c.gittem_failed += u32::from(failed),
            Some(Call::Merge) => self.c.conflicts += u32::from(says(&b["content"], "CONFLICT (")),
            _ => {}
        }
    }

    fn line(&mut self, l: &str) {
        // Most of a file is neither: hooks' output, which is where gittem's words are.
        if !(l.contains("\"type\":\"assistant\"") || l.contains("\"type\":\"user\"")) {
            self.c.gittem |= l.contains("\"attachment\"") && l.contains("gittem context (");
            return;
        }
        let Ok(line) = serde_json::from_str::<Line>(l) else { return };
        if let Some(at) = line.timestamp.as_deref().and_then(crate::cireport::epoch) {
            // A longer pause is one: nobody worked.
            let gap = self.last_at.map_or(0, |b| at - b).clamp(0, 5 * 60);
            self.c.minutes += gap as f64 / 60.0;
            self.last_at = Some(at);
        }
        let Some(m) = line.message else { return };
        // An answer is written several times while it comes in, each time with its id.
        if let (Some(id), Some(u)) = (m.id, m.usage) {
            self.usage.insert(id, u);
        }
        if let Some(model) = m.model.filter(|m| !m.starts_with('<')) {
            *self.models.entry(model).or_default() += 1;
        }
        if says(&m.content, "[Request interrupted by user") {
            self.c.stopped += 1;
        }
        for b in m.content.as_array().into_iter().flatten() {
            match b["type"].as_str() {
                Some("tool_use") => {
                    let Some(id) = b["id"].as_str().filter(|id| !self.open.contains_key(*id)) else { continue };
                    let call = self.called(b["name"].as_str().unwrap_or(""), &b["input"]);
                    self.open.insert(id.to_string(), call);
                }
                Some("tool_result") => self.answered(b),
                _ => {}
            }
        }
    }
}

/// Whether a message's own text (not a tool's answer inside it) has these words.
fn says(content: &Value, words: &str) -> bool {
    match content {
        Value::String(s) => s.contains(words),
        Value::Array(a) => a.iter().any(|b| b["text"].as_str().is_some_and(|t| t.contains(words))),
        _ => false,
    }
}

/// The numbers of one agent, and the model that wrote most of it.
pub fn read(path: &Path) -> std::io::Result<(Counts, String)> {
    let mut r = Reader::default();
    let mut file = BufReader::with_capacity(1 << 18, std::fs::File::open(path)?);
    let mut buf = Vec::new();
    while file.read_until(b'\n', &mut buf)? > 0 {
        if let Ok(l) = std::str::from_utf8(&buf) {
            r.line(l);
        }
        buf.clear();
    }
    let mut c = r.c;
    c.tokens_in = r.usage.values().map(|u| u.input_tokens + u.cache_creation_input_tokens).sum();
    c.tokens_out = r.usage.values().map(|u| u.output_tokens).sum();
    let most = r.models.into_iter().max_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    Ok((c, most.map(|(m, _)| m).unwrap_or_default()))
}
