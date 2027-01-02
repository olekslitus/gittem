//! Counts what agents did, with gittem and without it, once they have gone quiet, and keeps the
//! numbers next to the hub's state. See [`crate::stats`].

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::feedback::Kind;
use super::projects::Project;
use super::state::{Hub, SharedHub};
use crate::stats::compare::{Line, Verdict, Week, compare, weeks};
use crate::stats::{Arm, Row, Settings, Told, claude, key};
use crate::sysdetect::now_ms;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
/// An agent's file is read once nothing was added to it for this long.
const QUIET: u64 = HOUR;
/// Older files aren't read, and how long the numbers of one are kept.
const READ_DAYS: u64 = 60;
const KEEP_DAYS: u64 = 365;

#[derive(Serialize, Deserialize, Clone, Default)]
struct Kept {
    size: u64,
    #[serde(flatten)]
    row: Row,
}

#[derive(Default)]
struct Inner {
    rows: HashMap<String, Kept>,
    /// Files read, of how many, while it reads.
    reading: Option<(usize, usize)>,
    /// Someone turned it on: don't wait for the hour.
    now: bool,
}

pub struct Stats {
    file: Option<PathBuf>,
    inner: Mutex<Inner>,
    woken: Condvar,
    settings: Mutex<Option<(Instant, Settings)>>,
}

impl Stats {
    pub fn open(file: Option<PathBuf>) -> Stats {
        let read = file.as_ref().and_then(|f| std::fs::read(f).ok());
        let rows: Vec<Kept> = read.and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let rows = rows.into_iter().map(|k| (k.row.key.clone(), k)).collect();
        Stats {
            file,
            inner: Mutex::new(Inner { rows, ..Default::default() }),
            woken: Condvar::new(),
            settings: Mutex::new(None),
        }
    }

    /// The person's settings. A file with a mistake in it counts nothing and silences no hook.
    fn settings(&self) -> Settings {
        let mut s = self.settings.lock().unwrap();
        match &*s {
            Some((at, s)) if at.elapsed() < Duration::from_secs(10) => s.clone(),
            // A hub without a file of its own (tests) has no person.
            _ if self.file.is_none() => Settings::default(),
            _ => {
                let new = crate::stats::load(&crate::sysdetect::gittem_dir()).unwrap_or_default();
                *s = Some((Instant::now(), new.clone()));
                new
            }
        }
    }

    /// Whether the hooks only write down what they would say to this agent.
    pub fn held(&self, p: &Project, session: &str, subagent: Option<&str>) -> bool {
        let s = self.settings();
        !skipped(&s, p) && crate::stats::held(&s, session, subagent)
    }

    #[cfg(test)]
    pub fn set_for_test(&self, s: Settings) {
        *self.settings.lock().unwrap() = Some((Instant::now() + Duration::from_secs(60), s));
    }

    pub fn setting_changed(&self) {
        *self.settings.lock().unwrap() = None;
        self.inner.lock().unwrap().now = true;
        self.woken.notify_all();
    }

    /// Says what turning the count on or off did.
    pub fn turned(&self, s: &Settings) -> String {
        if s.collect { turned_on(s) } else { turned_off(s, !self.inner.lock().unwrap().rows.is_empty()) }
    }

    fn sleep(&self, most: Duration) {
        let g = self.inner.lock().unwrap();
        let (mut g, _) = self.woken.wait_timeout_while(g, most, |i| !i.now).unwrap();
        g.now = false;
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let mut rows: Vec<Kept> = self.inner.lock().unwrap().rows.values().cloned().collect();
        rows.sort_by(|a, b| (a.row.at, &a.row.key).cmp(&(b.row.at, &b.row.key)));
        let wrote = serde_json::to_vec(&rows).map_err(|e| e.to_string());
        if let Err(e) = wrote.and_then(|t| crate::files::write_private(f, &t).map_err(|e| e.to_string())) {
            tracing::warn!("couldn't keep the statistics in {}: {e}", f.display());
        }
    }

