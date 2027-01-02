//! Entire (<https://entire.com>) records agents' sessions and pushes them with the code. What a
//! person chose not to publish is in `.entire/settings.local.json`, which git doesn't track and
//! Entire reads per worktree: without it, a new worktree publishes as the committed settings say,
//! which can be to the code's own remote.
//!
//! A worktree gets the part that holds publishing back, not the file: the rest can have an
//! agent's tokens in it (`review_profiles`), and permissions that Entire takes from this file only
//! (`external_agents`). Where that part isn't enough, or can't be read, sessions aren't pushed.
//! Only where the project's `copy` list names the file does a worktree get all of it.
//!
//! Checkpoints wait in a queue that all worktrees of a clone share, so the file has to be there
//! before anything can push from a new one, a post-checkout hook included.
//!
//! Keys and their meaning: `cmd/entire/cli/settings/settings.go` in github.com/entireio/cli at
//! c27c66674e4a814111f38ba00d74462b2935f0b9. Entire refuses a file with a key or type it doesn't
//! know, so nothing unknown is ever written.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};

use super::{Config, Repo, image, local};
use crate::git;

const FILE: &str = ".entire/settings.local.json";
/// Redaction rules can be files here; a person's own aren't tracked.
const RULES: &str = ".entire/redactors";

enum Key {
    /// Holds publishing back, or the committed settings can need it to be valid.
    Keep,
    /// Allows more than without it, or has nothing to do with it.
    Leave,
    /// Holds publishing back in a way that can't be carried over.
    Stop,
}

fn judge(path: &[&str], v: &Value, remotes: &[&str]) -> Key {
    let flag = |keep: bool| if keep { Key::Keep } else { Key::Leave };
    match (path, v) {
        (["enabled" | "telemetry" | "overlap_check"], Value::Bool(b)) => flag(!b),
        (["disable_session_intent"], Value::Bool(b)) => flag(*b),
        (["commit_linking"], Value::String(s)) => flag(s == "prompt"),
        (["strategy_options", "push_sessions"] | ["strategy_options", "summarize", "enabled"], Value::Bool(b)) => {
            flag(!b)
        }
        (["strategy_options", "checkpoint_remote"], v) if is_store(v) => Key::Keep,
        (["strategy_options", "checkpoint_push_remote"], Value::String(s)) if remotes.contains(&s.as_str()) => {
            Key::Keep
        }
        // Entire refuses a committed model when no provider is set.
        (["summary_generation", "provider"], Value::String(s)) if is_name(s) => Key::Keep,
        (["redaction", "drop_images"], Value::Bool(b)) => flag(*b),
        (["redaction", "externalize_images"], Value::Bool(_)) => Key::Leave,
        (["redaction", "images"], Value::String(s)) if s == "drop" => Key::Keep,
        (["redaction", "images"], Value::String(s)) if s == "inline" || s == "externalize" => Key::Leave,
        // Entire reads these two from the committed file only.
        (["redaction", "betterleaks" | "goredact"], _) => Key::Leave,
        (["redaction", "pii", "enabled" | "email" | "phone" | "address" | "ip"], Value::Bool(b)) => flag(*b),
        // An empty pattern turns off a committed one.
        (["redaction", "custom_redactions", _] | ["redaction", "pii", "custom_patterns", _], Value::String(s)) => {
            flag(!s.is_empty())
        }
        (
            ["enabled" | "telemetry" | "overlap_check" | "disable_session_intent" | "commit_linking"]
            | ["strategy_options" | "redaction", ..],
            _,
        ) if !is_option(path) => Key::Stop,
        // Another way to store sessions, with options of its own: they may go somewhere else.
        (["checkpoints"], _) => Key::Stop,
        _ => Key::Leave,
    }
}

/// An option under `strategy_options` that says nothing about what is published, such as a timeout.
fn is_option(path: &[&str]) -> bool {
    let known = ["push_sessions", "checkpoint_remote", "checkpoint_push_remote"];
    matches!(path, ["strategy_options", k, ..] if !known.contains(k) && path != ["strategy_options", "summarize", "enabled"])
}

/// `{"provider": "github", "repo": "owner/name"}`, and no address, which could hold a password.
fn is_store(v: &Value) -> bool {
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let Some(o) = v.as_object().filter(|o| o.len() == 2) else { return false };
    let repo = o.get("repo").and_then(Value::as_str).unwrap_or("");
    let provider = o.get("provider").and_then(Value::as_str).unwrap_or("");
    !provider.is_empty()
        && provider.chars().all(|c| c.is_ascii_lowercase())
        && repo.contains('/')
        && repo.split('/').all(|s| plain(s) && s != "." && s != "..")
}

