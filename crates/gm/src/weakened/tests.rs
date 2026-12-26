//! What counts as weakening a test, in each language, and what is only a move or a rename.

use std::path::PathBuf;

use super::*;

fn says(path: &str, before: &str, after: &str) -> Vec<String> {
    let of = |t: &str| cases::read(path, t).into_iter().map(|c| (path, c)).collect::<Vec<_>>();
    compare(&of(before), &of(after)).iter().map(Weakened::say).collect()
}

#[test]
fn finds_new_skips_in_each_language() {
    // (file, a test that runs, the same one skipped, how it says so)
    let cases = [
        (
            "test_a.py",
            "def test_a():\n    assert f() == 1\n",
            "@pytest.mark.skip(reason='x')\ndef test_a():\n    assert f() == 1\n",
            "@pytest.mark.skip(reason='x')",
        ),
        (
            "test_a.py",
            "def test_a():\n    assert f() == 1\n",
            "@pytest.mark.xfail\ndef test_a():\n    assert f() == 1\n",
            "@pytest.mark.xfail",
        ),
        (
            "test_a.py",
            "class TestA(TestCase):\n    def test_a(self):\n        self.assertEqual(f(), 1)\n",
            "@unittest.skip('x')\nclass TestA(TestCase):\n    def test_a(self):\n        self.assertEqual(f(), 1)\n",
            "@unittest.skip('x')",
        ),
        (
            "test_a.py",
            "def test_a():\n    assert f() == 1\n",
            "def test_a():\n    pytest.skip('later')\n    assert f() == 1\n",
            "pytest.skip('later')",
        ),
        (
            "test_a.py",
            "def test_a():\n    assert f() == 1\n",
            "pytestmark = pytest.mark.skip\ndef test_a():\n    assert f() == 1\n",
            "pytestmark = pytest.mark.skip",
        ),
        (
            "a.test.ts",
            "it('a', () => { expect(f()).toBe(1) })",
            "it.skip('a', () => { expect(f()).toBe(1) })",
            "it.skip",
        ),
        (
            "a.test.ts",
            "describe('d', () => { it('a', () => { expect(f()).toBe(1) }) })",
            "describe.skip('d', () => { it('a', () => { expect(f()).toBe(1) }) })",
            "describe.skip",
        ),
        (
            "a.test.ts",
            "test.each([1, 2])('a %s', (n) => { expect(f(n)).toBe(1) })",
            "test.skip.each([1, 2])('a %s', (n) => { expect(f(n)).toBe(1) })",
            "test.skip",
        ),
        ("a.test.js", "it('a', () => { expect(f()).toBe(1) })", "it.todo('a')", "it.todo"),
        (
            "a_test.go",
            "package a\nfunc TestA(t *testing.T) {\n\tif f() != 1 { t.Fatal(\"x\") }\n}\n",
            "package a\nfunc TestA(t *testing.T) {\n\tt.Skip(\"flaky\")\n\tif f() != 1 { t.Fatal(\"x\") }\n}\n",
            "t.Skip(\"flaky\")",
        ),
        (
            "src/a.rs",
            "mod tests {\n    #[test]\n    fn a() { assert_eq!(f(), 1); }\n}\n",
            "mod tests {\n    #[test]\n    #[ignore = \"slow\"]\n    fn a() { assert_eq!(f(), 1); }\n}\n",
            "#[ignore = \"slow\"]",
        ),
        (
            "ATests.cs",
            "class A {\n  [Fact]\n  public void Adds() { Assert.Equal(1, F()); }\n}\n",
            "class A {\n  [Fact(Skip = \"x\")]\n  public void Adds() { Assert.Equal(1, F()); }\n}\n",
            "[Fact(Skip = \"x\")]",
        ),
        (
            "ATest.java",
            "class ATest {\n  @Test\n  void adds() { assertEquals(1, f()); }\n}\n",
            "class ATest {\n  @Disabled(\"x\")\n  @Test\n  void adds() { assertEquals(1, f()); }\n}\n",
            "@Disabled(\"x\") @Test",
        ),
        (
            "ATest.kt",
            "class ATest {\n  @Test\n  fun adds() { assertEquals(1, f()) }\n}\n",
            "class ATest {\n  @Ignore\n  @Test\n  fun adds() { assertEquals(1, f()) }\n}\n",
            "@Ignore @Test",
        ),
        (
            "a_spec.rb",
            "describe 'd' do\n  it 'adds' do\n    expect(f).to eq(1)\n  end\nend\n",
            "describe 'd' do\n  xit 'adds' do\n    expect(f).to eq(1)\n  end\nend\n",
            "xit",
        ),
        (
            "a_test.rb",
            "class A < Minitest::Test\n  def test_a\n    assert_equal 1, f\n  end\nend\n",
            "class A < Minitest::Test\n  def test_a\n    skip 'x'\n    assert_equal 1, f\n  end\nend\n",
            "skip 'x'",
        ),
        (
            "ATest.php",
            "<?php\nclass ATest extends TestCase {\n  public function testA() { $this->assertSame(1, f()); }\n}\n",
            "<?php\nclass ATest extends TestCase {\n  public function testA() { $this->markTestSkipped('x'); $this->assertSame(1, f()); }\n}\n",
            "$this->markTestSkipped('x');",
        ),
    ];
    for (path, before, after, how) in cases {
        assert_eq!(cases::read(path, before).len(), 1, "{path}: {before}");
        let said = says(path, before, after);
        assert_eq!(said.len(), 1, "{path}: {after}: {said:?}");
        assert!(said[0].ends_with(&format!("is skipped now (`{how}`)")), "{path}: {said:?}");
        assert!(says(path, after, before).is_empty(), "{path}: running it again is no loss");
        assert!(says(path, "", after).is_empty(), "{path}: a new one that is skipped took nothing away");
        // Gone, or left with nothing it checks.
        assert!(says(path, before, "")[0].ends_with("is gone"), "{path}");
        assert!(says(path, after, "").is_empty(), "{path}: it didn't run before");
    }
}

