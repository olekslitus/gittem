//! What a person chose not to publish with Entire, in every way gittem makes or sets up a worktree.

use super::*;

/// The person's choice not to publish sessions with Entire holds in every worktree gittem makes or
/// sets up, whatever local files the project copies.
#[test]
fn entires_settings_come_with_every_worktree() {
    const FILE: &str = ".entire/settings.local.json";
    let (base, repo) = fixture("entire");
    let nolog = |_: &str| {};
    let off = |p: &Path| {
        let t = std::fs::read_to_string(p.join(FILE)).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v, serde_json::json!({ "strategy_options": { "push_sessions": false } }), "{}", p.display());
        assert_eq!(sh(p, &["status", "--porcelain"]), "", "git ignores it");
    };
    let make = |branch: &str, no_setup: bool| {
        new(&repo, &NewOpts { branch: branch.into(), no_setup, ..Default::default() }, &nolog).unwrap()
    };
    // Nothing to carry on.
    let c = make("without", false);
    assert!(!Path::new(&c.path).join(".entire").exists());

    std::fs::create_dir_all(repo.main.join(".entire")).unwrap();
    std::fs::write(repo.main.join(FILE), r#"{"external_agents": true, "strategy_options": {"push_sessions": false}}"#)
        .unwrap();
    // A copy of the template (or a checkout, where copies don't work), a plain checkout, and the ready copy.
    let c = make("copy", false);
    off(Path::new(&c.path));
    assert!(c.notes.iter().any(|n| n.contains("main checkout: external_agents")), "{:?}", c.notes);
    off(Path::new(&make("bare", true).path));
    if copies_work(&base) && spare::spare_enabled() {
        assert!(fill_spare(&repo).unwrap());
        let c = make("spare", false);
        assert!(c.notes.iter().any(|n| n.contains("ready copy")), "{:?}", c.notes);
        off(Path::new(&c.path));
    }
    // One another tool made: set up by a person, and by the hub.
    let add = |name: &str| {
        let p = base.join(name);
        sh(&repo.main, &["worktree", "add", "-q", "-b", name, p.to_str().unwrap()]);
        p
    };
    let other = add("other");
    setup_in(&repo, &other.canonicalize().unwrap(), None, false, &nolog).unwrap();
    off(&other);
    let found = add("found");
    setup_new(&repo, &found, "hub").unwrap().expect("set up");
    off(&found);

    // A choice made in the worktree stays.
    let own = add("own");
    std::fs::create_dir_all(own.join(".entire")).unwrap();
    std::fs::write(own.join(FILE), "{}").unwrap();
    setup_in(&repo, &own.canonicalize().unwrap(), None, false, &nolog).unwrap();
    assert_eq!(std::fs::read_to_string(own.join(FILE)).unwrap(), "{}");
    // Nothing is written through a link.
    let (link, away) = (add("link"), base.join("away"));
    std::fs::create_dir_all(&away).unwrap();
    std::os::unix::fs::symlink(&away, link.join(".entire")).unwrap();
    let e = setup_in(&repo, &link.canonicalize().unwrap(), None, false, &nolog).unwrap_err().to_string();
    assert!(!away.join("settings.local.json").exists());
    assert!(e.contains(".entire is a link") && e.contains("can publish agents' sessions"), "{e}");
    // Nor where git would offer the file for a commit.
    let open = add("open");
    std::fs::create_dir_all(open.join(".entire")).unwrap();
    std::fs::write(open.join(".entire/.gitignore"), "!settings.local.json\n").unwrap();
    let e = setup_in(&repo, &open.canonicalize().unwrap(), None, false, &nolog).unwrap_err().to_string();
    assert!(e.contains("git doesn't ignore") && !open.join(FILE).exists(), "{e}");

    // With no local files copied: a list of the project's own, and secrets kept in gittem.
    std::fs::write(repo.main.join("gittem.toml"), "[worktrees]\ncopy = []\n").unwrap();
    off(Path::new(&make("list", true).path));
    std::fs::write(repo.main.join("gittem.toml"), "[secrets]\n").unwrap();
    off(Path::new(&make("secrets", true).path));

    // A list that names the file takes all of it. `*` doesn't cross folders, here as in the copy.
    let text = |branch: &str| std::fs::read_to_string(Path::new(&make(branch, true).path).join(FILE)).unwrap();
    std::fs::write(repo.main.join("gittem.toml"), "[worktrees]\ncopy = [\"*.local.json\"]\n").unwrap();
    let t = text("unlisted");
    assert!(t.contains("push_sessions") && !t.contains("external_agents"), "{t}");
    std::fs::write(repo.main.join("gittem.toml"), "[worktrees]\ncopy = [\".entire/*.json\"]\n").unwrap();
    let t = text("listed");
    assert!(t.contains("push_sessions") && t.contains("external_agents"), "{t}");

    std::fs::remove_file(repo.main.join("gittem.toml")).unwrap();

    // One that git tracks, which Entire ignores, is the repository's.
    sh(&repo.main, &["add", "-f", FILE]);
    assert!(!Path::new(&make("tracked", true).path).join(FILE).exists());
    sh(&repo.main, &["rm", "-q", "-f", "--cached", FILE]);

    // Rules of the person's own that are files, without settings: nothing goes out unfiltered.
    std::fs::remove_file(repo.main.join(FILE)).unwrap();
    std::fs::create_dir_all(repo.main.join(".entire/redactors/local")).unwrap();
    std::fs::write(repo.main.join(".entire/redactors/local/names.yaml"), "rules: []\n").unwrap();
    off(Path::new(&make("rules", true).path));
    let _ = std::fs::remove_dir_all(&base);
}