/// An agent's name: `claude-code`.
fn is_name(s: &str) -> bool {
    s.len() <= 30 && s.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

struct Walk<'a> {
    remotes: &'a [&'a str],
    left: Vec<String>,
    stop: Vec<String>,
}

impl Walk<'_> {
    fn object(&mut self, at: &[&str], from: &Map<String, Value>) -> Map<String, Value> {
        let mut to = Map::new();
        for (k, v) in from {
            // Entire takes these two in any letter case.
            let lower = k.to_ascii_lowercase();
            let any_case = at.is_empty() && ["disable_session_intent", "overlap_check"].contains(&lower.as_str());
            let k = if any_case { &lower } else { k };
            let path = [at, &[k.as_str()]].concat();
            let group = matches!(
                path[..],
                ["strategy_options" | "summary_generation" | "redaction"]
                    | ["strategy_options", "summarize"]
                    | ["redaction", "pii" | "custom_redactions"]
                    | ["redaction", "pii", "custom_patterns"]
            );
            match v {
                Value::Object(o) if group => {
                    let inner = self.object(&path, o);
                    if !inner.is_empty() {
                        to.insert(k.clone(), inner.into());
                    }
                }
                v => match judge(&path, v, self.remotes) {
                    Key::Keep => _ = to.insert(k.clone(), v.clone()),
                    Key::Leave => self.left.push(path.join(".")),
                    Key::Stop => self.stop.push(path.join(".")),
                },
            }
        }
        to
    }
}

/// What of the person's settings (or why they can't be read) a worktree gets, and what the person
/// should know. `remotes` are the repository's.
fn reduced(from: Result<&str, &str>, own_rules: bool, remotes: &[&str]) -> (Map<String, Value>, Vec<String>) {
    let mut w = Walk { remotes, left: vec![], stop: vec![] };
    let mut to = match from.map(serde_json::from_str) {
        Ok(Ok(Value::Object(from))) => w.object(&[], &from),
        bad => {
            let why = bad.err().unwrap_or("isn't valid JSON");
            w.stop.push(format!("anything of your {FILE}, which {why}"));
            Map::new()
        }
    };
    if own_rules {
        w.stop.push(format!("your own rules in {RULES}"));
    }
    let mut notes = Vec::new();
    if !to.is_empty() {
        notes.push("your settings for Entire that hold publishing back apply here too".to_string());
    }
    if !w.left.is_empty() {
        notes.push(format!("your other settings for Entire stay in the main checkout: {}", w.left.join(", ")));
    }
    if !w.stop.is_empty() {
        let o = to.entry("strategy_options").or_insert_with(|| json!({}));
        o["push_sessions"] = false.into();
        notes.push(not_pushed(&format!("doesn't have {}", w.stop.join(", "))));
    }
    (to, notes)
}

/// All of the person's settings, for a project whose `copy` list names the file. `None` when they
/// can't be read.
fn whole(text: &str, own_rules: bool) -> Option<(Map<String, Value>, Vec<String>)> {
    let mut to: Map<String, Value> = serde_json::from_str(text).ok()?;
    let mut notes = vec![format!("all of your {FILE} is here too: this project's `copy` list names it")];
    if own_rules {
        let o = to.entry("strategy_options").or_insert_with(|| json!({})).as_object_mut()?;
        o.insert("push_sessions".into(), false.into());
        notes.push(not_pushed(&format!("may not have your own rules in {RULES}")));
    }
    Some((to, notes))
}

fn not_pushed(why: &str) -> String {
    format!(
        "Entire doesn't push sessions from this worktree, because it {why}. To push them anyway, remove `push_sessions` from its {FILE}"
    )
}

/// The person's file in the main checkout: `None` without one, and why when it can't be read.
/// Entire follows no link here either.
fn read(file: &Path) -> Option<Result<String, &'static str>> {
    match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Ok(m) if m.is_file() => {
            let text = std::fs::read(file).map_err(|_| "can't be read");
            Some(text.and_then(|t| String::from_utf8(t).map_err(|_| "isn't UTF-8 text")))
        }
        _ => Some(Err("isn't a file that can be read")),
    }
}

/// What a new worktree gets of the person's choices.
pub(super) struct Choices {
    settings: Map<String, Value>,
    notes: Vec<String>,
}

