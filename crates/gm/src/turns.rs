//! Heavy work in turn: builds and test suites that each want the whole machine finish sooner one
//! after the other than all at once. One queue per machine, shared by every agent and person on
//! it, kept as files in gittem's data dir so that it works without a hub: each job holds the lock
//! on its ticket, so one that crashed or was killed gives up its turn at once.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::sysdetect::now_ms;

mod known;

pub use known::{Heavy, estimate, heavy, listed, record};

/// Set for what runs in a turn: heavy work it starts belongs to the same turn. Waiting for one of
/// its own would never end.
pub const IN_TURN: &str = "GITTEM_TURN";
const EVERY: Duration = Duration::from_millis(250);
/// With fewer cores for each, test suites run into their time limits: on 22, two of Vitest at once
/// failed as four did, and one at a time passed (docs/guide/heavy-work.md).
const CORES_EACH: u32 = 24;

/// What the work needs most of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Cpu,
    /// Never two of these at once, however many turns the machine has.
    Memory,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Cpu => "cpu",
            Kind::Memory => "memory",
        }
    }
}

/// A job that has its turn or waits for it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Job {
    #[serde(default)]
    pub number: u64,
    pub command: String,
    pub cwd: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    pub since: u64,
    /// When its turn came.
    #[serde(default)]
    pub started: Option<u64>,
    /// How long it took before, ms.
    #[serde(default)]
    pub expected: Option<u64>,
}

impl Job {
    pub fn new(command: &str, cwd: &Path, kind: Kind, agent: Option<String>) -> Job {
        Job {
            command: known::shown(command),
            cwd: cwd.display().to_string(),
            agent,
            kind,
            since: now_ms(),
            expected: estimate(&dir(), cwd, command),
            ..Job::default()
        }
    }

    /// "`cargo build` in shop, for 2 min".
    fn said(&self, now: u64) -> String {
        let place = Path::new(&self.cwd).file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        let command: String = crate::text::visible(&self.command).chars().take(60).collect();
        format!("`{command}` in {place}, for {}", span(now.saturating_sub(self.started.unwrap_or(now))))
    }
}

pub fn dir() -> PathBuf {
    crate::sysdetect::gittem_dir().join("turns")
}

/// How many heavy jobs run at once here: `heavy_at_once` of the person's `[resources]`, else by
/// the machine's cores. 0: nothing waits.
pub fn at_once() -> usize {
    let set = crate::resources::load_config(&crate::sysdetect::gittem_dir()).ok().and_then(|c| c.heavy_at_once);
    set.unwrap_or_else(|| for_cores(crate::machine::overload::cores()))
}

fn for_cores(n: u32) -> usize {
    (n / CORES_EACH).max(1) as usize
}

fn span(ms: u64) -> String {
    match ms / 1000 {
        s @ 0..=89 => format!("{s} s"),
        s => format!("{} min", (s + 30) / 60),
    }
}

/// Every job that has a ticket, in order. The tickets of jobs that ended without giving them
/// back are removed. Call with the queue locked.
fn scan(dir: &Path) -> Vec<Job> {
    let mut jobs = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "ticket") {
            continue;
        }
        let Ok(mut f) = File::open(&p) else { continue };
        if crate::flock::take(&f, true, false) {
            // Nobody holds it.
            let _ = std::fs::remove_file(&p);
            continue;
        }
        let mut text = String::new();
        if f.read_to_string(&mut text).is_ok()
            && let Ok(j) = serde_json::from_str::<Job>(&text)
        {
            jobs.push(j);
        }
    }
    jobs.sort_by_key(|j: &Job| j.number);
    jobs
}

fn locked(dir: &Path) -> Result<crate::flock::Lock> {
    crate::flock::lock(&dir.join("queue.lock"), true, true)
        .with_context(|| format!("couldn't lock the queue in {}", dir.display()))
}

/// The jobs whose turn it is now: those that run, then the first that wait and fit.
fn chosen(jobs: &[Job], at_once: usize) -> Vec<u64> {
    let mut on: Vec<&Job> = jobs.iter().filter(|j| j.started.is_some()).collect();
    for j in jobs.iter().filter(|j| j.started.is_none()) {
        let alone = j.kind == Kind::Memory && on.iter().any(|o| o.kind == Kind::Memory);
        if on.len() < at_once && !alone {
            on.push(j);
        }
    }
    on.iter().map(|j| j.number).collect()
}

/// About how long until job `number` starts, when every job before it has run before.
fn wait_for(jobs: &[Job], number: u64, at_once: usize, now: u64) -> Option<u64> {
    let mut free: Vec<u64> = vec![];
    for j in jobs.iter().filter(|j| j.started.is_some()) {
        free.push(j.expected?.saturating_sub(now.saturating_sub(j.started?)));
    }
    free.resize(free.len().max(at_once.max(1)), 0);
    for j in jobs.iter().filter(|j| j.started.is_none() && j.number < number) {
        free.sort_unstable();
        free[0] += j.expected?;
    }
    free.into_iter().min()
}