    /// Read the files of agents that went quiet since the last time.
    pub fn read(&self, hub: &Hub, folder: &Path) {
        let now = now_ms();
        let on = self.settings();
        let new: Vec<claude::File> = {
            let g = self.inner.lock().unwrap();
            claude::files(folder, now.saturating_sub(READ_DAYS * DAY))
                .into_iter()
                .filter(|f| {
                    f.changed + QUIET < now
                        && g.rows.get(&key(&f.session, f.subagent.as_deref())).is_none_or(|k| k.size != f.size)
                })
                .collect()
        };
        if new.is_empty() {
            return;
        }
        let ledger = self.file.as_ref().and_then(|f| f.parent()).map(ledger).unwrap_or_default();
        for (n, f) in new.iter().enumerate() {
            if !self.settings().collect {
                break;
            }
            self.inner.lock().unwrap().reading = Some((n, new.len()));
            let t = Instant::now();
            let told = ledger.get(&(f.session.clone(), f.subagent.clone()));
            let project = told
                .and_then(|(p, _)| p.clone())
                .or_else(|| project_of(hub, &claude::started_in(&f.path)?))
                .and_then(|p| hub.project(Some(&p)).ok());
            let Some(p) = project.filter(|p| !skipped(&on, p)) else { continue };
            let Ok((counts, model)) = claude::read(&f.path) else { continue };
            let mut told = told.map(|(_, t)| t.clone()).unwrap_or_default();
            let mut g = self.inner.lock().unwrap();
            let k = key(&f.session, f.subagent.as_deref());
            // The ledger forgets sooner than this does.
            if let Some(old) = g.rows.get(&k).filter(|o| o.row.told.asked > told.asked) {
                told = old.row.told.clone();
            }
            let arm = match (told.held, told.asked > 0 || counts.gittem) {
                (true, _) => Arm::Held,
                (false, true) => Arm::With,
                (false, false) => Arm::Without,
            };
            let row = Row {
                key: k.clone(),
                project: p.id.clone(),
                agent: "Claude Code".into(),
                model,
                at: f.changed,
                arm,
                counts,
                told,
            };
            g.rows.insert(k, Kept { size: f.size, row });
            drop(g);
            // Half the time at most: nobody waits for this.
            std::thread::sleep(t.elapsed().min(Duration::from_secs(5)));
        }
        let mut g = self.inner.lock().unwrap();
        g.reading = None;
        g.rows.retain(|_, k| k.row.at + KEEP_DAYS * DAY > now);
        drop(g);
        self.save();
        hub.emit("stats", &json!({}));
    }

    pub fn view(&self, hub: &Hub, project: Option<&str>, days: u32) -> Value {
        let since = now_ms().saturating_sub(u64::from(days) * DAY);
        let (rows, reading) = {
            let g = self.inner.lock().unwrap();
            let of = |r: &Row| r.at >= since && project.is_none_or(|p| r.project == p);
            (g.rows.values().map(|k| &k.row).filter(|r| of(r)).cloned().collect::<Vec<Row>>(), g.reading)
        };
        let rows: Vec<&Row> = rows.iter().collect();
        let n = |arm: Arm| rows.iter().filter(|r| r.arm == arm && r.counts_here()).count();
        let mut said = Vec::new();
        for r in hub.feedback.list(project, |r| r.kind != Kind::Request) {
            said.extend(r.said.iter().filter(|s| s.at >= since).map(|s| (s.at, r.kind == Kind::Helpful)));
        }
        let error = crate::stats::load(&crate::sysdetect::gittem_dir()).err();
        let v = View {
            settings: self.settings(),
            days,
            short: rows.iter().filter(|r| !r.counts_here()).count(),
            agents: (n(Arm::With), n(Arm::Held), n(Arm::Without)),
            held: (n(Arm::Held) > 0).then(|| compare(&rows, Arm::Held)),
            without: (n(Arm::Without) > 0).then(|| compare(&rows, Arm::Without)),
            weeks: weeks(&rows, &said),
            reading,
            error,
        };
        json!({
            "collect": v.settings.collect,
            "hold_back": v.settings.hold_back,
            "days": days,
            "agents": { "with": v.agents.0, "held": v.agents.1, "without": v.agents.2, "short": v.short },
            "reading": v.reading.map(|(done, of)| json!({ "done": done, "of": of })),
            "held": v.held,
            "without": v.without,
            "weeks": v.weeks,
            "error": v.error,
            "text": v.text(),
        })
    }
}

