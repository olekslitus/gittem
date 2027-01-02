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

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::{Repo, image};
use crate::git;

const FILE: &str = ".entire/settings.local.json";
/// Redaction rules of the person's own can be files here.
const RULES: &str = ".entire/redactors";

enum Key {
    /// Holds publishing back.
    Keep,
    /// Allows more than without it, or has nothing to do with it.
    Leave,
    /// Holds publishing back in a way that can't be carried on.
    Stop,
}

fn judge(key: &str, v: &Value) -> Key {
    let flag = |keep: bool| if keep { Key::Keep } else { Key::Leave };
    let pattern = ["redaction.custom_redactions.", "redaction.pii.custom_patterns."].iter().any(|p| key.starts_with(p));
    match (key, v) {
        ("enabled" | "telemetry" | "overlap_check" | "strategy_options.push_sessions", Value::Bool(b)) => flag(!b),
        ("disable_session_intent" | "redaction.drop_images" | "redaction.pii.enabled", Value::Bool(b)) => flag(*b),
        (
            "redaction.pii.email" | "redaction.pii.phone" | "redaction.pii.address" | "redaction.pii.ip",
            Value::Bool(b),
        ) => flag(*b),
        ("redaction.externalize_images", Value::Bool(_)) => Key::Leave,
        ("redaction.images", Value::String(s)) if s == "drop" => Key::Keep,
        ("redaction.images", Value::String(s)) if s == "inline" || s == "externalize" => Key::Leave,
        // An empty pattern turns off a committed one.
        (_, Value::String(s)) if pattern => flag(!s.is_empty()),
        ("strategy_options.checkpoint_remote", v) if is_store(v) => Key::Keep,
        ("strategy_options.checkpoint_push_remote", Value::String(s)) if is_remote_name(s) => Key::Keep,
        // Entire reads these two from the committed file only.
        ("redaction.betterleaks" | "redaction.goredact", _) => Key::Leave,
        ("enabled" | "strategy_options" | "redaction", _) => Key::Stop,
        (
            "strategy_options.push_sessions"
            | "strategy_options.checkpoint_remote"
            | "strategy_options.checkpoint_push_remote",
            _,
        ) => Key::Stop,
        // Another way to store sessions, with options of its own: they may go somewhere else.
        ("checkpoints", _) => Key::Stop,
        (k, _) if k.starts_with("redaction.") => Key::Stop,
        _ => Key::Leave,
    }
}

/// `{"provider": "github", "repo": "owner/name"}`, and no address, which could hold a password.
fn is_store(v: &Value) -> bool {
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let Some(o) = v.as_object().filter(|o| o.len() == 2) else { return false };
    let repo = o.get("repo").and_then(Value::as_str).unwrap_or("");
    o.get("provider").and_then(Value::as_str).is_some_and(plain)
        && repo.contains('/')
        && repo.split('/').all(|s| plain(s) && s != "." && s != "..")
}

/// A name from `git remote`, not an address.
fn is_remote_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c)) && !s.starts_with(['-', '/'])
}