/// The queue of this machine, for people and agents to read.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub at_once: usize,
    pub running: Vec<Job>,
    pub waiting: Vec<Job>,
    pub text: String,
}

pub fn view(dir: &Path, at_once: usize) -> View {
    let jobs = if dir.is_dir() { locked(dir).map(|_l| scan(dir)).unwrap_or_default() } else { vec![] };
    let now = now_ms();
    let (running, waiting): (Vec<Job>, Vec<Job>) = jobs.iter().cloned().partition(|j| j.started.is_some());
    let mut text = match at_once {
        0 => "Heavy work doesn't wait for its turn on this machine (`heavy_at_once = 0`).\n".to_string(),
        n => format!("Heavy jobs at once on this machine: {n}.\n"),
    };
    if jobs.is_empty() {
        text.push_str("None runs or waits.\n");
    }
    for j in &running {
        text.push_str(&format!("running: {}\n", j.said(now)));
    }
    for (i, j) in waiting.iter().enumerate() {
        let about = wait_for(&jobs, j.number, at_once, now).map(|ms| format!(", starts in about {}", span(ms)));
        let command = crate::text::visible(&j.command);
        text.push_str(&format!("waiting, {} in line: `{command}` in {}{}\n", i + 1, j.cwd, about.unwrap_or_default()));
    }
    View { at_once, running, waiting, text }
}

/// A place in the queue, given up when dropped or when the process ends.
pub struct Ticket {
    dir: PathBuf,
    path: PathBuf,
    file: File,
    job: Job,
}

impl Ticket {
    pub fn take(dir: &Path, mut job: Job) -> Result<Ticket> {
        std::fs::create_dir_all(dir)?;
        let _queue = locked(dir)?;
        job.number = scan(dir).last().map_or(1, |j| j.number + 1);
        let path = dir.join(format!("{}.ticket", job.number));
        let mut file = File::options().create(true).truncate(true).write(true).open(&path)?;
        crate::flock::take(&file, true, false);
        file.write_all(&serde_json::to_vec(&job)?)?;
        Ok(Ticket { dir: dir.into(), path, file, job })
    }

    /// Starts the job if its turn has come; else says what it waits for.
    fn ask(&mut self, at_once: usize) -> Result<Option<String>> {
        let _queue = locked(&self.dir)?;
        let jobs = scan(&self.dir);
        if at_once == 0 || chosen(&jobs, at_once).contains(&self.job.number) {
            self.job.started = Some(now_ms());
            // In place: the lock is the file's, and nobody reads it without the queue's.
            self.file.seek(SeekFrom::Start(0))?;
            self.file.set_len(0)?;
            self.file.write_all(&serde_json::to_vec(&self.job)?)?;
            return Ok(None);
        }
        let now = now_ms();
        let on: Vec<String> = jobs.iter().filter(|j| j.started.is_some()).map(|j| j.said(now)).collect();
        let ahead = jobs.iter().filter(|j| j.started.is_none() && j.number < self.job.number).count();
        let mut said =
            format!("waiting for a turn: {}", if on.is_empty() { "others are first".into() } else { on.join("; ") });
        if ahead > 0 {
            said.push_str(&format!("; {ahead} more before this one"));
        }
        if let Some(ms) = wait_for(&jobs, self.job.number, at_once, now) {
            said.push_str(&format!("; about {} to go", span(ms)));
        }
        Ok(Some(said))
    }

    /// Waits for the turn. `say` gets what it waits for, at first and when a job before it ends.
    pub fn wait(&mut self, at_once: usize, mut say: impl FnMut(&str)) -> Result<()> {
        let mut before = None;
        loop {
            let Some(text) = self.ask(at_once)? else {
                if before.is_some() {
                    say(&format!("its turn, after {}", span(now_ms().saturating_sub(self.job.since))));
                }
                return Ok(());
            };
            let here = {
                let _queue = locked(&self.dir)?;
                scan(&self.dir).iter().filter(|j| j.number < self.job.number).map(|j| j.number).collect::<Vec<_>>()
            };
            if before.as_ref() != Some(&here) {
                say(&text);
                before = Some(here);
            }
            std::thread::sleep(EVERY);
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let _queue = locked(&self.dir);
        let _ = std::fs::remove_file(&self.path);
        crate::flock::release(&self.file);
    }
}

/// A turn for `command`, waited for; None when it needs none: it runs in another's already, or
/// this machine has no queue.
pub fn turn(command: &str, cwd: &Path, kind: Kind, say: impl FnMut(&str)) -> Result<Option<Ticket>> {
    let n = at_once();
    if n == 0 || std::env::var_os(IN_TURN).is_some_and(|v| !v.is_empty()) {
        return Ok(None);
    }
    let mut t = Ticket::take(&dir(), Job::new(command, cwd, kind, crate::secrets::detect_agent()))?;
    t.wait(n, say)?;
    Ok(Some(t))
}

#[cfg(test)]
mod tests;
