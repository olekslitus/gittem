//! Whether gittem helps: how agents' work went with it and without it, in numbers. What is
//! counted is one agent: a session's own, or a subagent, which starts knowing nothing of it.
//!
//! Off until a person turns it on (`[stats]` in their own gittem.toml). Read from the files the
//! agents keep of their sessions; only counts are kept, on this machine, and nothing is sent.
//! Tasks differ in more than gittem, so the only fair comparison is with agents its hooks were
//! kept silent for, chosen by chance (`hold_back`).

pub mod claude;
pub mod compare;

use std::path::Path;

use serde::{Deserialize, Serialize};

/// `[stats]` in the person's gittem.toml.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub collect: bool,
    /// The share of agents, in percent, for which the hooks only write down what they would say.
    pub hold_back: u8,
    /// Projects left out, by name.
    pub skip: Vec<String>,
}

/// Past this many percent, too many agents would go without.
pub const MOST_HELD: u8 = 50;

pub fn load(home: &Path) -> Result<Settings, String> {
    let s: Settings = match crate::config::user(home, crate::config::Section::Stats)? {
        Some(t) if !t.trim().is_empty() => {
            crate::config::yaml(&t).map_err(|e| format!("{}: [stats]: {e}", crate::config::USER))?
        }
        _ => Settings::default(),
    };
    if s.hold_back > MOST_HELD {
        return Err(format!("{}: [stats]: hold_back is {MOST_HELD} at most", crate::config::USER));
    }
    Ok(s)
}

/// Writes what is given to the person's file, and leaves the rest of it as it is.
pub fn set(home: &Path, collect: Option<bool>, hold_back: Option<u8>) -> Result<Settings, String> {
    // A file with a mistake in it is the person's to fix first.
    load(home)?;
    if hold_back.is_some_and(|h| h > MOST_HELD) {
        return Err(format!("hold_back is a share in percent, {MOST_HELD} at most"));
    }
    crate::config::edit_user(home, |doc| {
        let t = doc.entry("stats").or_insert_with(toml_edit::table);
        let mut put = |key: &str, mut new: toml_edit::Value| {
            if let Some(old) = t.get(key).and_then(|m| m.as_value()) {
                *new.decor_mut() = old.decor().clone();
            }
            t[key] = toml_edit::Item::Value(new);
        };
        if let Some(c) = collect {
            put("collect", c.into());
        }
        if let Some(h) = hold_back {
            put("hold_back", i64::from(h).into());
        }
    })?;
    load(home)
}

/// Whether the hooks stay silent for this agent: a session's own, or a subagent of it. The same
/// answer each time it is asked.
pub fn held(s: &Settings, session: &str, subagent: Option<&str>) -> bool {
    let h = hash(session, subagent);
    let at = u64::from_le_bytes(h.as_bytes()[..8].try_into().expect("a hash has 32 bytes"));
    s.collect && at % 100 < u64::from(s.hold_back)
}

fn hash(session: &str, subagent: Option<&str>) -> blake3::Hash {
    blake3::hash(format!("{session}/{}", subagent.unwrap_or("")).as_bytes())
}

/// Stands for an agent in what is kept.
pub fn key(session: &str, subagent: Option<&str>) -> String {
    hash(session, subagent).to_hex()[..16].to_string()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    /// gittem was there.
    With,
    /// Its hooks were kept silent; its tools were there.
    Held,
    /// No trace of gittem.
    #[default]
    Without,
}

/// What an agent's file says of its work, in numbers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub calls: u32,
    pub failed: u32,
    pub searches: u32,
    /// Reads of the same part of a file, unchanged by the agent since it read it.
    pub rereads: u32,
    pub edits: u32,
    pub edits_failed: u32,
    /// The same question to GitHub about CI, asked again.
    pub polls: u32,
    pub commits: u32,
    /// Merges and rebases that stopped at a conflict.
    pub conflicts: u32,
    /// Times the person stopped the agent.
    pub stopped: u32,
    pub minutes: f64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub gittem_calls: u32,
    pub gittem_failed: u32,
    /// Something of gittem's was seen in its work.
    pub gittem: bool,
}

/// What gittem's own ledger says of an agent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    pub asked: u32,
    pub items: u32,
    pub tokens: u64,
    pub ms: u64,
    pub held: bool,
}

/// One agent, as it is kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub key: String,
    pub project: String,
    pub agent: String,
    pub model: String,
    /// When it last did something, ms.
    pub at: u64,
    pub arm: Arm,
    #[serde(flatten)]
    pub counts: Counts,
    pub told: Told,
}

impl Row {
    /// Shorter ones say little about how an agent works.
    pub fn counts_here(&self) -> bool {
        self.counts.calls >= 20
    }
}

/// Something that is better when it is less.
pub struct Measure {
    pub key: &'static str,
    pub label: &'static str,
    pub of: fn(&Counts) -> Option<f64>,
}

fn per(n: f64, of: u32, times: f64, least: u32) -> Option<f64> {
    (of >= least).then(|| n * times / f64::from(of))
}

pub const MEASURES: &[Measure] = &[
    Measure {
        key: "failed",
        label: "Failed tool calls, per 100 calls",
        of: |c| per(f64::from(c.failed), c.calls, 100.0, 1),
    },
    Measure {
        key: "edits_failed",
        label: "Failed edits, per 100 edits",
        of: |c| per(f64::from(c.edits_failed), c.edits, 100.0, 5),
    },
    Measure {
        key: "rereads",
        label: "Files read again unchanged, per 100 calls",
        of: |c| per(f64::from(c.rereads), c.calls, 100.0, 1),
    },
    Measure {
        key: "searches",
        label: "Text searches, per 100 calls",
        of: |c| per(f64::from(c.searches), c.calls, 100.0, 1),
    },
    Measure {
        key: "polls",
        label: "GitHub asked again about CI, per 100 calls",
        of: |c| per(f64::from(c.polls), c.calls, 100.0, 1),
    },
    Measure {
        key: "conflicts",
        label: "Merge conflicts, per 10 commits",
        of: |c| per(f64::from(c.conflicts), c.commits, 10.0, 1),
    },
    Measure {
        key: "stopped",
        label: "Times you stopped the agent, per 100 calls",
        of: |c| per(f64::from(c.stopped), c.calls, 100.0, 1),
    },
    Measure { key: "minutes", label: "Minutes of work, per commit", of: |c| per(c.minutes, c.commits, 1.0, 1) },
    Measure {
        key: "tokens_out",
        label: "Tokens written, per commit",
        of: |c| per(c.tokens_out as f64, c.commits, 1.0, 1),
    },
];

#[cfg(test)]
mod tests;