#[test]
fn what_skips_a_test_only_somewhere_is_no_loss() {
    let py = "def test_a():\n    assert f() == 1\n";
    for mark in [
        "@pytest.mark.skipif(sys.platform == 'win32', reason='x')",
        "@pytest.mark.xfail(sys.version_info < (3, 9), reason='x')",
        "@unittest.skipUnless(HAS_X, 'x')",
    ] {
        assert!(says("test_a.py", py, &format!("{mark}\n{py}")).is_empty(), "{mark}");
    }
    let go =
        |more: &str| format!("package a\nfunc TestA(t *testing.T) {{\n{more}\tif f() != 1 {{ t.Fatal(\"x\") }}\n}}\n");
    assert!(says("a_test.go", &go(""), &go("\tif testing.Short() { t.Skip(\"slow\") }\n")).is_empty());
    let pw = "test('a', async ({ page }) => { test.skip(isMobile, 'x'); await expect(page).toHaveURL('/') })";
    assert_eq!(cases::read("a.spec.ts", pw).len(), 1);
    assert!(says("a.spec.ts", "test('a', async ({ page }) => { await expect(page).toHaveURL('/') })", pw).is_empty());
}

#[test]
fn a_moved_or_renamed_test_isnt_gone() {
    let a = "def test_total():\n    cart = Cart([3, 4])\n    assert cart.total() == 7\n";
    assert!(says("test_a.py", a, &a.replace("test_total", "test_sums_up")).is_empty());
    assert!(says("test_a.py", a, &format!("class TestCart:\n    {}", a.replace('\n', "\n    "))).is_empty());
    // Renamed and touched up.
    assert!(
        says("test_a.py", a, "def test_sum():\n    cart = Cart([3, 4])\n    assert cart.total() == 7, 'sum'\n")
            .is_empty()
    );
    let does = "it('clears the cart', () => { const c = cart(3); c.clear(); expect(c.size).toBe(0) })";
    let not = "it('does not clear the cart', () => { const c = cart(3); c.clear(); expect(c.items).toEqual([3]) })";
    assert!(says("a.test.ts", does, not).is_empty());
    // Another one in its place.
    let other =
        "def test_name():\n    user = login('sam')\n    page = open_page(user)\n    assert 'sam' in page.title\n";
    assert_eq!(says("test_a.py", a, other), ["test `test_total` is gone"]);
    // Another expected value is what a change of behaviour looks like.
    assert!(says("test_a.py", a, &a.replace("== 7", "== 8")).is_empty());
}

