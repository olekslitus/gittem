//! `weakened-tests`: the check gittem adds itself when a change weakens tests. It warns, unless
//! the project makes it an error.

use std::path::Path;
use std::time::Instant;

use super::Found;
use crate::breaking::Sides;
use crate::checks::{CheckDef, CheckReport, CheckResult, Config, Kind, Mode, Violation};

pub const ID: &str = "weakened-tests";
/// Violations a report carries; the count says how many there are.
const MAX_SHOWN: usize = 100;

pub const MEANT: &str =
    "Right as it is? Say why: `gittem-allow: weakened-tests <reason>` next to the test, or in the commit's message";

fn note(f: &Found) -> Option<String> {
    let mut out: Vec<String> = vec![];
    if !f.open.is_empty() {
        out.push(MEANT.into());
    }
    if f.with_their_code > 0 {
        let s = if f.with_their_code == 1 { "test" } else { "tests" };
        out.push(format!("{} {s} went with the code they were for", f.with_their_code));
    }
    if f.allowed > 0 {
        out.push(format!("{} with a reason", f.allowed));
    }
    out.extend(f.notes.iter().cloned());
    (!out.is_empty()).then(|| out.join(". "))
}

/// What a change weakens as the project's rules have it: the check's id, whether it is an error,
/// and what was found. None when the project switched the check off.
pub fn judged(sides: &Sides, cfg: &Config, changed: &[String]) -> Option<(String, bool, Found)> {
    let own = cfg.checks.iter().find(|c| c.kind == Kind::WeakenedTests);
    if own.is_some_and(|c| !c.enabled) {
        return None;
    }
    let changed: Vec<String> = changed.iter().filter(|p| own.is_none_or(|c| c.applies_to(p))).cloned().collect();
    let id = own.map_or(ID.to_string(), |c| c.id.clone());
    let found = super::of_change(sides, &changed, &id);
    Some((id, own.is_some_and(|c| c.severity == "error"), found))
}

/// Add the check to a report on a change, unless the checks file switched it off.
pub fn add(root: &Path, r: &mut CheckReport, covers: impl Fn(&str) -> bool) {
    let own = r.checks.iter().position(|c| c.def.kind == Kind::WeakenedTests);
    if r.mode != Mode::Change || own.is_some_and(|i| !r.checks[i].def.enabled) {
        return;
    }
    let (Some(sha), Some(changed)) = (r.base.base_sha.clone(), r.changed_files.clone()) else { return };
    let start = Instant::now();
    let changed: Vec<String> = changed.into_iter().filter(|p| covers(p)).collect();
    let id = own.map_or(ID.to_string(), |i| r.checks[i].def.id.clone());
    let found = super::of_change(&Sides { root, from: &sha, to: None }, &changed, &id);
    let said = note(&found);
    if own.is_none() && said.is_none() {
        return;
    }
    let def = own.map(|i| r.checks[i].def.clone()).unwrap_or_else(|| CheckDef {
        id,
        description: "A change keeps the tests that were there".into(),
        kind: Kind::WeakenedTests,
        severity: "warn".into(),
        paths: vec![],
        except: vec![],
        source: None,
        enabled: true,
        line: None,
        params: serde_json::json!({}),
    });
    let count = found.open.len();
    let error = def.severity == "error";
    let shown = found.open.iter().take(MAX_SHOWN);
    let result = CheckResult {
        def,
        status: if count > 0 { "fail" } else { "pass" }.into(),
        note: said,
        files_checked: changed.iter().filter(|p| super::cases::may_hold(p)).count(),
        violation_count: count,
        violations: shown
            .map(|w| Violation { path: w.path.clone(), line: w.line, excerpt: None, message: w.say() })
            .collect(),
        known: None,
        idle: vec![],
        duration_us: start.elapsed().as_micros() as u64,
    };
    match own {
        Some(i) => {
            r.checks[i] = result;
            r.summary.passed -= usize::from(count > 0);
        }
        None => {
            r.checks.push(result);
            r.summary.checks += 1;
            r.summary.passed += usize::from(count == 0);
        }
    }
    if count > 0 {
        r.summary.failed += 1;
        r.summary.violations += count;
        if error {
            r.summary.errors += 1;
            r.ok = Some(false);
        } else {
            r.summary.warnings += 1;
        }
    }
    r.weakened = found.open;
}
