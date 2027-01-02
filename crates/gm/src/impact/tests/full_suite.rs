//! A change that can affect every test, and what runs for it.

use super::*;

/// Every test should run, and there is no command for them: that isn't a pass.
#[test]
fn a_full_suite_without_a_command_is_untested() {
    let r = Repo::new("full-suite");
    r.write("setup.cfg", "[tool:pytest]\ntestpaths = tests\n");
    r.write("requirements.txt", "requests==2.1\n");
    r.write("lib/price.py", "def price():\n    return 1\n");
    r.write("tests/test_price.py", "from lib.price import price\n\ndef test_price():\n    assert price()\n");
    r.commit("base");
    let run = |cmd: Option<&str>, plan: bool| {
        crate::cli::quality::affected_tests(&r.0, None, None, cmd, 3, plan, false).unwrap()
    };
    assert_eq!(run(None, false), 0, "nothing changed");
    r.write("requirements.txt", "requests==2.2\n");
    let rep = r.analyze(None, false);
    assert!(rep.full_suite.is_some());
    let why = rep.selection(&rep.runnable_tests(&r.0), None, None).untested.unwrap();
    assert!(why.contains("every test should run") && why.contains("requirements.txt"), "{why}");
    assert_eq!((run(None, false), run(None, true)), (UNTESTED, 0));
    // With a command, the exit code is its own.
    assert_eq!((run(Some("true {tests}"), false), run(Some("exit 3"), false)), (0, 3));
}