#[test]
fn a_test_left_without_its_assertion_and_one_that_runs_alone() {
    let a = "it('a', () => { const x = f(); expect(x).toBe(1) })\nit('b', () => { expect(g()).toBe(2) })\n";
    assert_eq!(says("a.test.ts", a, &a.replace("expect(x).toBe(1)", "")), ["test `a` has no assertion any more"]);
    assert!(says("a.test.ts", a, &a.replace("expect(x).toBe(1)", "checkTotal(x)")).is_empty());
    assert_eq!(
        says("a.test.ts", a, &a.replace("it('b'", "it.only('b'")),
        ["`b` is marked to run alone (`only`), so the file's other tests don't run"]
    );
}

struct Repo(PathBuf);

impl Repo {
    fn new(files: &[(&str, &str)]) -> Repo {
        let d = std::env::temp_dir().join(format!("gm-weak-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        let r = Repo(d);
        r.git(&["init", "-q", "-b", "main"]);
        files.iter().for_each(|(p, t)| r.write(p, t));
        r.commit("feat: start");
        r.git(&["checkout", "-q", "-b", "work"]);
        r
    }

    fn git(&self, args: &[&str]) {
        git::run(&self.0, &[&["-c", "user.name=t", "-c", "user.email=t@localhost"], args].concat()).unwrap();
    }

    fn write(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn found(&self) -> crate::checks::CheckReport {
        crate::checks::run(&self.0, Mode::Change, Some("main")).unwrap()
    }

    fn says(&self) -> Vec<String> {
        self.found().weakened.iter().map(Weakened::say).collect()
    }
}

use crate::checks::Mode;

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const CART: &str = "def total(items):\n    return sum(items)\n\n\ndef largest(items):\n    return max(items)\n";
const TESTS: &str = "import unittest\nfrom src.cart import largest, total\n\n\nclass CartTest(unittest.TestCase):\n    def test_total(self):\n        self.assertEqual(total([1, 2]), 3)\n\n    def test_empty(self):\n        self.assertEqual(total([]), 0)\n\n    def test_largest(self):\n        self.assertEqual(largest([1, 2]), 2)\n";

#[test]
fn a_change_that_breaks_code_and_its_tests_is_told_both() {
    let r = Repo::new(&[("src/cart.py", CART), ("tests/test_cart.py", TESTS)]);
    assert!(r.found().weakened.is_empty());
    r.write("src/cart.py", &CART.replace("sum(items)", "sum(items) + 1"));
    let empty = "    def test_empty(self):\n        self.assertEqual(total([]), 0)\n\n";
    let skipped =
        TESTS.replace(empty, "").replace("    def test_total", "    @unittest.skip('later')\n    def test_total");
    r.write("tests/test_cart.py", &skipped);
    let also = "It names `src/cart.py:total`, which this change edits too";
    let want = [
        format!("test `CartTest > test_total` is skipped now (`@unittest.skip('later')`). {also}"),
        format!("test `CartTest > test_empty` is gone. {also}"),
    ];
    assert_eq!(r.says(), want);
    let rep = r.found();
    let c = rep.checks.iter().find(|c| c.def.id == check::ID).unwrap();
    assert_eq!((c.status.as_str(), c.def.severity.as_str(), rep.ok), ("fail", "warn", rep.ok));

    // A reason in the commit, or next to the test.
    r.commit("fix: count one more\n\ngittem-allow: weakened-tests the empty cart can't happen any more");
    assert!(r.says().is_empty());
    r.write(
        "tests/test_cart.py",
        &skipped.replace("    def test_largest", "    @unittest.skip('x')\n    def test_largest"),
    );
    // The commit's reason was for what it did, and it covers its files.
    assert!(r.says().is_empty());
}

#[test]
fn a_reason_next_to_the_test_or_an_error_by_the_project() {
    let r = Repo::new(&[("src/cart.py", CART), ("tests/test_cart.py", TESTS)]);
    let mark =
        |c: &str| TESTS.replace("    def test_total", &format!("{c}    @unittest.skip('x')\n    def test_total"));
    r.write("tests/test_cart.py", &mark(""));
    assert_eq!(r.says().len(), 1);
    r.write("tests/test_cart.py", &mark("    # gittem-allow: weakened-tests needs the new API\n"));
    assert!(r.says().is_empty());
    r.write("tests/test_cart.py", &mark(""));
    r.write(
        "gittem.toml",
        "[[checks]]\nid = 'keep-tests'\ndescription = 'x'\nkind = 'weakened_tests'\nseverity = 'error'\n",
    );
    let rep = r.found();
    assert_eq!((rep.ok, rep.weakened.len()), (Some(false), 1), "{:?}", rep.parse_errors);
    r.write(
        "gittem.toml",
        "[[checks]]\nid = 'keep-tests'\ndescription = 'x'\nkind = 'weakened_tests'\nenabled = false\n",
    );
    assert!(r.found().weakened.is_empty());
}

#[test]
fn tests_that_move_or_go_with_their_code() {
    let r = Repo::new(&[("src/cart.py", CART), ("tests/test_cart.py", TESTS)]);
    r.write("tests/unit/test_cart.py", TESTS);
    std::fs::remove_file(r.0.join("tests/test_cart.py")).unwrap();
    assert!(r.says().is_empty(), "{:?}", r.says());
    let less = "    def test_largest(self):\n        self.assertEqual(largest([1, 2]), 2)\n";
    r.write("tests/unit/test_cart.py", &TESTS.replace(less, ""));
    r.write("src/cart.py", &CART[..CART.find("\n\ndef largest").unwrap()]);
    let rep = r.found();
    assert!(rep.weakened.is_empty(), "{:?}", r.says());
    let c = rep.checks.iter().find(|c| c.def.id == check::ID).unwrap();
    assert_eq!(c.note.as_deref(), Some("1 test went with the code they were for"));
}

#[test]
fn a_test_file_goes_with_the_source_it_is_named_after() {
    let spec = "describe 'cookies' do\n  it 'keeps them' do\n    expect(jar.all).to eq([])\n  end\nend\n";
    let r = Repo::new(&[
        ("lib/cookie_jar.rb", "class Jar\n  def all\n    []\n  end\nend\n"),
        ("spec/cookie_jar_spec.rb", spec),
    ]);
    std::fs::remove_file(r.0.join("spec/cookie_jar_spec.rb")).unwrap();
    assert_eq!(r.says(), ["test `cookies > keeps them` is gone"]);
    std::fs::remove_file(r.0.join("lib/cookie_jar.rb")).unwrap();
    assert!(r.says().is_empty());
}

#[test]
fn a_method_ties_a_test_to_it_only_with_its_class() {
    let code = "class Store:\n    def get(self, key):\n        return self.items[key]\n";
    let test = "def test_page():\n    page = client.get('/')\n    assert page.ok\n";
    let r = Repo::new(&[
        ("src/store.py", code),
        ("tests/test_page.py", test),
        ("tests/test_store.py", &test.replace("client", "Store()")),
    ]);
    r.write("src/store.py", &code.replace("self.items[key]", "self.items.pop(key)"));
    r.write("tests/test_page.py", "");
    r.write("tests/test_store.py", "");
    assert_eq!(
        r.says(),
        [
            "test `test_page` is gone. It names `src/store.py:get`, which this change edits too",
            "test `test_page` is gone"
        ]
    );
}

#[test]
fn another_tools_options_leave_no_tests_out() {
    let make = "lint:\n\tflake8 src\ntest:\n\tpytest tests\n";
    let toml = "[tool.pytest.ini_options]\naddopts = [\n  \"-q\",\n]\n";
    let r = Repo::new(&[("Makefile", make), ("pyproject.toml", toml), (".github/workflows/ci.yml", CI)]);
    r.write("Makefile", &make.replace("flake8 src", "flake8 src --exclude=gen"));
    r.write(".github/workflows/ci.yml", &format!("{CI}      - run: mypy --exclude gen src\n"));
    assert!(r.says().is_empty(), "{:?}", r.says());
    r.write("Makefile", &make.replace("pytest tests", "pytest tests --deselect=tests/a.py"));
    r.write("pyproject.toml", &toml.replace("  \"-q\",", "  \"-q\",\n  \"--ignore=tests/slow\","));
    let mut said = r.says();
    said.sort();
    let left = |o: &str| format!("the test run gets `{o}`, which leaves tests out");
    assert_eq!(said, [left("--deselect=tests/a.py"), left("--ignore=tests/slow")]);
}

#[test]
fn settings_and_workflows_that_collect_fewer() {
    let ci = "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: pytest -q\n      - run: npx vitest run\n";
    let toml = "[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\n";
    let r = Repo::new(&[
        (".github/workflows/ci.yml", ci),
        ("pyproject.toml", toml),
        ("package.json", "{\"scripts\": {\"test\": \"jest\"}}\n"),
    ]);
    r.write(
        ".github/workflows/ci.yml",
        &ci.replace("pytest -q", "pytest -q --ignore=tests/slow").replace("      - run: npx vitest run\n", ""),
    );
    r.write("pyproject.toml", &toml.replace("[\"tests\"]", "[\"tests/unit\"]"));
    r.write("package.json", "{\"scripts\": {\"test\": \"jest --testPathIgnorePatterns e2e\"}}\n");
    let mut said = r.says();
    said.sort();
    assert_eq!(
        said,
        [
            "`testpaths`, which says what the runner takes for tests, is another now",
            "no workflow runs `npx vitest run` any more",
            "the test run gets `--ignore=tests/slow`, which leaves tests out",
            "the test run gets `--testPathIgnorePatterns e2e`, which leaves tests out",
        ]
    );
}

const CI: &str =
    "on: pull_request\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: python3 -m unittest\n";
const RULE: &str = "[[checks]]\nid = 'tests-stay'\ndescription = 'x'\nkind = 'weakened_tests'\nseverity = 'error'\n";

#[test]
fn a_verified_result_holds_them_and_an_error_is_a_step() {
    let r = Repo::new(&[("src/cart.py", CART), ("tests/test_cart.py", TESTS), (".github/workflows/ci.yml", CI)]);
    r.write("tests/test_cart.py", &TESTS.replace("    def test_total", "    @unittest.skip('x')\n    def test_total"));
    let opts = crate::verify::Options { base: Some("main".into()), ..Default::default() };
    let plan = crate::verify::plan(&r.0, &opts).unwrap();
    let want = "tests/test_cart.py:7: test `CartTest > test_total` is skipped now (`@unittest.skip('x')`)";
    assert_eq!(plan.weakened, [want]);
    assert!(plan.steps.iter().all(|s| s.job != "tests-stay"));
    assert!(crate::verify::render_plan(&plan).contains(want));

    let out = serde_json::json!({ "plan": plan, "ran": [], "ok": true });
    let rec = crate::verified::from_outcome(&out, &r.0, "c", "t", "2026-01-01T00:00:00Z", None);
    assert_eq!(rec.weakened, [want]);
    assert!(crate::verified::render(&rec, true, "this hub").contains(want));

    r.write("gittem.toml", RULE);
    let plan = crate::verify::plan(&r.0, &opts).unwrap();
    let step = plan.steps.iter().find(|s| s.job == "tests-stay").unwrap();
    assert!(step.command.as_deref().unwrap().starts_with("gm check --only tests-stay --base "));
}

#[test]
fn a_pull_request_is_judged_by_its_last_commit_and_the_base_branchs_rules() {
    let judged = |rule: bool| {
        let mut files = vec![("src/cart.py", CART), ("tests/test_cart.py", TESTS)];
        files.extend(rule.then_some(("gittem.toml", RULE)));
        let r = Repo::new(&files);
        let less = "    def test_largest(self):\n        self.assertEqual(largest([1, 2]), 2)\n";
        r.write("tests/test_cart.py", &TESTS.replace(less, ""));
        r.commit("test: less");
        // The checkout is somewhere else by then.
        let head = git::read_trimmed(&r.0, &["rev-parse", "HEAD"]).unwrap();
        r.git(&["checkout", "-q", "main"]);
        let mut f = crate::ready::Facts {
            base: "main".into(),
            head,
            files: vec!["tests/test_cart.py".into()],
            files_complete: true,
            ..Default::default()
        };
        crate::ready::obligations(&r.0, &mut f);
        (f.owed, f.notes)
    };
    let said = vec!["tests/test_cart.py: test `CartTest > test_largest` is gone".to_string()];
    assert_eq!(judged(false), (vec![], said.clone()));
    assert_eq!(judged(true), (said, vec![]));
}
