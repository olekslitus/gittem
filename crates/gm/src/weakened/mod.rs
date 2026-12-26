//! Tests a change weakens: a test that is gone, newly skipped or left without an assertion, and
//! settings that make the runner collect fewer. An agent that can't make a test pass sometimes
//! changes the test, and a green run then looks like proof. Said as facts, since it's often right.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::Serialize;

use crate::breaking::{Sides, Texts};
use crate::git;
use crate::index::Lang;

mod cases;
pub mod check;
mod collects;

use cases::Case;

/// Bodies this much alike are one test, under another name or in another place.
const SAME: f64 = 0.8;
/// As are those with this much of both the body and the name in common.
const RENAMED: f64 = 0.5;
/// Changed files read for tests; a change of more is a move or a reformat of everything.
const MAX_FILES: usize = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Gone,
    Skipped,
    /// `it.only`: the file's others don't run.
    Only,
    /// It had an assertion and has none now.
    ChecksNothing,
    /// The runner is told to leave tests out, or isn't run any more.
    NotCollected,
}

#[derive(Debug, Clone, Serialize)]
pub struct Weakened {
    pub what: What,
    pub path: String,
    /// Where it is now; None when it's gone.
    pub line: Option<usize>,
    pub test: String,
    /// The skip or the setting, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    /// Definitions it names that this change edits too: `src/cart.py:total`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_code: Vec<String>,
}

impl Weakened {
    pub fn say(&self) -> String {
        let t = crate::text::visible(&self.test);
        let how = self.how.as_deref().map(crate::text::visible).unwrap_or_default();
        let what = match self.what {
            What::Gone => format!("test `{t}` is gone"),
            What::Skipped => format!("test `{t}` is skipped now (`{how}`)"),
            What::Only => format!("`{t}` is marked to run alone (`only`), so the file's other tests don't run"),
            What::ChecksNothing => format!("test `{t}` has no assertion any more"),
            What::NotCollected => how.to_string(),
        };
        match self.changed_code.as_slice() {
            [] => what,
            c => {
                let more = if c.len() > 3 { format!(" and {} more", c.len() - 3) } else { String::new() };
                format!("{what}. It names `{}`{more}, which this change edits too", c[..c.len().min(3)].join("`, `"))
            }
        }
    }
}

/// Each with its place, for a verified result and a pull request.
pub fn lines(open: &[Weakened]) -> Vec<String> {
    const MAX: usize = 30;
    let at = |w: &Weakened| w.line.map_or(w.path.clone(), |l| format!("{}:{l}", w.path));
    let mut out: Vec<String> = open.iter().take(MAX).map(|w| format!("{}: {}", at(w), w.say())).collect();
    if open.len() > MAX {
        out.push(format!("and {} more (`gm check` lists them)", open.len() - MAX));
    }
    out
}

#[derive(Debug, Default)]
pub struct Found {
    pub open: Vec<Weakened>,
    /// Left out: the change says why, with `gittem-allow`.
    pub allowed: usize,
    /// Tests that went with the code they named.
    pub with_their_code: usize,
    pub notes: Vec<String>,
}

/// The files of a change as they were and as they are.
#[derive(Default)]
struct Both {
    old: Texts,
    new: Texts,
}

impl Both {
    fn read(sides: &Sides, paths: &[String]) -> Both {
        Both { old: sides.before(paths), new: sides.after(paths) }
    }

    fn of(&self, path: &str) -> (&str, &str) {
        (self.old.get(path).map_or("", String::as_str), self.new.get(path).map_or("", String::as_str))
    }
}

/// What the change between `sides` did to the tests in `changed`.
pub fn of_change(sides: &Sides, changed: &[String], id: &str) -> Found {
    let mut found = Found::default();
    let (tests, rest): (Vec<String>, Vec<String>) = changed.iter().cloned().partition(|p| cases::may_hold(p));
    if tests.len() > MAX_FILES {
        found.notes.push(format!("{} changed files may hold tests: too many to compare", tests.len()));
        return found;
    }
    let texts = Both::read(sides, &tests);
    let (mut before, mut after) = (vec![], vec![]);
    for p in &tests {
        let (old, new) = texts.of(p);
        if old != new {
            before.extend(cases::read(p, old).into_iter().map(|c| (p.as_str(), c)));
            after.extend(cases::read(p, new).into_iter().map(|c| (p.as_str(), c)));
        }
    }
    let mut open = compare(&before, &after);
    if !open.is_empty() {
        // Only then is it worth reading what else changed.
        let code = Code::read(sides, &texts, &tests, rest);
        let words: HashMap<(&str, String), &Case> = before.iter().map(|(p, c)| ((*p, c.full()), c)).collect();
        open.retain_mut(|w| {
            let Some(c) = words.get(&(w.path.as_str(), w.test.clone())).copied() else { return true };
            let (file, left) = texts.of(&w.path);
            if w.what == What::Gone && (code.took(c, file) || (left.is_empty() && code.has_no_source(&w.path))) {
                found.with_their_code += 1;
                return false;
            }
            w.changed_code = code.edited_in(c, file);
            true
        });
    }
    open.extend(collects::fewer(sides, changed));
    let reasons = Reasons::read(sides, id, &open);
    open.retain(|w| {
        let said = reasons.covers(w);
        found.allowed += usize::from(said);
        !said
    });
    open.sort_by_key(|w| w.changed_code.is_empty());
    found.open = open;
    found
}

