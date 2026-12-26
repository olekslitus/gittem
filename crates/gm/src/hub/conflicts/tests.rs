//! Predicting conflicts between pieces of work in scratch repositories.

use super::*;

#[test]
fn hunks() {
    let diff = "diff --git a/x.py b/x.py\n--- a/x.py\n+++ b/x.py\n@@ -10,3 +10,4 @@ def f\n@@ -40,0 +42 @@\ndiff --git a/n.py b/n.py\nnew file mode 100644\n@@ -0,0 +1,3 @@\n";
    let mut d = Diff::default();
    parse_hunks(diff, &mut d);
    assert_eq!(d.files["x.py"].iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), vec![(10, 12), (40, 40)]);
    assert!(d.added.contains_key("n.py"));
    assert!(near((10, 12, 0), (13, 20, 1)));
    assert!(!near((10, 12, 0), (14, 22, 1)));
}

#[test]
fn shifting() {
    // The target inserted 2 lines after line 5 and replaced lines 20-21 with 1 line.
    let m = vec![(5, 0, 6, 2), (20, 2, 22, 1)];
    assert_eq!(shift(3, &m), 3);
    assert_eq!(shift(10, &m), 12);
    assert_eq!(shift(21, &m), 22);
    assert_eq!(shift(30, &m), 31);
}