impl Choices {
    /// Those of the main checkout, when it has any. Nothing when Entire doesn't read the file:
    /// behind a link, or tracked by git.
    pub(super) fn of(repo: &Repo, cfg: &Config) -> Result<Option<Choices>> {
        let (file, rules) = (repo.main.join(FILE), repo.main.join(RULES));
        let text = read(&file);
        if repo.main.join(".entire").is_symlink() || text.is_none() && rules.symlink_metadata().is_err() {
            return Ok(None);
        }
        let lines = |args: &[&str]| git::try_read(&repo.main, args).context("reading your settings for Entire");
        let there = text.is_some();
        let tracked = there && !lines(&["ls-files", "--", FILE])?.trim().is_empty();
        // Rules git doesn't track, or that the person changed.
        let changed = ["status", "--porcelain", "--ignored=matching", "--untracked-files=all", "--", RULES];
        let own_rules = rules.symlink_metadata().is_ok() && !lines(&changed)?.trim().is_empty();
        let text = text.filter(|_| !tracked).unwrap_or_else(|| Ok("{}".to_string()));
        let remotes = lines(&["remote"])?;
        let remotes: Vec<&str> = remotes.lines().collect();
        let text = text.as_deref().map_err(|e| *e);
        let listed = there && !tracked && cfg.copy.as_ref().is_some_and(|p| local::matcher(p).is_match(FILE));
        let all = text.ok().filter(|_| listed).and_then(|t| whole(t, own_rules));
        let (settings, notes) = all.unwrap_or_else(|| reduced(text, own_rules, &remotes));
        Ok((!notes.is_empty()).then_some(Choices { settings, notes }))
    }

    /// Whether there is a file to write.
    pub(super) fn hold_back(&self) -> bool {
        !self.settings.is_empty()
    }

    /// Give them to the worktree at `path`, unless it has settings of its own. Returns notes.
    pub(super) fn give(&self, repo: &Repo, path: &Path) -> Result<Vec<String>> {
        let (dir, to) = (path.join(".entire"), path.join(FILE));
        if !self.hold_back() {
            return Ok(self.notes.clone());
        }
        ensure!(!dir.is_symlink(), ".entire is a link");
        // Settings of its own, or the branch's: Entire doesn't read a file that git tracks.
        if to.symlink_metadata().is_ok() || tracked(path) {
            return Ok(vec![]);
        }
        // So that nobody commits it: Entire's own .gitignore usually names it.
        if ensure_ignored(path).is_err() {
            image::exclude(&repo.common, "# gittem: a person's settings for Entire", &[FILE]);
            ensure_ignored(path)?;
        }
        std::fs::create_dir_all(&dir)?;
        let text = serde_json::to_string_pretty(&self.settings)? + "\n";
        let mut o = std::fs::File::options();
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        match o.write(true).create_new(true).open(&to) {
            // Written by someone else just now: theirs.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(vec![]),
            Err(e) => Err(e.into()),
            Ok(mut f) => {
                f.write_all(text.as_bytes()).inspect_err(|_| _ = std::fs::remove_file(&to))?;
                Ok(self.notes.clone())
            }
        }
    }
}

/// Whether the branch in the worktree at `path` has the file.
fn tracked(path: &Path) -> bool {
    git::run(path, &["ls-files", "--error-unmatch", "--", FILE]).is_ok()
}

