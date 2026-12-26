//! Two groups of agents next to each other: the means, and whether they differ by more than
//! chance would make them.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{Arm, MEASURES, Row};

/// Fewer agents than this on a side, and nothing is said about it.
pub const LEAST: usize = 20;
const DRAWS: usize = 2000;
/// Several measures are looked at together, so each has to be surer than the usual 95%.
const TAIL: f64 = 0.005;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Better,
    Worse,
    /// The difference is no larger than chance would make it.
    NoDifference,
    TooFew,
}

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub key: &'static str,
    pub label: &'static str,
    pub with: Option<f64>,
    pub other: Option<f64>,
    pub with_n: usize,
    pub other_n: usize,
    /// With, less the other: the range it is in, 99 times of 100.
    pub range: Option<(f64, f64)>,
    pub verdict: Verdict,
}

pub fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// The same numbers each time for the same agents.
struct Draw(u64);

impl Draw {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }

    fn mean(&mut self, of: &[f64]) -> f64 {
        (0..of.len()).map(|_| of[self.next(of.len())]).sum::<f64>() / of.len() as f64
    }
}

/// The range the difference of the means is in, by drawing both groups again and again.
fn range(a: &[f64], b: &[f64]) -> (f64, f64) {
    let mut draw = Draw(0x9E37_79B9_7F4A_7C15);
    let mut d: Vec<f64> = (0..DRAWS).map(|_| draw.mean(a) - draw.mean(b)).collect();
    d.sort_by(f64::total_cmp);
    let at = |q: f64| d[((DRAWS - 1) as f64 * q).round() as usize];
    (at(TAIL), at(1.0 - TAIL))
}

/// Agents with gittem beside those of another arm.
pub fn compare(rows: &[&Row], other: Arm) -> Vec<Line> {
    let side = |arm: Arm| rows.iter().filter(move |r| r.arm == arm && r.counts_here());
    MEASURES
        .iter()
        .map(|m| {
            let a: Vec<f64> = side(Arm::With).filter_map(|r| (m.of)(&r.counts)).collect();
            let b: Vec<f64> = side(other).filter_map(|r| (m.of)(&r.counts)).collect();
            let range = (a.len() >= LEAST && b.len() >= LEAST).then(|| range(&a, &b));
            let verdict = match range {
                None => Verdict::TooFew,
                Some((_, high)) if high < 0.0 => Verdict::Better,
                Some((low, _)) if low > 0.0 => Verdict::Worse,
                Some(_) => Verdict::NoDifference,
            };
            Line {
                key: m.key,
                label: m.label,
                with: mean(&a),
                other: mean(&b),
                with_n: a.len(),
                other_n: b.len(),
                range,
                verdict,
            }
        })
        .collect()
}

/// A week of agents with gittem: what it cost them and how it went.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Week {
    /// Its Monday, `2026-12-21`.
    pub from: String,
    pub agents: usize,
    /// Tokens the hooks gave an agent.
    pub tokens: f64,
    /// How long a hook took to answer, ms.
    pub ms: f64,
    pub gittem_calls: u32,
    pub gittem_failed: u32,
    /// Reports that something was wrong, didn't help or is a bug; and that something helped.
    pub complaints: usize,
    pub helped: usize,
    pub failed: Option<f64>,
    pub rereads: Option<f64>,
    pub searches: Option<f64>,
}

const DAY: u64 = 86_400_000;

/// The Monday of the week `at` (ms) is in, in UTC.
fn monday(at: u64) -> u64 {
    // 1970-01-01 was a Thursday.
    let day = at / DAY;
    (day - (day + 3) % 7) * DAY
}

/// By week, the oldest first. `said`: when each report was made, and whether it says "helped".
pub fn weeks(rows: &[&Row], said: &[(u64, bool)]) -> Vec<Week> {
    let mut by: BTreeMap<u64, Vec<&Row>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.arm == Arm::With && r.counts_here()) {
        by.entry(monday(r.at)).or_default().push(r);
    }
    by.into_iter()
        .map(|(from, rows)| {
            let n = rows.len() as f64;
            let asked: u32 = rows.iter().map(|r| r.told.asked).sum();
            let of = |key: &str| {
                let m = MEASURES.iter().find(|m| m.key == key)?;
                mean(&rows.iter().filter_map(|r| (m.of)(&r.counts)).collect::<Vec<_>>())
            };
            let reports = |helped: bool| said.iter().filter(|(at, h)| monday(*at) == from && *h == helped).count();
            Week {
                from: crate::cireport::date((from / 1000) as i64),
                agents: rows.len(),
                tokens: rows.iter().map(|r| r.told.tokens as f64).sum::<f64>() / n,
                ms: rows.iter().map(|r| r.told.ms as f64).sum::<f64>() / f64::from(asked.max(1)),
                gittem_calls: rows.iter().map(|r| r.counts.gittem_calls).sum(),
                gittem_failed: rows.iter().map(|r| r.counts.gittem_failed).sum(),
                complaints: reports(false),
                helped: reports(true),
                failed: of("failed"),
                rereads: of("rereads"),
                searches: of("searches"),
            }
        })
        .collect()
}