/// A hook that pushes finds the person's choice in place, and no worktree is made without it.
#[test]
fn entires_settings_are_there_before_a_hook_runs() {
    const FILE: &str = ".entire/settings.local.json";
    let (base, repo) = fixture("entire-hook");
    let nolog = |_: &str| {};
    let off = r#"{"strategy_options": {"push_sessions": false}}"#;
    std::fs::create_dir_all(repo.main.join(".entire")).unwrap();
    std::fs::write(repo.main.join(FILE), off).unwrap();
    let hook = repo.common.join("hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let log = base.join("hook.log");
    let there = format!("test -f {FILE} && test -f f1.txt && echo \"$1 $3 there\" >> {}", log.display());
    std::fs::write(&hook, format!("#!/bin/sh\n{there}\n")).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let make = |branch: &str, no_setup: bool| {
        new(&repo, &NewOpts { branch: branch.into(), no_setup, ..Default::default() }, &nolog)
    };
    let at = sh(&repo.main, &["rev-parse", "origin/main"]).trim().to_string();
    let hooks = || std::fs::read_to_string(&log).unwrap_or_default().lines().map(String::from).collect::<Vec<_>>();
    // A plain checkout: run once, as `git worktree add` runs it.
    let c = make("plain", true).unwrap();
    assert_eq!(hooks(), [format!("{} 1 there", "0".repeat(at.len()))], "{:?}", c.notes);
    assert_eq!(sh(Path::new(&c.path), &["status", "--porcelain"]), "");
    // A copy of the template, where copies work.
    let before = hooks().len();
    let c = make("copied", false).unwrap();
    let old = if c.how == "copy" { at.clone() } else { "0".repeat(at.len()) };
    assert_eq!(hooks()[before..], [format!("{old} 1 there")], "{:?}", c.notes);
    // The whole file, for a project whose list names it.
    let list = || std::fs::write(repo.main.join("gittem.toml"), "[worktrees]\ncopy = [\".entire/*.json\"]\n").unwrap();
    list();
    let before = hooks().len();
    make("listed", true).unwrap();
    assert_eq!(hooks().len(), before + 1, "{:?}", hooks());
    std::fs::remove_file(repo.main.join("gittem.toml")).unwrap();

    // The repository wants the file committed: nothing is left of the worktree.
    std::fs::write(repo.main.join(".entire/.gitignore"), "!settings.local.json\n").unwrap();
    sh(&repo.main, &["add", "-f", ".entire/.gitignore"]);
    sh(&repo.main, &["commit", "-qm", "unignore"]);
    sh(&repo.main, &["push", "-q", "origin", "main"]);
    sh(&repo.main, &["fetch", "-q", "origin"]);
    for listed in [false, true] {
        if listed {
            list();
        }
        let e = make("refused", true).unwrap_err().to_string();
        assert!(e.contains("no worktree made") && e.contains("git doesn't ignore"), "{e}");
        assert!(!repo.root(&Config::default()).join("refused").exists());
        assert_eq!(sh(&repo.main, &["branch", "--list", "refused"]), "");
    }
    let _ = std::fs::remove_dir_all(&base);
}
