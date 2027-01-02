//! Entire (<https://entire.com>) records agents' sessions and pushes them with the code. What a
//! person chose not to publish is in `.entire/settings.local.json`, which git doesn't track and
//! Entire reads per worktree: without it, a new worktree publishes as the committed settings say,
//! which can be to the code's own remote.
//!
//! A worktree gets the part that holds publishing back, never the file: the rest can have an
//! agent's tokens in it (`review_profiles`), and permissions that Entire takes from this file only
//! (`external_agents`). Where that part isn't enough, or can't be read, sessions aren't pushed.
//!
//! Keys and their meaning: `cmd/entire/cli/settings/settings.go` in github.com/entireio/cli at
//! c27c66674e4a814111f38ba00d74462b2935f0b9. Entire refuses a file with a key or type it doesn't
//! know, and then pushes as if there were none, so nothing unknown is ever written.

use std::path::Path;

use anyhow::{Result, ensure};
use serde_json::{Map, Value, json};

use super::{Repo, image};
use crate::git;

const FILE: &str = ".entire/settings.local.json";
/// Redaction rules can be files here; a person's own aren't tracked.
const RULES: &str = ".entire/redactors";

enum Key {
    /// Holds publishing back, or the committed settings aren't valid without it.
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
        // A committed model without the provider that is set here makes Entire refuse all settings.
        (["summary_generation", "provider" | "model"], Value::String(s)) if is_name(s) => Key::Keep,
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
        (["enabled" | "telemetry" | "overlap_check" | "disable_session_intent" | "commit_linking"], _)
        | (["strategy_options" | "summary_generation" | "redaction", ..], _)
            if !is_option(path) =>
        {
            Key::Stop
        }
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

/// An agent's or a model's name.
fn is_name(s: &str) -> bool {
    s.len() <= 100 && !s.contains("://") && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-/:[]".contains(c))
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
        notes.push(format!(
            "Entire doesn't push sessions from this worktree, because it doesn't have {}. To push them anyway, remove `push_sessions` from its {FILE}",
            w.stop.join(", ")
        ));
    }
    (to, notes)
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

/// Give the worktree at `path` the person's choices, if it has none of its own. Returns notes. An
/// error when it couldn't: what is pushed from there then follows the committed settings.
pub(super) fn carry(repo: &Repo, path: &Path) -> Result<Vec<String>> {
    let to = path.join(FILE);
    if to.symlink_metadata().is_ok() {
        return Ok(vec![]);
    }
    let listed = |args: &[&str]| git::read(&repo.main, args).is_some_and(|f| !f.trim().is_empty());
    // Rules git doesn't track, or that the person changed.
    let own_rules = repo.main.join(RULES).symlink_metadata().is_ok() && listed(&["ls-files", "-o", "-m", "--", RULES]);
    let text = match read(&repo.main.join(FILE)) {
        None if !own_rules => return Ok(vec![]),
        None => Ok("{}".to_string()),
        // Entire ignores a file that git tracks.
        Some(_) if listed(&["ls-files", "--", FILE]) => Ok("{}".to_string()),
        Some(t) => t,
    };
    let remotes = git::read(&repo.main, &["remote"]).unwrap_or_default();
    let remotes: Vec<&str> = remotes.lines().collect();
    let (settings, notes) = reduced(text.as_deref().map_err(|e| *e), own_rules, &remotes);
    if !settings.is_empty() {
        write(repo, path, &settings).map_err(|e| {
            anyhow::anyhow!(
                "the worktree at {} doesn't have your settings for Entire ({e}), so a push from it can publish agents' sessions. Before you push, run `entire configure --local --skip-push-sessions` there, or fix this and run `gm worktree setup`",
                path.display()
            )
        })?;
    }
    Ok(notes)
}

fn write(repo: &Repo, path: &Path, settings: &Map<String, Value>) -> Result<()> {
    let dir = path.join(".entire");
    ensure!(!dir.is_symlink(), ".entire is a link");
    // So that nobody commits it: Entire's own .gitignore usually names it.
    let ignored = || git::run(path, &["check-ignore", "-q", "--", FILE]).is_ok();
    if !ignored() {
        image::exclude(&repo.common, "# gittem: a person's settings for Entire", &[FILE]);
        ensure!(ignored(), "git doesn't ignore {FILE}");
    }
    let text = serde_json::to_string_pretty(settings)? + "\n";
    Ok(crate::files::write_private(&path.join(FILE), text.as_bytes())?)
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
                    "summary_generation": {"provider": "codex"}, "commit_linking": "prompt"}"#,
                r#"{"strategy_options": {"push_sessions": false, "summarize": {"enabled": false}},
                    "summary_generation": {"provider": "codex"}, "commit_linking": "prompt"}"#,
                &["apply here too", "main checkout: strategy_options.summarize.model"],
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
