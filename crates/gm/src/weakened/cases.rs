//! The test cases of a file, as each language's common test libraries write them: their names,
//! whether something skips them for good, and whether they check anything.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use tree_sitter::{Node, Parser};

use crate::index::Lang;

#[derive(Debug, Clone)]
pub struct Case {
    pub name: String,
    /// The class or the `describe` blocks it is in.
    pub within: Vec<String>,
    pub line: usize,
    /// What skips it, as written. Not what skips it only somewhere, such as `skipif`.
    pub skip: Option<String>,
    /// `it.only`: the file's other tests don't run.
    pub only: bool,
    /// It has an assertion that is written as one.
    pub asserts: bool,
    /// Something in it may check, such as a helper named `check_total`.
    pub may_check: bool,
    /// The words and signs of its body, without comments, and how often each is there.
    pub tokens: HashMap<String, usize>,
    pub names: BTreeSet<String>,
}

impl Case {
    pub fn full(&self) -> String {
        self.within.iter().chain([&self.name]).cloned().collect::<Vec<_>>().join(" > ")
    }

    /// How many words two names share, 0 to 1: `does not clear the cart`, `clears the cart`.
    pub fn named_alike(&self, o: &Case) -> f64 {
        let words = |s: &str| -> BTreeSet<String> {
            let mut out = String::new();
            for c in s.chars() {
                if c.is_uppercase() || !c.is_alphanumeric() {
                    out.push(' ');
                }
                out.extend(c.to_lowercase().filter(|c| c.is_alphanumeric()));
            }
            out.split_whitespace().filter(|w| *w != "test").map(String::from).collect()
        };
        let (a, b) = (words(&self.name), words(&o.name));
        if a.is_empty() || b.is_empty() {
            0.0
        } else {
            2.0 * a.intersection(&b).count() as f64 / (a.len() + b.len()) as f64
        }
    }

    /// How much of two bodies is the same, 0 to 1.
    pub fn alike(&self, o: &Case) -> f64 {
        let size = |t: &HashMap<String, usize>| t.values().sum::<usize>();
        let both: usize = self.tokens.iter().map(|(w, n)| *n.min(o.tokens.get(w).unwrap_or(&0))).sum();
        let all = size(&self.tokens) + size(&o.tokens);
        if all == 0 { 0.0 } else { 2.0 * both as f64 / all as f64 }
    }
}

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}

re!(
    ASSERTS,
    r"(?x)\b(assert\w*|expect\w*|should|must_\w+|raises|toThrow|panic!|unreachable!)\b | \.assert\w* | \bAssert\. | \bt\.(Error|Fatal|Fail)\w*\( | \brequire\.\w+\(t\b | \bis\.\w+\("
);
re!(
    MAY_CHECK,
    r"(?i)assert|expect|should|must|raise|throw|panic|check|verif|valid|ensure|compare|require|snapshot|\bt\b|\?|unwrap"
);
re!(
    PY_SKIP,
    r#"^@(?:pytest\.)?(?:mark\.skip\b|mark\.xfail\s*(?:$|\(\s*(?:\)|["']|reason|strict|raises|run))|(?:unittest\.)?skip\s*\(|(?:unittest\.)?expectedFailure\b)"#
);
re!(PY_FILE_SKIP, r"^pytestmark\s*=\s*\[?\s*pytest\.mark\.skip\b|^pytest\.skip\(.*allow_module_level");
re!(
    BODY_SKIP,
    r"^(?:return\s+|raise\s+)?(?:pytest\.(?:skip|xfail)\(|self\.skipTest\(|raise\s+(?:unittest\.)?SkipTest|t\.Skip(?:Now|f)?\(|this\.skip\(\)|(?:test|it)\.(?:skip|fixme)\(\)|(?:\$this->|self::)?markTestSkipped\(|(?:\$this->|self::)markTestIncomplete\(|Assert\.(?:Ignore|Inconclusive)\(|skip(?:$|\s|\()|pending(?:$|\s|\())"
);
re!(CS_TEST, r"^\[\s*(?:\w+\.)*(?:\w*Fact|\w*Theory|Test|TestCase|TestCaseSource|TestMethod|DataTestMethod)\b");
re!(CS_SKIP, r"\bSkip\s*=|\bIgnore\b|\bExplicit\b");
re!(JVM_TEST, r"@(?:\w+\.)*(?:Test|ParameterizedTest|RepeatedTest|TestFactory|Property)\b");
re!(JVM_SKIP, r"@(?:\w+\.)*(?:Disabled|Ignore)\b");
re!(RS_TEST, r"^#\[\s*(?:\w+::)*(?:test|rstest|test_case|quickcheck|proptest|test_log)\b");
re!(RS_SKIP, r"^#\[\s*ignore\b");

