//! Tests of what is read into the statistics and kept.

use super::*;
use crate::hub::state::Hub;

#[test]
fn counts_quiet_sessions_of_the_hub_s_projects() {
    let t = std::env::temp_dir().join(format!("gm-hub-stats-{}", uuid::Uuid::new_v4().simple()));
    let repo = t.join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    crate::git::run(&repo, &["init", "-q"]).unwrap();
    let hub = Hub::new("t".into(), "t".into(), None);
    let id = hub.add_project(&repo.display().to_string(), None, false).unwrap().id.clone();
    // One in the project, one in a worktree of it that is gone, one elsewhere, one still going.
    let sessions = [
        ("s-with", repo.clone(), 2),
        ("s-gone", t.join("trees/shop/fix-1"), 2),
        ("s-other", t.join("diary"), 2),
        ("s-busy", repo.clone(), 0),
    ];
    let files = t.join("projects/x");
    std::fs::create_dir_all(&files).unwrap();
    for (name, cwd, hours) in sessions {
        let f = files.join(format!("{name}.jsonl"));
        let l = json!({ "type": "assistant", "cwd": cwd, "message": { "content": [{ "type": "tool_use", "id": "a", "name": "Read", "input": {} }] } });
        std::fs::write(&f, format!("{l}\n")).unwrap();
        let at = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(at).unwrap();
    }
    let e = json!({ "session": "s-with", "project": id, "items": [{}, {}], "chars": 400, "ms": 7 });
    std::fs::write(t.join("context-ledger.jsonl"), format!("{e}\n{e}\n")).unwrap();

    let stats = Stats::open(Some(t.join("hub-stats.json")));
    let on = Settings { collect: true, ..Default::default() };
    stats.set_for_test(on);
    stats.read(&hub, &t.join("projects"));
    let rows = |s: &Stats| {
        let mut v: Vec<Row> = s.inner.lock().unwrap().rows.values().map(|k| k.row.clone()).collect();
        v.sort_by_key(|r| r.arm == Arm::Without);
        v
    };
    let r = rows(&stats);
    assert_eq!(r.iter().map(|r| (r.arm, r.counts.calls)).collect::<Vec<_>>(), [(Arm::With, 1), (Arm::Without, 1)]);
    assert_eq!(r[0].told, Told { asked: 2, items: 4, tokens: 200, ms: 14, held: false });
    assert!(r.iter().all(|r| r.project == id));

    // Kept over a restart, without a session's id, folder or words.
    let text = std::fs::read_to_string(t.join("hub-stats.json")).unwrap();
    assert!(!text.contains("s-with") && !text.contains("trees"), "{text}");
    assert_eq!(rows(&Stats::open(Some(t.join("hub-stats.json")))), r);
    std::fs::remove_dir_all(&t).unwrap();
}