struct View {
    settings: Settings,
    days: u32,
    short: usize,
    agents: (usize, usize, usize),
    held: Option<Vec<Line>>,
    without: Option<Vec<Line>>,
    weeks: Vec<Week>,
    reading: Option<(usize, usize)>,
    error: Option<String>,
}

fn number(v: Option<f64>) -> String {
    match v {
        None => "-".into(),
        Some(v) if v >= 100.0 => format!("{v:.0}"),
        Some(v) if v >= 10.0 => format!("{v:.1}"),
        Some(v) => format!("{v:.2}"),
    }
}

fn table(out: &mut String, lines: &[Line], other: &str) {
    out.push_str(&format!("{:<44} {:>9} {:>9}\n", "(less is better)", "with", other));
    for l in lines {
        let verdict = match l.verdict {
            Verdict::Better => "better with gittem",
            Verdict::Worse => "worse with gittem",
            Verdict::NoDifference => "no difference found",
            Verdict::TooFew => "too few to say",
        };
        out.push_str(&format!("{:<44} {:>9} {:>9}  {verdict}\n", l.label, number(l.with), number(l.other)));
    }
}

impl View {
    fn text(&self) -> String {
        let (with, held, without) = self.agents;
        let mut out = String::new();
        if let Some(e) = &self.error {
            out.push_str(&format!("{e}: nothing is counted until that is fixed\n"));
        }
        if !self.settings.collect {
            out.push_str(
                "Not counting. `gm stats on` counts how agents' work goes: numbers only, kept on this machine.\n",
            );
        }
        if let Some((done, of)) = self.reading {
            out.push_str(&format!("Reading agents' files: {done} of {of}.\n"));
        }
        if with + held + without == 0 {
            if self.settings.collect && self.reading.is_none() {
                out.push_str(&format!(
                    "Counting is on, for {}, but no agent of the last {} days is counted yet. An agent is counted an hour after its last action. Only Claude Code's files are read so far.\n",
                    counted_projects(&self.settings),
                    self.days
                ));
            }
            if self.short > 0 {
                out.push_str(&format!("{} with under 20 tool calls are left out.\n", self.short));
            }
            return out;
        }
        out.push_str(&format!("Last {} days: {with} agents with gittem, {without} without it", self.days));
        if held > 0 || self.settings.hold_back > 0 {
            out.push_str(&format!(", {held} with its hooks silent"));
        }
        out.push_str(&format!(". A subagent counts as one. {} with under 20 tool calls are left out.\n", self.short));
        if let Some(l) = &self.held {
            out.push_str("\nHooks on, or silent (chosen by chance, so a difference is gittem's):\n");
            table(&mut out, l, "silent");
        }
        if let Some(l) = &self.without {
            out.push_str("\nWith gittem, or without it (other times, tasks and models too, so only a hint):\n");
            table(&mut out, l, "without");
        }
        if !self.weeks.is_empty() {
            out.push_str("\nBy week, with gittem:\n");
            out.push_str("week of       agents  tokens given  ms a hook  its tools failed  failed/100  reread/100  complaints  helped\n");
            for w in &self.weeks {
                let failed = format!("{} of {}", w.gittem_failed, w.gittem_calls);
                out.push_str(&format!(
                    "{:<11} {:>8} {:>13.0} {:>10.0} {:>17} {:>11} {:>11} {:>11} {:>7}\n",
                    w.from,
                    w.agents,
                    w.tokens,
                    w.ms,
                    failed,
                    number(w.failed),
                    number(w.rereads),
                    w.complaints,
                    w.helped
                ));
            }
        }
        out
    }
}