struct Reader<'a> {
    lang: Lang,
    src: &'a str,
    out: Vec<Case>,
}

/// What the blocks around a test say about it.
#[derive(Clone, Default)]
struct Around {
    within: Vec<String>,
    skip: Option<String>,
    only: bool,
}

fn one_line(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 80 { s.chars().take(77).collect::<String>() + "…" } else { s }
}

/// The parts of `it.skip.each(rows)`: `it`, `skip`, `each`.
fn callee(text: &str) -> Vec<&str> {
    let end = text.find(['(', '`', '<', '\n']).unwrap_or(text.len());
    text[..end].split('.').map(str::trim).collect()
}

const JS_MODS: &[&str] = &[
    "skip",
    "only",
    "todo",
    "fails",
    "failing",
    "fixme",
    "each",
    "for",
    "concurrent",
    "sequential",
    "parallel",
    "serial",
    "skipIf",
    "runIf",
    "shuffle",
];

impl<'a> Reader<'a> {
    fn text(&self, n: Node) -> &'a str {
        n.utf8_text(self.src.as_bytes()).unwrap_or("")
    }

    fn name(&self, n: Node) -> Option<&'a str> {
        n.child_by_field_name("name").map(|x| self.text(x)).filter(|s| !s.is_empty())
    }

    fn children<'t>(n: Node<'t>) -> Vec<Node<'t>> {
        n.named_children(&mut n.walk()).collect()
    }

    /// The statements of a body, through the block node each grammar has around them.
    fn statements<'t>(body: Node<'t>) -> Vec<Node<'t>> {
        let inner = Self::children(body);
        match inner.as_slice() {
            [one] if matches!(one.kind(), "statement_list" | "block" | "body_statement" | "statements") => {
                Self::children(*one)
            }
            _ => inner,
        }
    }

    fn add(&mut self, name: &str, at: Node, body: Option<Node>, skip: Option<String>, only: bool, around: &Around) {
        let text = body.map_or("", |b| self.text(b));
        let skip = skip.or_else(|| {
            let lines = body.map(Self::statements).unwrap_or_default();
            lines.iter().map(|s| self.text(*s)).find(|t| BODY_SKIP.is_match(t)).map(one_line)
        });
        let (mut tokens, mut names) = (HashMap::new(), BTreeSet::new());
        if let Some(b) = body {
            self.words(b, &mut tokens, &mut names);
        }
        self.out.push(Case {
            name: name.to_string(),
            within: around.within.clone(),
            line: at.start_position().row + 1,
            skip: skip.or_else(|| around.skip.clone()),
            only: only || around.only,
            asserts: ASSERTS.is_match(text),
            may_check: MAY_CHECK.is_match(text),
            tokens,
            names,
        });
    }

    fn words(&self, n: Node, tokens: &mut HashMap<String, usize>, names: &mut BTreeSet<String>) {
        if n.kind().contains("comment") {
            return;
        }
        if n.child_count() == 0 {
            let t = self.text(n);
            if crate::index::is_ident(n.kind()) {
                names.insert(t.to_string());
            }
            if !t.trim().is_empty() {
                *tokens.entry(t.to_string()).or_default() += 1;
            }
            return;
        }
        for c in n.children(&mut n.walk()) {
            self.words(c, tokens, names);
        }
    }

    fn walk(&mut self, n: Node, around: &Around) {
        for c in Self::children(n) {
            self.visit(c, around);
        }
    }

    fn visit(&mut self, n: Node, around: &Around) {
        match self.lang {
            Lang::Python => self.python(n, around),
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => self.js(n, around),
            Lang::Go => self.go(n),
            Lang::Rust => self.rust(n, around),
            Lang::CSharp | Lang::Java | Lang::Kotlin | Lang::Php => self.classes(n, around),
            Lang::Ruby => self.ruby(n, around),
            Lang::C => {}
        }
    }

    fn inside(&self, around: &Around, name: &str, skip: Option<String>, only: bool) -> Around {
        let mut a = around.clone();
        a.within.push(name.to_string());
        a.skip = skip.or(a.skip);
        a.only |= only;
        a
    }

    fn python(&mut self, n: Node, around: &Around) {
        let (def, skip) = if n.kind() == "decorated_definition" {
            let parts = Self::children(n);
            let skip =
                parts.iter().filter(|c| c.kind() == "decorator").map(|c| self.text(*c)).find(|t| PY_SKIP.is_match(t));
            (n.child_by_field_name("definition").unwrap_or(n), skip.map(one_line))
        } else {
            (n, None)
        };
        match def.kind() {
            "function_definition" => {
                if let Some(name) = self.name(def).filter(|x| x.starts_with("test")) {
                    self.add(name, def, def.child_by_field_name("body"), skip, false, around);
                }
            }
            "class_definition" => {
                if let (Some(name), Some(body)) = (self.name(def), def.child_by_field_name("body")) {
                    let a = self.inside(around, name, skip, false);
                    self.walk(body, &a);
                }
            }
            "if_statement" | "try_statement" | "block" | "else_clause" | "with_statement" => self.walk(def, around),
            _ => {}
        }
    }

    fn js(&mut self, n: Node, around: &Around) {
        if n.kind() != "call_expression" {
            // Tests are called at the top, in a `describe`, a loop or an `if`: not in other functions.
            if !matches!(n.kind(), "function_declaration" | "class_declaration" | "import_statement") {
                self.walk(n, around);
            }
            return;
        }
        let (Some(f), Some(args)) = (n.child_by_field_name("function"), n.child_by_field_name("arguments")) else {
            return;
        };
        let parts = callee(self.text(f));
        let (root, mut mods) = (parts[0], &parts[1..]);
        let suite = matches!(root, "describe" | "context" | "suite" | "xdescribe" | "fdescribe")
            || (root == "test" && mods.first() == Some(&"describe"));
        if root == "test" && suite {
            mods = &mods[1..];
        }
        let test = matches!(root, "it" | "test" | "specify" | "xit" | "xtest" | "fit");
        if !(suite || test) || !mods.iter().all(|m| JS_MODS.contains(m)) {
            self.walk(n, around);
            return;
        }
        let args = Self::children(args);
        let title = |a: &Node| {
            matches!(a.kind(), "string" | "template_string" | "binary_expression" | "identifier" | "member_expression")
        };
        let Some(first) = args.first().filter(|a| title(a)) else { return };
        let body =
            args.iter().rev().find(|a| matches!(a.kind(), "arrow_function" | "function_expression" | "function"));
        let name = self.text(*first).trim_matches(['"', '\'', '`']).to_string();
        let off = mods.iter().find(|m| matches!(**m, "skip" | "todo" | "fails" | "failing" | "fixme"));
        // Playwright's `test.skip(isMobile, "why")` in a body, or a title and nothing to run.
        if body.is_none() && first.kind() != "string" && first.kind() != "template_string" {
            return;
        }
        let skip = off.map(|m| format!("{root}.{m}")).or_else(|| root.starts_with('x').then(|| root.to_string()));
        let only = mods.contains(&"only") || matches!(root, "fit" | "fdescribe");
        if suite {
            if let Some(b) = body.and_then(|b| b.child_by_field_name("body")) {
                let a = self.inside(around, &name, skip, only);
                self.walk(b, &a);
            }
        } else {
            self.add(&name, n, body.and_then(|b| b.child_by_field_name("body")), skip, only, around);
        }
    }

    fn go(&mut self, n: Node) {
        if n.kind() == "function_declaration"
            && let Some(name) = self.name(n)
            && let Some(rest) = name.strip_prefix("Test")
            && name != "TestMain"
            && !rest.starts_with(|c: char| c.is_lowercase())
        {
            self.add(name, n, n.child_by_field_name("body"), None, false, &Around::default());
        }
    }

    fn rust(&mut self, n: Node, around: &Around) {
        match n.kind() {
            "mod_item" => {
                if let (Some(name), Some(body)) = (self.name(n), n.child_by_field_name("body")) {
                    let a = self.inside(around, name, None, false);
                    self.walk(body, &a);
                }
            }
            "function_item" => {
                let (mut attrs, mut p) = (vec![], n.prev_named_sibling());
                while let Some(a) = p.filter(|p| p.kind() == "attribute_item" || p.kind().contains("comment")) {
                    if a.kind() == "attribute_item" {
                        attrs.push(self.text(a));
                    }
                    p = a.prev_named_sibling();
                }
                if !attrs.iter().any(|a| RS_TEST.is_match(a)) {
                    return;
                }
                let skip = attrs.iter().find(|a| RS_SKIP.is_match(a)).map(|a| one_line(a));
                let panics = attrs.iter().any(|a| a.contains("should_panic"));
                if let Some(name) = self.name(n) {
                    self.add(name, n, n.child_by_field_name("body"), skip, false, around);
                    if let Some(c) = self.out.last_mut().filter(|_| panics) {
                        (c.asserts, c.may_check) = (true, true);
                    }
                }
            }
            _ => {}
        }
    }

    fn classes(&mut self, n: Node, around: &Around) {
        let head = || {
            let marks = |c: &Node| matches!(c.kind(), "attribute_list" | "modifiers" | "attribute");
            Self::children(n).into_iter().filter(marks).map(|c| self.text(c)).collect::<Vec<_>>()
        };
        match n.kind() {
            "class_declaration" | "record_declaration" => {
                let Some(name) = self.name(n) else { return self.walk(n, around) };
                let skip = head().into_iter().find(|t| self.skips(t)).map(one_line);
                let a = self.inside(around, name, skip, false);
                self.walk(n, &a);
            }
            "method_declaration" | "function_declaration" => {
                let marks = head();
                let Some(name) = self.name(n) else { return };
                let is = match self.lang {
                    Lang::CSharp => marks.iter().any(|t| CS_TEST.is_match(t)),
                    Lang::Php => name.starts_with("test") || marks.iter().any(|t| t.contains("Test")),
                    _ => marks.iter().any(|t| JVM_TEST.is_match(t)),
                };
                if is {
                    let skip = marks.iter().find(|t| self.skips(t)).map(|t| one_line(t));
                    let body = n.child_by_field_name("body").or_else(|| {
                        Self::children(n).into_iter().rfind(|c| matches!(c.kind(), "function_body" | "block"))
                    });
                    self.add(name.trim_matches('`'), n, body, skip, false, around);
                }
            }
            _ => self.walk(n, around),
        }
    }

    fn skips(&self, marks: &str) -> bool {
        match self.lang {
            Lang::CSharp => CS_SKIP.is_match(marks),
            Lang::Php => false,
            _ => JVM_SKIP.is_match(marks),
        }
    }

    fn ruby(&mut self, n: Node, around: &Around) {
        match n.kind() {
            "class" | "module" => {
                if let Some(name) = self.name(n) {
                    let a = self.inside(around, name, None, false);
                    self.walk(n, &a);
                }
            }
            "method" => {
                if let Some(name) = self.name(n).filter(|x| x.starts_with("test_")) {
                    self.add(name, n, n.child_by_field_name("body").or(Some(n)), None, false, around);
                }
            }
            "call" => {
                let word = n.child_by_field_name("method").map_or("", |m| self.text(m));
                let block = n.child_by_field_name("block");
                let args = n.child_by_field_name("arguments");
                let Some(block) = block else { return };
                let first = args.and_then(|a| a.named_child(0)).map_or("", |a| self.text(a));
                let name = first.trim_matches(['"', '\'']).to_string();
                let marked = args.map(|a| self.text(a)).filter(|a| a.contains("skip: ") || a.contains(", :skip"));
                let off =
                    matches!(word, "xit" | "xspecify" | "xexample" | "xdescribe" | "xcontext" | "skip" | "pending");
                let skip = off.then(|| word.to_string()).or(marked.map(one_line));
                let only = matches!(word, "fit" | "fdescribe" | "fcontext" | "fspecify");
                match word {
                    "describe" | "context" | "xdescribe" | "xcontext" | "fdescribe" | "fcontext" | "feature" => {
                        let a = self.inside(around, &name, skip, only);
                        self.walk(block, &a);
                    }
                    "it" | "specify" | "example" | "scenario" | "test" | "xit" | "xspecify" | "xexample" | "fit"
                    | "fspecify" | "skip" | "pending"
                        if !name.is_empty() =>
                    {
                        self.add(&name, n, block.child_by_field_name("body").or(Some(block)), skip, only, around);
                    }
                    _ => self.walk(block, around),
                }
            }
            _ => self.walk(n, around),
        }
    }
}

/// Whether tests are looked for in a file: test files, and Rust's, which has them in its sources.
pub fn may_hold(path: &str) -> bool {
    let lang = Lang::from_path(Path::new(path));
    lang == Some(Lang::Rust) || (lang.is_some_and(|l| l != Lang::C) && crate::index::is_test_path(path))
}

pub fn read(path: &str, src: &str) -> Vec<Case> {
    let Some(lang) = Lang::from_path(Path::new(path)).filter(|_| may_hold(path)) else { return vec![] };
    if lang == Lang::Rust && !src.contains("test") {
        return vec![];
    }
    let mut parser = Parser::new();
    if parser.set_language(&lang.language()).is_err() {
        return vec![];
    }
    let Some(tree) = parser.parse(src, None) else { return vec![] };
    let mut r = Reader { lang, src, out: vec![] };
    let mut around = Around::default();
    if lang == Lang::Python {
        let top = Reader::children(tree.root_node());
        around.skip = top.iter().map(|n| r.text(*n)).find(|t| PY_FILE_SKIP.is_match(t)).map(one_line);
    }
    r.walk(tree.root_node(), &around);
    r.out
}