/// Whether git leaves the file alone in the worktree at `path`.
pub(super) fn ensure_ignored(path: &Path) -> Result<()> {
    ensure!(git::run(path, &["check-ignore", "-q", "--", FILE]).is_ok() || tracked(path), "git doesn't ignore {FILE}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_holds_publishing_back_is_carried_on() {
        // The person's file, what a worktree gets, and a word from each note.
        let off = r#"{"strategy_options": {"push_sessions": false}}"#;
        let store = r#"{"strategy_options": {"checkpoint_remote": {"provider": "github", "repo": "ann/sessions"}}}"#;
        let cases: &[(&str, &str, &[&str])] = &[
            (off, off, &["apply here too"]),
            (store, store, &["apply here too"]),
            (
                r#"{"strategy_options": {"checkpoint_push_remote": "private"}}"#,
                r#"{"strategy_options": {"checkpoint_push_remote": "private"}}"#,
                &["apply here too"],
            ),
            (
                r#"{"enabled": false, "telemetry": false, "overlap_check": false, "disable_session_intent": true}"#,
                r#"{"enabled": false, "telemetry": false, "overlap_check": false, "disable_session_intent": true}"#,
                &["apply here too"],
            ),
            // What allows more than the committed settings stays behind, and nothing is written for it.
            (
                r#"{"enabled": true, "strategy_options": {"push_sessions": true}}"#,
                "{}",
                &["main checkout: enabled, strategy_options.push_sessions"],
            ),
            (
                r#"{"enabled": true, "strategy_options": {"push_sessions": false, "checkpoint_ref_list_timeout_seconds": 9}}"#,
                off,
                &["apply here too", "main checkout: enabled, strategy_options.checkpoint_ref_list_timeout_seconds"],
            ),
            // Permissions, and what can hold an agent's tokens.
            (
                r#"{"external_agents": true, "strategy_options": {"push_sessions": false},
                    "review_profiles": {"a": {"agents": {"b": {"config": {"settings": {"env": {"KEY": "k-123"}}}}}}}}"#,
                off,
                &["apply here too", "main checkout: external_agents, review_profiles"],
            ),
            // An address could hold a password; the sessions would go elsewhere without it.
            (
                r#"{"strategy_options": {"checkpoint_push_remote": "https://ann:k-123@example.com/s.git"}}"#,
                off,
                &["doesn't have strategy_options.checkpoint_push_remote"],
            ),
            (
                r#"{"strategy_options": {"checkpoint_remote": {"provider": "github", "repo": "https://k-123@example.com/a/b"}}}"#,
                off,
                &["doesn't have strategy_options.checkpoint_remote"],
            ),
            // A remote this repository doesn't have: another name, or something that isn't one.
            (
                r#"{"strategy_options": {"checkpoint_push_remote": "k-123"}}"#,
                off,
                &["doesn't have strategy_options.checkpoint_push_remote"],
            ),
            // No summary by a model either, and the provider a committed model needs.
            (
                r#"{"strategy_options": {"push_sessions": false, "summarize": {"enabled": false, "model": "m"}},
                    "summary_generation": {"provider": "codex", "model": "m"}, "commit_linking": "prompt"}"#,
                r#"{"strategy_options": {"push_sessions": false, "summarize": {"enabled": false}},
                    "summary_generation": {"provider": "codex"}, "commit_linking": "prompt"}"#,
                &["apply here too", "main checkout: strategy_options.summarize.model, summary_generation.model"],
            ),
            // Entire takes these in any letter case, and refuses a whole file for a key it doesn't know.
            (r#"{"Overlap_Check": false}"#, r#"{"overlap_check": false}"#, &["apply here too"]),
            (
                r#"{"redaction.pii.enabled": true, "strategy_options.push_sessions": false, "redaction": {"pii.enabled": true}}"#,
                off,
                &[
                    "main checkout: redaction.pii.enabled, strategy_options.push_sessions",
                    "doesn't have redaction.pii.enabled",
                ],
            ),
            (r#"{"checkpoints": {"primary": {"type": "other"}}}"#, off, &["doesn't have checkpoints"]),
            // Redaction: what hides more is kept, and nothing goes out when a filter isn't.
            (
                r#"{"redaction": {"drop_images": true, "pii": {"enabled": true, "email": false},
                    "custom_redactions": {"ticket": "ACME-[0-9]+", "old": ""}}}"#,
                r#"{"redaction": {"drop_images": true, "pii": {"enabled": true}, "custom_redactions": {"ticket": "ACME-[0-9]+"}}}"#,
                &["apply here too", "main checkout: redaction.pii.email, redaction.custom_redactions.old"],
            ),
            (
                r#"{"redaction": {"openai_privacy_filter": {"enabled": true, "command": "/opt/k-123"}}}"#,
                off,
                &["doesn't have redaction.openai_privacy_filter"],
            ),
            (r#"{"redaction": {"new_filter": true}}"#, off, &["doesn't have redaction.new_filter"]),
            // A type Entire would refuse, and no JSON at all.
            (r#"{"strategy_options": {"push_sessions": "no"}}"#, off, &["doesn't have strategy_options.push_sessions"]),
            (r#"{"strategy_options": {"push_sessions": false"#, off, &["isn't valid JSON"]),
            ("[]", off, &["isn't valid JSON"]),
            ("{}", "{}", &[]),
        ];
        for (from, want, said) in cases {
            let (to, notes) = reduced(Ok(from), false, &["origin", "private"]);
            assert_eq!(Value::Object(to), serde_json::from_str::<Value>(want).unwrap(), "{from}");
            assert_eq!(notes.len(), said.len(), "{from}: {notes:?}");
            for (n, w) in notes.iter().zip(*said) {
                assert!(n.contains(w), "{from}: {n}");
                assert!(!n.contains("k-123") && !n.contains("ACME"), "a value in a note: {n}");
            }
        }
        for (from, rules, said) in
            [(Ok("{}"), true, "your own rules"), (Err("can't be read"), false, "which can't be read")]
        {
            let (to, notes) = reduced(from, rules, &[]);
            assert_eq!(Value::Object(to), serde_json::from_str::<Value>(off).unwrap());
            assert!(notes[0].contains(said), "{notes:?}");
        }
    }
}
