//! What a change does to the tests the runner finds: options and settings that leave some out, and
//! a test command that no workflow runs any more.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{Both, Weakened, What};
use crate::breaking::Sides;

/// Options of test runners that leave tests out.
static LEFT_OUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?x)(?:^|[\s"',\[])(?:--ignore(?:-glob)?|--deselect|--exclude|--testPathIgnorePatterns|--test-skip-pattern|--skip|-skip)[=\s"',]+[^\s"',\]]+"#)
        .unwrap()
});
/// Other tools have such options too (`flake8 --exclude`). A line that starts with the option goes
/// on with a runner's settings: `addopts` over several lines.
static RUNNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(addopts|pytest|jest|vitest|playwright|mocha|ava|nextest|rspec|phpunit|pest|unittest|(cargo|go|dotnet|deno|bun|node|npm|pnpm|yarn|gradlew?|mvn) (run )?(--)?test)\b").unwrap()
});
/// A runner's settings that say which files are tests, or aren't.
static SETTING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*["']?(testpaths|norecursedirs|collect_ignore(?:_glob)?|testPathIgnorePatterns|modulePathIgnorePatterns|testMatch|testRegex|testIgnore|python_files|python_functions|python_classes)["']?\s*[:=+]"#).unwrap()
});

fn is_config(path: &str) -> bool {
    let f = path.rsplit('/').next().unwrap_or(path);
    matches!(
        f,
        "pyproject.toml"
            | "pytest.ini"
            | ".pytest.ini"
            | "setup.cfg"
            | "tox.ini"
            | "conftest.py"
            | "package.json"
            | "noxfile.py"
            | "Makefile"
            | "justfile"
    ) || ["jest.config.", "vitest.config.", "vitest.workspace.", "playwright.config.", ".mocharc."]
        .iter()
        .any(|p| f.starts_with(p))
}

fn is_workflow(path: &str) -> bool {
    path.starts_with(".github/workflows/") && (path.ends_with(".yml") || path.ends_with(".yaml"))
}

/// The settings of a file, each with the lines of its value.
fn settings(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = vec![];
    for (i, l) in lines.iter().enumerate() {
        let Some(name) = SETTING.captures(l).map(|c| c[1].to_string()) else { continue };
        let depth = |s: &str| s.matches(['[', '(']).count() as i32 - s.matches([']', ')']).count() as i32;
        let (mut value, mut open) = (l.trim().to_string(), depth(l));
        let indent = |s: &str| s.len() - s.trim_start().len();
        for next in &lines[i + 1..] {
            // An ini value goes on in the indented lines after it.
            if open <= 0 && (next.trim().is_empty() || indent(next) <= indent(l) || !l.trim_end().ends_with('=')) {
                break;
            }
            open += depth(next);
            value.push(' ');
            value.push_str(next.trim());
        }
        out.push((name, value));
    }
    out
}

/// The test commands the workflows run: the runner and its first word, and the whole command.
fn commands(text: &str) -> Vec<(String, String)> {
    let Ok(y) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(text) else { return vec![] };
    let jobs = y.get("jobs").and_then(|j| j.as_mapping()).cloned().unwrap_or_default();
    let steps = jobs.values().filter_map(|j| j.get("steps")?.as_sequence()).flatten();
    let runs = steps.filter_map(|s| s.get("run")?.as_str());
    let mut out = vec![];
    for c in runs.flat_map(crate::text::shell_commands) {
        let words: Vec<&str> = c.words.iter().map(String::as_str).collect();
        if let Some(t) = crate::context_cli::test_runner(&words) {
            out.push((t.iter().take(2).copied().collect::<Vec<_>>().join(" "), words.join(" ")));
        }
    }
    out
}

/// The workflows there are after the change.
fn workflows(sides: &Sides) -> Vec<String> {
    let dir = ".github/workflows/";
    let names: Vec<String> = match sides.to {
        Some(rev) => crate::git::read(sides.root, &["ls-tree", "--name-only", rev, &format!("./{dir}")])
            .map(|t| t.lines().map(String::from).collect())
            .unwrap_or_default(),
        None => {
            let files = std::fs::read_dir(sides.root.join(dir)).into_iter().flatten().flatten();
            files.map(|e| format!("{dir}{}", e.file_name().to_string_lossy())).collect()
        }
    };
    names.into_iter().filter(|p| is_workflow(p)).collect()
}

pub(super) fn fewer(sides: &Sides, changed: &[String]) -> Vec<Weakened> {
    let mut out = vec![];
    let mut add = |path: &str, line: Option<usize>, test: String, how: String| {
        out.push(Weakened {
            what: What::NotCollected,
            path: path.into(),
            line,
            test,
            how: Some(how),
            changed_code: vec![],
        });
    };
    let settings_in: Vec<String> = changed.iter().filter(|p| is_config(p) || is_workflow(p)).cloned().collect();
    if settings_in.is_empty() {
        return out;
    }
    let texts = Both::read(sides, &settings_in);
    for p in &settings_in {
        let (old, new) = texts.of(p);
        if old.is_empty() || new.is_empty() {
            continue;
        }
        let options = |t: &str| -> BTreeSet<String> {
            let tests = |l: &&str| {
                RUNNER.is_match(l) || l.trim_start_matches([' ', '\t', '"', '\'']).starts_with('-') && is_config(p)
            };
            t.lines()
                .filter(tests)
                .flat_map(|l| {
                    LEFT_OUT.find_iter(l).map(|m| m.as_str().trim_matches([' ', '"', '\'', ',', '[']).to_string())
                })
                .collect()
        };
        let line = |s: &str| new.lines().position(|l| l.contains(s)).map(|i| i + 1);
        for o in options(new).difference(&options(old)) {
            add(p, line(o), o.clone(), format!("the test run gets `{o}`, which leaves tests out"));
        }
        if is_config(p) {
            let was = settings(old);
            for (name, value) in settings(new) {
                let before = was.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
                if before == Some(value.as_str()) || was.iter().any(|(_, v)| *v == value) {
                    continue;
                }
                let how = match before {
                    Some(_) => format!("`{name}`, which says what the runner takes for tests, is another now"),
                    None => format!("`{name}` is set now, which says what the runner takes for tests"),
                };
                add(p, line(&name), name, how);
            }
        }
    }
    let before: Vec<(&String, (String, String))> = (settings_in.iter().filter(|p| is_workflow(p)))
        .flat_map(|p| commands(texts.of(p).0).into_iter().map(move |c| (p, c)))
        .collect();
    if !before.is_empty() {
        let now = sides.after(&workflows(sides));
        let left: BTreeSet<String> = now.values().flat_map(|t| commands(t)).map(|(runner, _)| runner).collect();
        let mut told = BTreeSet::new();
        for (p, (runner, whole)) in before {
            if !left.contains(&runner) && told.insert(runner) {
                add(p, None, whole.clone(), format!("no workflow runs `{}` any more", crate::text::visible(&whole)));
            }
        }
    }
    out
}