fn counted_projects(s: &Settings) -> String {
    match s.skip.join(", ") {
        none if none.is_empty() => "every project of this hub".into(),
        names => format!("every project of this hub except {names}"),
    }
}

/// What turning the count on does, for the person who did.
fn turned_on(s: &Settings) -> String {
    let held = match s.hold_back {
        0 => "The hooks can stay silent for a share of agents picked by chance, the only fair way to see whether gittem helps: gm stats on --hold-back 10".to_string(),
        n => format!("The hooks stay silent for {n}% of agents, picked by chance, to compare fairly."),
    };
    format!(
        "Counting is on, for {}. Numbers only, kept on this machine.\nReading the files your agents still have, up to {READ_DAYS} days back. See the result in a few minutes: gm stats\n{held}\n",
        counted_projects(s)
    )
}

fn turned_off(s: &Settings, counted: bool) -> String {
    let mut out = String::from("Counting has stopped.");
    out.push_str(if counted { " What was counted stays: gm stats" } else { " Nothing was counted." });
    if s.hold_back > 0 {
        out.push_str("\nThe hooks speak to every agent again.");
    }
    out.push('\n');
    out
}

fn skipped(s: &Settings, p: &Project) -> bool {
    s.skip.iter().any(|s| *s == p.name || *s == p.id)
}

/// The project an agent worked in, by the folder it started in. A worktree that is gone still has
/// its repository's name in its path.
fn project_of(hub: &Hub, dir: &Path) -> Option<String> {
    if let Some((p, _)) = super::context::checkout(hub, &dir.display().to_string()) {
        return Some(p.id.clone());
    }
    if dir.exists() {
        return None;
    }
    let all = hub.projects();
    let named = all.iter().filter(|p| p.path.file_name().is_some_and(|n| dir.iter().any(|c| c == n)));
    let mut named = named.map(|p| p.id.clone());
    named.next().filter(|_| named.next().is_none())
}

/// A session, and the subagent of it.
type Agent = (String, Option<String>);

/// What the hooks' ledger says of each agent: its project, and what it was given.
fn ledger(dir: &Path) -> HashMap<Agent, (Option<String>, Told)> {
    #[derive(Deserialize)]
    struct Entry {
        session: Option<String>,
        #[serde(default)]
        subagent: Option<String>,
        project: Option<String>,
        #[serde(default)]
        items: Vec<serde::de::IgnoredAny>,
        #[serde(default)]
        chars: u64,
        #[serde(default)]
        ms: u64,
        #[serde(default)]
        held: bool,
    }
    let mut out: HashMap<Agent, (Option<String>, Told, u32)> = HashMap::new();
    for name in ["context-ledger.1.jsonl", "context-ledger.jsonl"] {
        let Ok(f) = std::fs::File::open(dir.join(name)) else { continue };
        for l in BufReader::new(f).lines().map_while(Result::ok) {
            let Ok(e) = serde_json::from_str::<Entry>(&l) else { continue };
            let Some(s) = e.session.filter(|s| !s.is_empty()) else { continue };
            let (project, t, held) = out.entry((s, e.subagent)).or_default();
            *project = project.take().or(e.project);
            t.asked += 1;
            t.items += e.items.len() as u32;
            t.tokens += e.chars / 4;
            t.ms += e.ms;
            *held += u32::from(e.held);
        }
    }
    let silent = |t: Told, held: u32| Told { held: held * 2 > t.asked, ..t };
    out.into_iter().map(|(s, (p, t, held))| (s, (p, silent(t, held)))).collect()
}

pub fn spawn(hub: SharedHub) {
    let run = move || {
        // The first minutes of a hub are for its index.
        hub.stats.sleep(Duration::from_secs(120));
        loop {
            if hub.stats.settings().collect
                && let Some(f) = claude::folder()
            {
                hub.stats.read(&hub, &f);
            }
            hub.stats.sleep(Duration::from_secs(3600));
        }
    };
    std::thread::Builder::new().name("gm-stats".into()).spawn(run).ok();
}

#[cfg(test)]
mod tests;
