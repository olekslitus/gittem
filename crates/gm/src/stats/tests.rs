//! Tests of counting an agent's work and comparing two groups.

use serde_json::{Value, json};

use super::compare::{Verdict, compare, weeks};
use super::*;

struct Tmp(std::path::PathBuf);

impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("gm-stats-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn call(at: u32, id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "assistant", "timestamp": format!("2026-12-01T10:{at:02}:00.000Z"), "cwd": "/src/shop",
        "message": { "id": format!("m-{id}"), "model": "large", "usage": { "input_tokens": 10, "output_tokens": 5 },
            "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } })
}

fn answer(at: u32, id: &str, text: &str, failed: bool) -> Value {
    json!({ "type": "user", "timestamp": format!("2026-12-01T10:{at:02}:00.000Z"),
        "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed }] } })
}

#[test]
fn counts_what_a_session_did() {
    let t = Tmp::new();
    let dir = t.0.join("-src-shop");
    std::fs::create_dir_all(dir.join("s1/subagents")).unwrap();
    let read = || json!({ "file_path": "/src/shop/cart.py" });
    let bash = |c: &str| json!({ "command": c });
    let lines = [
        json!({ "type": "attachment", "attachment": { "content": "gittem context (each item says why)" } }),
        call(0, "a", "Read", read()),
        // Written again while the answer came in: one call, one count of its tokens.
        call(0, "a", "Read", read()),
        answer(1, "a", "...", false),
        call(1, "b", "Read", read()),
        call(1, "c", "Edit", read()),
        answer(1, "c", "String to replace not found", true),
        call(2, "d", "Read", read()),
        call(2, "e", "Bash", bash("cd web && rg total | head")),
        call(2, "f", "Bash", bash("cat a.log | grep total")),
        call(3, "g", "Bash", bash("gh pr checks 12")),
        call(3, "h", "Bash", bash("sleep 60; gh pr checks 12")),
        call(4, "i", "Bash", bash("git -C /src/shop commit -m 'fix: round'")),
        answer(4, "i", "[main 1a2b3c4]", false),
        call(4, "j", "Bash", bash("git commit -m again")),
        answer(4, "j", "nothing to commit", true),
        call(5, "k", "Bash", bash("git rebase origin/main")),
        answer(5, "k", "CONFLICT (content): Merge conflict in cart.py", true),
        call(5, "l", "Bash", bash("git log --grep 'CONFLICT ('")),
        answer(5, "l", "CONFLICT (content)", false),
        call(6, "m", "mcp__gittem__explore", json!({ "text": "totals" })),
        answer(6, "m", "no project", true),
        // Lunch: five minutes of it count.
        json!({ "type": "user", "timestamp": "2026-12-01T11:06:00Z", "message": { "content": "[Request interrupted by user]" } }),
    ];
    let text = |l: &[Value]| l.iter().map(|v| format!("{v}\n")).collect::<String>();
    std::fs::write(dir.join("s1.jsonl"), text(&lines)).unwrap();
    std::fs::write(dir.join("s1/subagents/agent-x.jsonl"), text(&[call(0, "a", "Grep", json!({}))])).unwrap();

    let mut files = claude::files(&t.0, 0);
    files.sort_by_key(|f| f.subagent.is_some());
    let who: Vec<_> = files.iter().map(|f| (f.session.as_str(), f.subagent.as_deref())).collect();
    assert_eq!(who, [("s1", None), ("s1", Some("x"))]);
    assert_eq!(claude::started_in(&files[0].path), Some("/src/shop".into()));
    let (sub, _) = claude::read(&files[1].path).unwrap();
    assert_eq!((sub.calls, sub.searches, sub.gittem), (1, 1, false));
    let (c, model) = claude::read(&files[0].path).unwrap();
    assert_eq!(model, "large");
    let want = Counts {
        calls: 13,
        failed: 4,
        searches: 1,
        rereads: 1,
        edits: 1,
        edits_failed: 1,
        polls: 1,
        commits: 1,
        conflicts: 1,
        stopped: 1,
        minutes: 11.0,
        tokens_in: 130,
        tokens_out: 65,
        gittem_calls: 1,
        gittem_failed: 1,
        gittem: true,
    };
    assert_eq!(c, want);
}

fn row(arm: Arm, failed: u32, at: u64) -> Row {
    let counts = Counts { calls: 100, failed, ..Default::default() };
    Row { arm, counts, at, told: Told { asked: 10, tokens: 500, ms: 80, ..Default::default() }, ..Default::default() }
}

#[test]
fn says_better_only_when_chance_would_not_do_it() {
    let group = |arm, from: u32, n: u32| (0..n).map(move |i| row(arm, from + i % 5, 0)).collect::<Vec<_>>();
    let verdict = |a: Vec<Row>, b: Vec<Row>| {
        let all: Vec<&Row> = a.iter().chain(&b).collect();
        compare(&all, Arm::Held).into_iter().find(|l| l.key == "failed").unwrap()
    };
    let better = verdict(group(Arm::With, 2, 40), group(Arm::Held, 10, 40));
    assert_eq!((better.verdict, better.with, better.other), (Verdict::Better, Some(4.0), Some(12.0)));
    assert_eq!(verdict(group(Arm::With, 10, 40), group(Arm::Held, 2, 40)).verdict, Verdict::Worse);
    assert_eq!(verdict(group(Arm::With, 5, 40), group(Arm::Held, 5, 40)).verdict, Verdict::NoDifference);
    assert_eq!(verdict(group(Arm::With, 2, 40), group(Arm::Held, 10, 19)).verdict, Verdict::TooFew);
}

#[test]
fn a_week_starts_on_monday() {
    let at = |s: &str| crate::cireport::epoch(s).unwrap() as u64 * 1000;
    let rows = [
        row(Arm::With, 4, at("2026-12-20T23:59:59Z")),
        row(Arm::With, 2, at("2026-12-21T00:00:00Z")),
        row(Arm::With, 4, at("2026-12-26T12:00:00Z")),
        row(Arm::Without, 9, at("2026-12-26T12:00:00Z")),
    ];
    let said = [(at("2026-12-22T09:00:00Z"), false), (at("2026-12-22T09:00:00Z"), true)];
    let w = weeks(&rows.iter().collect::<Vec<_>>(), &said);
    let days: Vec<_> = w.iter().map(|w| (w.from.as_str(), w.agents, w.failed, w.complaints, w.helped)).collect();
    assert_eq!(days, [("2026-12-14", 1, Some(4.0), 0, 0), ("2026-12-21", 2, Some(3.0), 1, 1)]);
    assert_eq!((w[1].tokens, w[1].ms), (500.0, 8.0));
}

#[test]
fn is_off_until_turned_on_and_keeps_the_rest_of_the_file() {
    let t = Tmp::new();
    assert_eq!(load(&t.0).unwrap(), Settings::default());
    let file = t.0.join(crate::config::FILE);
    std::fs::write(&file, "# mine\n[hub]\nmemory = \"2 GB\"\n").unwrap();
    let s = set(&t.0, Some(true), Some(10)).unwrap();
    assert!(s.collect && s.hold_back == 10);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.starts_with("# mine\n[hub]\nmemory = \"2 GB\"\n") && text.contains("[stats]\ncollect = true\n"),
        "{text}"
    );
    assert!(set(&t.0, None, Some(80)).is_err());
    assert!(!set(&t.0, Some(false), None).unwrap().collect);
    std::fs::write(&file, "[stats]\ncolect = true\n").unwrap();
    assert!(load(&t.0).unwrap_err().contains("colect"));
}

#[test]
fn holds_back_about_the_share_asked_for() {
    let s = |collect, hold_back| Settings { collect, hold_back, ..Default::default() };
    let n = |s: &Settings| (0..2000).filter(|i| held(s, "session", Some(&i.to_string()))).count();
    assert!((150..=250).contains(&n(&s(true, 10))), "{}", n(&s(true, 10)));
    assert_eq!((n(&s(true, 0)), n(&s(false, 50))), (0, 0));
}