/// The cases before and after, paired: by place, then by name, then by what is in them.
fn compare(before: &[(&str, Case)], after: &[(&str, Case)]) -> Vec<Weakened> {
    let mut pair: Vec<Option<usize>> = vec![None; before.len()];
    let mut free: BTreeSet<usize> = (0..after.len()).collect();
    type Same = fn(&(&str, Case), &(&str, Case)) -> bool;
    let steps: [Same; 4] = [
        |a, b| a.0 == b.0 && a.1.name == b.1.name && a.1.within == b.1.within,
        |a, b| a.0 == b.0 && a.1.name == b.1.name,
        |a, b| a.1.name == b.1.name,
        |a, b| !a.1.tokens.is_empty() && a.1.tokens == b.1.tokens,
    ];
    for same in steps {
        for (i, a) in before.iter().enumerate() {
            if pair[i].is_none()
                && let Some(j) = free.iter().copied().find(|j| same(a, &after[*j]))
            {
                free.remove(&j);
                pair[i] = Some(j);
            }
        }
    }
    for (i, a) in before.iter().enumerate().filter(|(_, a)| a.1.tokens.len() > 3) {
        if pair[i].is_some() {
            continue;
        }
        let same = |b: &Case| {
            let body = a.1.alike(b);
            (body >= SAME || (body >= RENAMED && a.1.named_alike(b) >= RENAMED)).then_some(body)
        };
        let best = free.iter().filter_map(|j| Some((same(&after[*j].1)?, *j))).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, j)) = best {
            free.remove(&j);
            pair[i] = Some(j);
        }
    }
    let mut out = vec![];
    for (i, (path, a)) in before.iter().enumerate() {
        let new = |what, line, path: &str, how| Weakened {
            what,
            path: path.into(),
            line,
            test: a.full(),
            how,
            changed_code: vec![],
        };
        let Some(j) = pair[i] else {
            // One that never ran is no loss.
            if a.skip.is_none() {
                out.push(new(What::Gone, None, path, None));
            }
            continue;
        };
        let (to, b) = &after[j];
        if a.skip.is_none() && b.skip.is_some() {
            out.push(new(What::Skipped, Some(b.line), to, b.skip.clone()));
        } else if a.asserts && !b.may_check && b.skip.is_none() {
            out.push(new(What::ChecksNothing, Some(b.line), to, None));
        }
    }
    // One for each file, new files too.
    let mut told = BTreeSet::new();
    for (path, c) in after.iter().filter(|(_, c)| c.only) {
        if !before.iter().any(|(p, b)| p == path && b.only) && told.insert(*path) {
            out.push(Weakened {
                what: What::Only,
                path: path.to_string(),
                line: Some(c.line),
                test: c.full(),
                how: None,
                changed_code: vec![],
            });
        }
    }
    out
}

/// A definition's name, and the class it is in.
type Name = (String, Option<String>);

/// The definitions outside tests that the change edits or removes.
#[derive(Default)]
struct Code {
    edited: BTreeMap<Name, String>,
    gone: BTreeSet<Name>,
    /// The names of source files that are gone, without the extension.
    files: BTreeSet<String>,
}

impl Code {
    fn read(sides: &Sides, texts: &Both, tests: &[String], mut rest: Vec<String>) -> Code {
        let mut code = Code::default();
        let (mut there, mut left) = (BTreeSet::new(), BTreeSet::new());
        // Rust's sources are among the files that may hold tests.
        let rust = tests.iter().filter(|p| p.ends_with(".rs") && !crate::index::is_test_path(p));
        rest.retain(|p| !crate::index::is_test_path(p) && Lang::from_path(Path::new(p)).is_some());
        rest.truncate(MAX_FILES);
        let others = Both::read(sides, &rest);
        for (path, (a, b)) in rust.map(|p| (p, texts.of(p))).chain(rest.iter().map(|p| (p, others.of(p)))) {
            if b.is_empty() && !a.is_empty() {
                code.files.insert(stem(path));
            }
            let (old, new) = (definitions(path, a), definitions(path, b));
            there.extend(new.keys().map(|(name, _)| name.clone()));
            for (name, body) in old {
                match new.get(&name) {
                    Some(n) if *n != body => {
                        let at = format!("{path}:{}", name.0);
                        code.edited.insert(name, at);
                    }
                    Some(_) => {}
                    None => drop(left.insert(name)),
                }
            }
        }
        code.gone = left.into_iter().filter(|(name, _)| !there.contains(name)).collect();
        code
    }

