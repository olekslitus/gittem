//! Changed code gittem selects no tests for: what runs for it, and what is said when nothing does.

use super::*;

/// Code in a language gittem selects no tests for: nothing tests it, and it says so, unless the
/// project gives its folder a command.
#[test]
fn code_without_test_selection_runs_its_own_command_or_says_nothing_tested_it() {
    use crate::cli::quality::affected_tests;
    let r = Repo::new("untested");
    r.write("server/src/main/scala/shop/Cart.scala", "class Cart { def total(a: Int) = a }\n");
    r.write("tools/Report.swift", "func report() -> Int { return 1 }\n");
    r.write("lib/price.py", "def price():\n    return 1\n");
    r.write("tests/test_price.py", "from lib.price import price\n\ndef test_price():\n    assert price()\n");
    r.write("README.md", "shop\n");
    r.write("pytest.ini", "[pytest]\n");
    r.commit("base");
    let run = |plan: bool| affected_tests(&r.0, None, None, None, 3, plan, false).unwrap();
    let selected = |rep: &ImpactReport| {
        let command = rep.test_command(&r.0, None);
        (rep.selection(&rep.runnable_tests(&r.0), None, command.as_deref()).untested.is_some(), command)
    };

    r.write("README.md", "the shop\n");
    assert_eq!(run(false), 0, "no code changed");
    r.write("server/src/main/scala/shop/Cart.scala", "class Cart { def total(a: Int) = a + 1 }\n");
    let rep = r.analyze(None, false);
    assert_eq!(selected(&rep), (true, None));
    assert_eq!(rep.uncovered, ["server/src/main/scala/shop/Cart.scala"]);
    assert_eq!((run(false), run(true)), (UNTESTED, 0));

    // Its folder's own command runs, whole, and the exit code is its own.
    let config = "[test.commands]\nserver = \"sh -c 'exit 3' -- {tests}\"\n\".\" = \"pytest -q {tests}\"\n";
    r.write("gittem.toml", config);
    let rep = r.analyze(None, false);
    assert_eq!(selected(&rep), (false, Some("sh -c 'exit 3' --".into())));
    assert!(rep.uncovered.is_empty() && !rep.untraced.is_empty());
    assert_eq!(rep.plan[0].package.as_deref(), Some("server"));
    assert_eq!(run(false), 3);

    // A command of one's own runs instead: it covers nothing of that folder.
    let own = |rep: &ImpactReport, cmd: &str| {
        let command = rep.test_command(&r.0, Some(cmd));
        let sel = rep.selection(&rep.runnable_tests(&r.0), Some(cmd), command.as_deref());
        (command, sel.uncovered, sel.untested.is_some())
    };
    assert_eq!(own(&rep, "pytest {tests}"), (None, 1, true));
    let full = ImpactReport { full_suite: Some("x".into()), ..rep.clone() };
    assert_eq!(own(&full, "pytest {tests}"), (Some("pytest".into()), 1, false));

    // The root's command is for the Python tests: it says nothing about other code.
    r.write("tools/Report.swift", "func report() -> Int { return 2 }\n");
    let rep = r.analyze(None, false);
    assert_eq!(rep.uncovered, ["tools/Report.swift"]);
    assert_eq!(rep.commands, ["sh -c 'exit 3' --"]);
    // One that takes no files is for everything in its folder.
    r.write("gittem.toml", "[test.commands]\n\".\" = \"make test\"\n");
    let rep = r.analyze(None, false);
    assert_eq!((rep.uncovered.len(), rep.commands.clone()), (0, vec!["make test".to_string()]));
    // With tests selected beside it, theirs is the exit code, and the rest is still named.
    r.write("gittem.toml", "[test.commands]\n\"lib\" = \"true\"\n");
    r.write("lib/price.py", "def price():\n    return 2\n");
    let rep = r.analyze(None, false);
    assert_eq!((selected(&rep).0, rep.uncovered.len()), (false, 2));

    // Each runs by itself: one that changes the folder, or exits, leaves the next alone.
    let config =
        "[test.commands]\nserver = \"cd server && touch ran && exit 0\"\ntools = \"cd tools && touch ran && exit 5\"\n";
    r.write("gittem.toml", config);
    r.git(&["checkout", "-q", "lib"]);
    assert_eq!(run(false), 5);
    assert!(r.0.join("server/ran").exists() && r.0.join("tools/ran").exists());
    // pytest without a test is a failure when it is a whole suite's command.
    r.write("gittem.toml", "[test.commands]\nserver = \"pytest -q\"\n");
    assert_eq!(r.analyze(None, false).test_command(&r.0, None).as_deref(), Some("pytest -q"));
    // The tests of a folder without a package of its own run with the root's command.
    r.write("gittem.toml", "[test.commands]\n\".\" = \"pytest -q {tests}\"\ntests = \"make check\"\n");
    assert_eq!(r.analyze(None, false).uncovered.len(), 2);
    // A command for the tests in its folder isn't one for other code there, package or not.
    r.write("server/test_health.py", "def test_health():\n    pass\n");
    r.write("gittem.toml", "[test.commands]\nserver = \"pytest server {tests}\"\n");
    assert_eq!(r.analyze(None, false).uncovered.len(), 2);
    // A whole suite that finds no test fails, also beside selected tests and in a full run.
    r.write("gittem.toml", "[test.commands]\n\".\" = \"pytest\"\n");
    let rep = r.analyze(None, false);
    assert!(rep.full_suite.is_none(), "{:?}", rep.full_suite);
    assert!(rep.plan[0].tests.contains(&"server/test_health.py".into()), "{:?}", rep.plan);
    for rep in [rep.clone(), ImpactReport { full_suite: Some("x".into()), ..rep }] {
        assert_eq!(rep.test_command(&r.0, None).as_deref(), Some("pytest"));
    }
    // So does a suite whose command is the one gittem picks for the selected tests.
    r.write("gittem.toml", "[test.commands]\nserver = \"pytest server/test_health.py\"\n");
    let command = r.analyze(None, false).test_command(&r.0, None);
    assert_eq!(command.as_deref(), Some("pytest server/test_health.py"));
}