/// What of the person's settings a worktree gets, and what the person should know.
fn reduced(text: &str, own_rules: bool) -> (Map<String, Value>, Vec<String>) {
    fn walk(at: &str, from: &Map<String, Value>, left: &mut Vec<String>, stop: &mut Vec<String>) -> Map<String, Value> {
        let mut to = Map::new();
        for (k, v) in from {
            let key = format!("{at}{k}");
            let group = matches!(
                key.as_str(),
                "strategy_options"
                    | "redaction"
                    | "redaction.pii"
                    | "redaction.custom_redactions"
                    | "redaction.pii.custom_patterns"
            );
            match v {
                Value::Object(o) if group => {
                    let inner = walk(&format!("{key}."), o, left, stop);
                    if !inner.is_empty() {
                        to.insert(k.clone(), inner.into());
                    }
                }
                v => match judge(&key, v) {
                    Key::Keep => _ = to.insert(k.clone(), v.clone()),
                    Key::Leave => left.push(key),
                    Key::Stop => stop.push(key),
                },
            }
        }
        to
    }
    let (mut left, mut stop) = (Vec::new(), Vec::new());
    let mut to = match serde_json::from_str(text) {
        Ok(Value::Object(from)) => walk("", &from, &mut left, &mut stop),
        _ => {
            stop.push(format!("anything of {FILE}, which isn't valid JSON"));
            Map::new()
        }
    };
    if own_rules {
        stop.push(format!("your own rules in {RULES}"));
    }
    let mut notes = Vec::new();
    if !to.is_empty() {
        notes.push("your settings for Entire that hold publishing back apply here too".to_string());
    }
    if !left.is_empty() {
        notes.push(format!("your other settings for Entire stay in the main checkout: {}", left.join(", ")));
    }
    if !stop.is_empty() {
        let o = to.entry("strategy_options").or_insert_with(|| json!({}));
        o["push_sessions"] = false.into();
        notes.push(format!(
            "Entire doesn't push sessions from this worktree, because it doesn't have {}. To push them anyway, remove `push_sessions` from its {FILE}",
            stop.join(", ")
        ));
    }
    (to, notes)
}

/// Whether the main checkout has redaction rules the worktree doesn't.
fn has_own_rules(main: &Path, path: &Path) -> bool {
    let mut dirs = vec![main.join(RULES)];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                dirs.push(p);
            } else if p.strip_prefix(main).is_ok_and(|rel| !path.join(rel).exists()) {
                return true;
            }
        }
    }
    false
}

/// Give the worktree at `path` the person's choices, if it has none of its own. Returns notes.
pub(super) fn carry(repo: &Repo, path: &Path) -> Vec<String> {
    let (from, to) = (repo.main.join(FILE), path.join(FILE));
    if to.symlink_metadata().is_ok() {
        return vec![];
    }
    let text = match std::fs::read(&from) {
        Ok(t) => String::from_utf8_lossy(&t).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
        Err(_) => String::new(),
    };
    // Entire ignores a file that git tracks.
    if git::read_trimmed(&repo.main, &["ls-files", "--", FILE]).is_some_and(|f| !f.is_empty()) {
        return vec![];
    }
    let (settings, mut notes) = reduced(&text, has_own_rules(&repo.main, path));
    if settings.is_empty() {
        return notes;
    }
    if let Err(e) = write(repo, path, &to, &settings) {
        notes = vec![format!(
            "your settings for Entire couldn't be copied ({e}): run `entire configure --local --skip-push-sessions` here before you push, or it publishes sessions as the committed settings say"
        )];
    }
    notes
}

fn write(repo: &Repo, path: &Path, to: &Path, settings: &Map<String, Value>) -> std::io::Result<()> {
    let dir = path.join(".entire");
    std::fs::create_dir_all(&dir)?;
    if dir.symlink_metadata()?.is_symlink() {
        return Err(std::io::Error::other(".entire is a link"));
    }
    // So that nobody commits it: Entire's own .gitignore usually names it.
    if git::read(path, &["check-ignore", "-q", "--", FILE]).is_none() {
        image::exclude(&repo.common, "# gittem: a person's settings for Entire", &[FILE]);
    }
    let mut f = std::fs::File::options().write(true).create_new(true).open(to)?;
    f.write_all(serde_json::to_string_pretty(settings)?.as_bytes())?;
    f.write_all(b"\n")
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
            let (to, notes) = reduced(from, false);
            assert_eq!(Value::Object(to), serde_json::from_str::<Value>(want).unwrap(), "{from}");
            assert_eq!(notes.len(), said.len(), "{from}: {notes:?}");
            for (n, w) in notes.iter().zip(*said) {
                assert!(n.contains(w), "{from}: {n}");
                assert!(!n.contains("k-123") && !n.contains("ACME"), "a value in a note: {n}");
            }
        }
        let (to, notes) = reduced("{}", true);
        assert_eq!(Value::Object(to), serde_json::from_str::<Value>(off).unwrap());
        assert!(notes[0].contains("your own rules"), "{notes:?}");
    }
}