    /// Whether a test names a definition. A method's name says little by itself (`get`, `new`):
    /// its class has to be in the test's file too.
    fn names(case: &Case, file: &str, (name, class): &Name) -> bool {
        case.names.contains(name) && class.as_ref().is_none_or(|c| file.contains(c.as_str()))
    }

    /// The test is for something the change removes.
    fn took(&self, case: &Case, file: &str) -> bool {
        let subject =
            |n: &str| case.within.iter().any(|w| w.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == n));
        self.gone.iter().any(|n| Self::names(case, file, n) || subject(&n.0))
    }

    fn edited_in(&self, case: &Case, file: &str) -> Vec<String> {
        let named: Vec<(&Name, &String)> = self.edited.iter().filter(|(n, _)| Self::names(case, file, n)).collect();
        // A class is edited by an edit to its method, which says more.
        let holds = |class: &str| named.iter().any(|((_, within), _)| within.as_deref() == Some(class));
        named.iter().filter(|((name, _), _)| !holds(name)).map(|(_, at)| at.to_string()).collect()
    }

    /// The source file a test file is named after is gone.
    fn has_no_source(&self, test: &str) -> bool {
        self.files.contains(&stem(test))
    }
}

/// `cart` of `src/cart.rb`, `cart_spec.rb`, `test_cart.py`, `cart.test.ts` and `CartTests.cs`.
fn stem(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let name = file.split('.').next().unwrap_or(file);
    let name = name.strip_prefix("test_").unwrap_or(name);
    let ends = ["_test", "_spec", "Tests", "Test", "Spec"];
    ends.iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name).to_string()
}

/// Each definition's text. Names of two letters say too little to tie a test to them.
fn definitions(path: &str, src: &str) -> HashMap<Name, String> {
    let mut out: HashMap<Name, String> = HashMap::new();
    let Some(lang) = Lang::from_path(Path::new(path)) else { return out };
    let Some(p) = crate::index::parse_source(lang, path, src) else { return out };
    let lines: Vec<&str> = src.lines().collect();
    let kinds = ["function", "method", "class", "struct", "component", "enum", "interface", "trait", "type"];
    for s in p.syms.into_iter().filter(|s| s.name.len() > 2 && kinds.contains(&s.kind.as_str())) {
        let in_tests = lang == Lang::Rust && s.container.as_deref().is_some_and(|c| c.contains("test"));
        if !in_tests {
            let body = lines.get(s.line.saturating_sub(1)..s.end_line.min(lines.len())).unwrap_or_default().join("\n");
            out.entry((s.name, s.container)).or_default().push_str(&body);
        }
    }
    out
}

/// Why it's meant: `gittem-allow: weakened-tests <reason>` in a line the change adds, or in the
/// message of a commit that touches the file.
struct Reasons {
    id: String,
    commits: BTreeSet<String>,
    texts: Both,
}

/// A line that allows the check and says why.
fn says_why(line: &str, id: &str) -> bool {
    [id, check::ID].iter().any(|id| {
        let why = line.split_once("gittem-allow:").and_then(|(_, r)| r.split_once(id)).map_or("", |(_, r)| r);
        crate::checks::allowed(line, id) && why.chars().filter(|c| c.is_alphanumeric()).count() > 2
    })
}

impl Reasons {
    fn read(sides: &Sides, id: &str, open: &[Weakened]) -> Reasons {
        let mut out = Reasons { id: id.into(), commits: BTreeSet::new(), texts: Both::default() };
        if open.is_empty() {
            return out;
        }
        let paths: BTreeSet<String> = open.iter().map(|w| w.path.clone()).collect();
        out.texts = Both::read(sides, &paths.into_iter().collect::<Vec<_>>());
        let range = format!("{}..{}", sides.from, sides.to.unwrap_or("HEAD"));
        let args = ["log", "-F", "--grep=gittem-allow:", "--format=%x01%B%x00", "--name-only", "--relative", &range];
        for c in git::read(sides.root, &args).unwrap_or_default().split('\u{1}') {
            if let Some((message, files)) = c.split_once('\0')
                && message.lines().any(|l| says_why(l, id))
            {
                out.commits.extend(files.lines().filter(|l| !l.is_empty()).map(String::from));
            }
        }
        out
    }

    fn covers(&self, w: &Weakened) -> bool {
        if self.commits.contains(&w.path) {
            return true;
        }
        let (old, new) = self.texts.of(&w.path);
        let lines: Vec<&str> = new.lines().collect();
        let near = match w.line {
            Some(l) => lines.get(l.saturating_sub(4)..(l + 1).min(lines.len())).unwrap_or_default(),
            None => lines.as_slice(),
        };
        // One from before speaks of another change.
        near.iter().any(|l| says_why(l, &self.id) && !old.lines().any(|o| o == *l))
    }
}

#[cfg(test)]
mod tests;