fn git(dir: &Path, args: &[&str]) {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn a_default_branch_that_appears_later_is_compared_with() {
    let d = std::env::temp_dir().join(format!("gm-newbase-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    let write = |n: u32| std::fs::write(d.join("app.py"), format!("def rate():\n    return {n}\n")).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    write(1);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    git(&d, &["checkout", "-qb", "feature"]);
    write(2);
    git(&d, &["commit", "-qam", "feature"]);
    let report = || {
        let base = crate::hub::worktrees::default_branch(&d);
        let wts: Vec<Worktree> = crate::hub::worktrees::list(&d)
            .iter()
            .map(|l| crate::hub::worktrees::inspect(l, base.as_deref(), None))
            .collect();
        compute("gm-newbase", &d, base.as_deref(), &wts, &[], &|_| 0)
    };
    let before = report();
    assert_eq!((before.base.as_deref(), before.work[0].base_conflicts.len()), (Some("main"), 0));

    // A remote appears, and its main changed the same line.
    git(&d, &["checkout", "-q", "main"]);
    write(3);
    git(&d, &["commit", "-qam", "theirs"]);
    git(&d, &["remote", "add", "origin", "https://example.com/acme/app.git"]);
    git(&d, &["update-ref", "refs/remotes/origin/main", "main"]);
    git(&d, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
    git(&d, &["reset", "-q", "--hard", "HEAD~1"]);
    git(&d, &["checkout", "-q", "feature"]);
    let after = report();
    assert_eq!(after.base.as_deref(), Some("origin/main"));
    assert_eq!(after.work[0].base_conflicts, ["app.py"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pull_requests_count_whatever_the_remote_is_called() {
    let d = std::env::temp_dir().join(format!("gm-remote-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("app.py"), "a = 1\n").unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    git(&d, &["remote", "add", "upstream", "https://example.com/acme/app.git"]);
    git(&d, &["update-ref", "refs/remotes/upstream/main", "main"]);
    git(&d, &["checkout", "-qb", "fix"]);
    std::fs::write(d.join("app.py"), "a = 2\n").unwrap();
    git(&d, &["commit", "-qam", "fix"]);
    git(&d, &["update-ref", "refs/remotes/upstream/fix", "fix"]);
    git(&d, &["checkout", "-q", "main"]);
    git(&d, &["branch", "-qD", "fix"]);
    let pr = ChangeRequest {
        number: 7,
        title: "Fix".into(),
        url: String::new(),
        author: "ann".into(),
        state: "open".into(),
        branch: "fix".into(),
        base: "main".into(),
        created_at: String::new(),
        updated_at: String::new(),
        additions: 1,
        deletions: 1,
        review: "none".into(),
        checks: "none".into(),
        labels: vec![],
        head_sha: String::new(),
        merge_sha: None,
    };
    let rep = compute("gm-remote", &d, Some("upstream/main"), &[], &[pr], &|_| 0);
    assert_eq!(
        rep.work.iter().map(|w| (w.id.as_str(), w.target.as_str())).collect::<Vec<_>>(),
        [("pr:7", "upstream/main")]
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_new_files_uses_are_read() {
    let d = std::env::temp_dir().join(format!("gm-newfile-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("report.py"),
        "from app.config import load_settings\n\ndef build_report():\n    return load_settings()\n",
    )
    .unwrap();
    std::fs::write(d.join("blob.bin"), b"load_settings\0\x01").unwrap();
    let mut names = breaks::Uses::default();
    read_new_file(&d.join("report.py"), "report.py", &mut names);
    read_new_file(&d.join("blob.bin"), "blob.bin", &mut names);
    names.settle();
    let (file, line) = names.uses("load_settings").expect("the new file uses it");
    assert_eq!((&**file, *line), ("report.py", 1));
    // What it defines isn't a use of something removed elsewhere.
    assert!(names.uses("build_report").is_none());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn hotspot_kinds() {
    assert_eq!(hotspot_kind("web/pnpm-lock.yaml").0, "lockfile");
    assert_eq!(hotspot_kind("app/migrations/0042_x.py").0, "migration");
    assert_eq!(hotspot_kind("CHANGELOG.md").0, "changelog");
    assert_eq!(hotspot_kind("src/nav.ts").0, "registry");
}

/// Two branches add a revision after the same one, a third goes on from another head: the pair is
/// told, with the fix for each, before either merges; when one has, the other is told by its base.
#[test]
fn migrations_on_one_parent_are_caught_in_flight() {
    let d = std::env::temp_dir().join(format!("gm-migrations-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(d.join("db/versions")).unwrap();
    let d = d.canonicalize().unwrap();
    let add = |at: &Path, id: &str, down: &str| {
        std::fs::write(
            at.join(format!("db/versions/{id}.py")),
            format!("revision = \"{id}\"\ndown_revision = {down}\n"),
        )
        .unwrap()
    };
    git(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("db/env.py"), "").unwrap();
    std::fs::write(d.join(".gitignore"), "wt-*\n").unwrap();
    add(&d, "a1", "None");
    add(&d, "b2", "\"a1\"");
    add(&d, "z1", "None");
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    let wt = |name: &str| {
        let at = d.join(format!("wt-{name}"));
        git(&d, &["worktree", "add", "-q", "-b", name, at.to_str().unwrap()]);
        at
    };
    let (isbn, stock, other) = (wt("isbn"), wt("stock"), wt("other"));
    // One committed, one still untracked.
    add(&isbn, "c3", "\"b2\"");
    git(&isbn, &["add", "-A"]);
    git(&isbn, &["commit", "-qm", "isbn"]);
    add(&stock, "d3", "\"b2\"");
    add(&other, "z2", "\"z1\"");
    let project = format!("gm-migrations-{}", d.display());
    let report = || {
        let base = crate::hub::worktrees::default_branch(&d);
        let wts: Vec<Worktree> = crate::hub::worktrees::list(&d)
            .iter()
            .map(|l| crate::hub::worktrees::inspect(l, base.as_deref(), None))
            .collect();
        compute(&project, &d, base.as_deref(), &wts, &[], &|_| 0)
    };
    let r = report();
    let [c] = r.migrations.as_slice() else { panic!("{:?}", r.migrations) };
    let (f, with) = c.seen_by(&|id| Path::new(id) == isbn).unwrap();
    assert_eq!(with.map(Path::new), Some(stock.as_path()));
    assert_eq!(f.fix, "in `db/versions/c3.py`, set `down_revision = \"d3\"` (it is `\"b2\"`)");
    assert!(c.seen_by(&|id| Path::new(id) == other).is_none());
    let events = migrations::events(&r);
    assert_eq!(events.len(), 1);
    assert!(events[0].1.0.contains(&"stock".to_string()), "both branches hear it: {events:?}");

    git(&d, &["merge", "-q", "isbn"]);
    let r = report();
    let [c] = r.migrations.as_slice() else { panic!("{:?}", r.migrations) };
    assert_eq!((c.b.as_deref(), c.target.as_str()), (None, "main"));
    let said = c.for_a.say("`main`", true);
    assert!(said.contains("`git rebase main`") && said.contains("set `down_revision = \"c3\"`"), "{said}");
    // Rebased and still on its old parent: `gm base` says it, until it's moved.
    git(&stock, &["merge", "-q", "main"]);
    assert_eq!(crate::migrations::against_base(&stock, "main").len(), 1);
    add(&stock, "d3", "\"c3\"");
    assert!(crate::migrations::against_base(&stock, "main").is_empty());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn generated_files_are_listed_apart_where_merges_regenerate_them() {
    let d = std::env::temp_dir().join(format!("gm-regenerated-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(d.join(".gittem")).unwrap();
    let d = d.canonicalize().unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    let yaml =
        "generators: [{name: titles, run: cp books.txt titles.txt, inputs: [books.txt], outputs: [titles.txt]}]\n";
    for (f, t) in [(".gittem/generate.yaml", yaml), (".gitignore", "wt-*\n"), ("titles.txt", "a\n")] {
        std::fs::write(d.join(f), t).unwrap();
    }
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    for name in ["one", "two", "three"] {
        let at = d.join(format!("wt-{name}"));
        git(&d, &["worktree", "add", "-q", "-b", name, at.to_str().unwrap()]);
        std::fs::write(at.join("titles.txt"), name).unwrap();
    }
    let report = |project: &str| {
        let base = crate::hub::worktrees::default_branch(&d);
        let wts: Vec<Worktree> = crate::hub::worktrees::list(&d)
            .iter()
            .map(|l| crate::hub::worktrees::inspect(l, base.as_deref(), None))
            .collect();
        compute(&format!("{project}-{}", d.display()), &d, base.as_deref(), &wts, &[], &|_| 0)
    };
    let r = report("off");
    assert_eq!((r.overlaps.len(), r.regenerated.len()), (3, 0));
    assert!(r.hotspots[0].advice.contains("generator `titles`"), "{}", r.hotspots[0].advice);
    let all = crate::generate::load(&d, &crate::generate::Files::read(&d), false).unwrap().generators;
    crate::generate::merges::on(&d, &all).unwrap();
    let r = report("on");
    assert!(r.overlaps.is_empty() && r.hotspots.is_empty(), "{:?}", r.overlaps);
    assert_eq!((r.regenerated[0].path.as_str(), r.regenerated[0].work.len()), ("titles.txt", 3));
    std::fs::remove_dir_all(&d).ok();
}

/// A repository whose worktrees `one` and `two` are compared.
struct Pair(PathBuf);

impl Pair {
    fn new(files: &[(&str, &[u8])]) -> Pair {
        let d = std::env::temp_dir().join(format!("gm-pair-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        let p = Pair(d.canonicalize().unwrap());
        git(&p.0, &["init", "-q", "-b", "main"]);
        p.commit("", files);
        for w in ["one", "two"] {
            git(&p.0, &["worktree", "add", "-q", "-b", w, &format!("wt-{w}")]);
        }
        p
    }

    fn at(&self, w: &str) -> PathBuf {
        if w.is_empty() { self.0.clone() } else { self.0.join(format!("wt-{w}")) }
    }

    fn write(&self, w: &str, files: &[(&str, &[u8])]) {
        for (f, text) in files {
            let f = self.at(w).join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        }
    }

    fn commit(&self, w: &str, files: &[(&str, &[u8])]) {
        self.write(w, files);
        git(&self.at(w), &["add", "-A", "--", ".", ":!wt-*"]);
        git(&self.at(w), &["commit", "-qm", "change"]);
    }

    fn report(&self) -> ConflictReport {
        let base = crate::hub::worktrees::default_branch(&self.0);
        let wts: Vec<Worktree> = crate::hub::worktrees::list(&self.0)
            .iter()
            .filter(|w| !w.main)
            .map(|l| crate::hub::worktrees::inspect(l, base.as_deref(), None))
            .collect();
        compute(&self.0.to_string_lossy(), &self.0, base.as_deref(), &wts, &[], &|_| 0)
    }

    /// Each file both change, with how they meet.
    fn meet(&self) -> Vec<(String, &'static str)> {
        let mut all: Vec<_> =
            self.report().overlaps.into_iter().flat_map(|o| o.files).map(|f| (f.path, f.kind)).collect();
        all.sort();
        all
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn is(all: &[(String, &'static str)], want: &[(&str, &str)]) {
    assert_eq!(all.iter().map(|(p, k)| (p.as_str(), *k)).collect::<Vec<_>>(), want);
}

#[test]
fn a_file_git_cannot_merge_conflicts_as_a_whole() {
    let p = Pair::new(&[
        ("img/logo.png", b"\0logo"),
        ("img/same.png", b"\0same"),
        ("a b/icon.png", b"\0icon"),
        ("rates.csv", b"1\n2\n3\n4\n5\n6\n"),
        ("deps.lock", b"1\n2\n3\n4\n5\n6\n"),
        ("NEWS", b"news\n"),
        (".gitattributes", b"rates.csv merge=binary\ndeps.lock -diff\nNEWS merge=union\n"),
    ]);
    p.commit(
        "one",
        &[
            ("img/logo.png", b"\0one"),
            ("img/cover.png", b"\0one"),
            ("img/same.png", b"\0new"),
            ("a b/icon.png", b"\0one"),
            ("rates.csv", b"one\n2\n3\n4\n5\n6\n"),
            ("deps.lock", b"one\n2\n3\n4\n5\n6\n"),
            ("NEWS", b"one\n"),
        ],
    );
    p.commit("two", &[("img/cover.png", b"\0two"), ("img/same.png", b"\0new"), ("NEWS", b"two\n")]);
    // Not committed yet.
    p.write(
        "two",
        &[
            ("img/logo.png", b"\0two"),
            ("a b/icon.png", b"\0two"),
            ("rates.csv", b"1\n2\n3\n4\n5\ntwo\n"),
            ("deps.lock", b"1\n2\n3\n4\n5\ntwo\n"),
        ],
    );
    is(
        &p.meet(),
        &[
            ("NEWS", "file"),
            ("a b/icon.png", "whole"),
            ("deps.lock", "file"),
            ("img/cover.png", "added"),
            ("img/logo.png", "whole"),
            ("rates.csv", "whole"),
        ],
    );
    assert_eq!(p.report().overlaps[0].risk, "high");

    p.write("two", &[("deps.lock", b"two\n2\n3\n4\n5\n6\n")]);
    git(&p.at("two"), &["commit", "-qam", "lock"]);
    assert!(p.meet().contains(&("deps.lock".into(), "lines")), "`-diff` only hides the lines");

    // The base changed the logo too: both rebase first.
    p.commit("", &[("img/logo.png", b"\0main")]);
    let rep = p.report();
    assert!(rep.work.iter().all(|w| w.base_conflicts == ["img/logo.png"]), "{:?}", rep.work);
    assert_eq!(base_moved(&p.at("one")).unwrap().files, ["img/logo.png"]);
}

#[test]
fn an_edit_follows_a_file_the_other_side_renamed() {
    let text = |at: usize, new: &str| -> Vec<u8> {
        (1..=20).map(|n| if n == at { format!("{new}\n") } else { format!("line {n}\n") }).collect::<String>().into()
    };
    let p = Pair::new(&[("price.py", &text(0, "")), ("tax.py", &text(0, "tax")), ("old.png", b"\0old")]);
    git(&p.at("one"), &["mv", "price.py", "fare.py"]);
    git(&p.at("one"), &["mv", "old.png", "new.png"]);
    p.commit("one", &[("fare.py", &text(5, "one"))]);
    p.commit("two", &[("price.py", &text(15, "two")), ("old.png", b"\0two")]);
    is(&p.meet(), &[("old.png", "file"), ("price.py", "file")]);
    assert_eq!(p.report().overlaps[0].risk, "low");

    p.commit("two", &[("price.py", &text(5, "two"))]);
    is(&p.meet(), &[("old.png", "file"), ("price.py", "lines")]);

    // One deletes what the other renamed.
    git(&p.at("two"), &["rm", "-q", "price.py"]);
    git(&p.at("two"), &["commit", "-qm", "gone"]);
    is(&p.meet(), &[("old.png", "file"), ("price.py", "lines")]);

    // The base renamed a file: an edit elsewhere in it rebases cleanly.
    git(&p.0, &["mv", "tax.py", "vat.py"]);
    p.commit("", &[("vat.py", &text(5, "main"))]);
    p.commit("two", &[("tax.py", &text(15, "two"))]);
    let conflicts = || p.report().work.iter().find(|w| w.label == "two").unwrap().base_conflicts.clone();
    assert!(conflicts().is_empty(), "{:?}", conflicts());
    p.commit("two", &[("tax.py", &text(5, "two"))]);
    assert_eq!(conflicts(), ["tax.py"]);
}

/// The report on a repository of one's own, to compare with `git merge-tree`:
/// `GITTEM_CONFLICTS_REPO=… GITTEM_CONFLICTS_OUT=… cargo test -p gm --bin gm -- --ignored conflicts_of_a_repository`.
/// A repository with a branch `b0…` per edit of line `n` of one file, each in a worktree.
fn many(lines: &[usize]) -> (PathBuf, Vec<Worktree>) {
    let d = std::env::temp_dir().join(format!("gm-many-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    let text = |edit: Option<(usize, usize)>| -> String {
        (0..80)
            .map(|l| if edit.is_some_and(|e| e.1 == l) { format!("{}!\n", edit.unwrap().0) } else { format!("{l}\n") })
            .collect()
    };
    std::fs::write(d.join("a.txt"), text(None)).unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "init"]);
    for (i, line) in lines.iter().enumerate() {
        let w = d.join(format!("w{i}"));
        git(&d, &["worktree", "add", "-q", "-b", &format!("b{i}"), w.to_str().unwrap(), "main"]);
        std::fs::write(w.join("a.txt"), text(Some((i, *line)))).unwrap();
        git(&w, &["commit", "-qam", "edit"]);
    }
    let wts = looked_at(&d);
    (d, wts)
}

fn looked_at(d: &Path) -> Vec<Worktree> {
    let list = crate::hub::worktrees::list(d);
    list.iter().filter(|l| l.path != d).map(|l| crate::hub::worktrees::inspect(l, Some("main"), None)).collect()
}

#[test]
fn a_file_that_many_change_is_compared_for_all_of_them() {
    // 28 on one line, and two that only meet each other.
    let mut lines = vec![5; 28];
    lines.extend([60, 60]);
    let (d, wts) = many(&lines);
    let r = compute("gm-many", &d, Some("main"), &wts, &[], &|_| 0);
    assert_eq!((r.pairs.high, r.pairs.low), (28 * 27 / 2 + 1, 28 * 2));
    let id = |i: usize| d.join(format!("w{i}")).to_string_lossy().into_owned();
    let (a, b) = (id(28), id(29));
    // Theirs is among 379 conflicts, and still in the report.
    assert!(r.overlaps.iter().any(|o| o.risk == "high" && [&o.a, &o.b].contains(&&a) && [&o.a, &o.b].contains(&&b)));
    assert_eq!(r.work.iter().find(|w| w.id == a).map(|w| (w.high, w.low)), Some((1, 28)));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn stacked_branches_meet_only_where_they_part() {
    let (d, _) = many(&[5]);
    let (low, top) = (d.join("w0"), d.join("top"));
    git(&d, &["worktree", "add", "-q", "-b", "top", top.to_str().unwrap(), "b0"]);
    let edit = |w: &Path, from: &str, to: &str| {
        let t = std::fs::read_to_string(w.join("a.txt")).unwrap();
        assert!(t.contains(from), "{from:?}");
        std::fs::write(w.join("a.txt"), t.replacen(from, to, 1)).unwrap();
        git(w, &["commit", "-qam", "edit"]);
    };
    let high = || {
        let r = compute("gm-stack", &d, Some("main"), &looked_at(&d), &[], &|_| 0);
        r.pairs.high
    };
    // The upper one goes on with the lower one's line: git merges both.
    edit(&top, "0!\n", "0! and more\n");
    assert_eq!(high(), 0);
    // The lower one changes that line again after they parted.
    edit(&low, "0!\n", "0! again\n");
    assert_eq!(high(), 1);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn merged_and_copied_branches_are_the_same_work() {
    let (d, _) = many(&[5, 5]);
    let (one, two) = (d.join("w0"), d.join("w1"));
    let put = |w: &Path, f: &str, t: &str| std::fs::write(w.join(f), t).unwrap();
    let commit = |w: &Path| {
        git(w, &["add", "-A"]);
        git(w, &["commit", "-qm", "edit"]);
    };
    let report = || compute("gm-same", &d, Some("main"), &looked_at(&d), &[], &|_| 0);
    assert_eq!(report().pairs.high, 1);

    // The second goes on from a copy of the first's files.
    for w in [&one, &two] {
        for f in ["b.txt", "c.txt", "d.txt"] {
            put(w, f, &format!("{f}\n"));
        }
        commit(w);
    }
    let r = report();
    let id = |w: &Path| w.to_string_lossy().into_owned();
    assert_eq!((r.pairs.high, r.related[&id(&one)][&id(&two)]), (0, "copy"));

    // Nothing differs between them: a copy all the same.
    let mine = std::fs::read_to_string(two.join("a.txt")).unwrap();
    put(&two, "a.txt", &std::fs::read_to_string(one.join("a.txt")).unwrap());
    let r = report();
    assert_eq!((r.overlaps.len(), r.related[&id(&one)][&id(&two)]), (0, "copy"));
    put(&two, "a.txt", &mine);

    // The first is merged as one commit: its branch is done, and the other's own line meets main.
    git(&d, &["merge", "-q", "--squash", "b0"]);
    git(&d, &["commit", "-qm", "all of b0"]);
    let r = report();
    assert!(r.overlaps.is_empty() && r.in_flight.values().all(|ids| *ids == [id(&two)]), "{:?}", r.in_flight);
    let two = r.work.iter().find(|w| w.id == id(&two)).unwrap();
    assert_eq!(two.base_conflicts, ["a.txt"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn what_both_merged_from_the_target_is_not_theirs() {
    let (d, _) = many(&[5]);
    let (low, top) = (d.join("w0"), d.join("top"));
    git(&d, &["worktree", "add", "-q", "-b", "top", top.to_str().unwrap(), "b0"]);
    let main = |line: &str| {
        let t = std::fs::read_to_string(d.join("a.txt")).unwrap();
        std::fs::write(d.join("a.txt"), t.replacen(&format!("\n{line}\n"), &format!("\nmain {line}\n"), 1)).unwrap();
        git(&d, &["commit", "-qam", "main"]);
    };
    // Each takes another state of main in, which changed one place twice.
    main("40");
    git(&low, &["merge", "-q", "--no-edit", "main"]);
    main("41");
    git(&top, &["merge", "-q", "--no-edit", "main"]);
    let r = compute("gm-merged", &d, Some("main"), &looked_at(&d), &[], &|_| 0);
    assert_eq!(r.pairs.high, 0, "{:?}", r.overlaps);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
#[ignore = "needs a repository with worktrees"]
fn conflicts_of_a_repository() {
    let root = PathBuf::from(std::env::var("GITTEM_CONFLICTS_REPO").unwrap());
    let base = crate::hub::worktrees::default_branch(&root);
    let wts: Vec<Worktree> = crate::hub::worktrees::list(&root)
        .iter()
        .map(|l| {
            let mut w = crate::hub::worktrees::inspect(l, None, None);
            let own = format!("{}..HEAD", base.as_deref().unwrap());
            let own = crate::git::read(Path::new(&w.path), &["rev-list", "--count", &own]);
            w.ahead = own.and_then(|n| n.trim().parse().ok()).unwrap_or(0);
            w
        })
        .collect();
    let mut ms = vec![];
    let mut rep = ConflictReport::default();
    for _ in 0..2 {
        rep = compute("measured", &root, base.as_deref(), &wts, &[], &|_| 0);
        ms.push(rep.duration_ms);
    }
    println!("{} pieces of work, {:?}, {} kept, {ms:?} ms", rep.work.len(), rep.pairs, rep.overlaps.len());
    std::fs::write(std::env::var("GITTEM_CONFLICTS_OUT").unwrap(), serde_json::to_string(&rep).unwrap()).unwrap();
}
