//! What checkers print is read, matched against the base, and told apart from what was there before.

use super::*;

#[test]
fn a_finding_in_a_bundled_file_keeps_a_part_of_its_line() {
    let dir = std::env::temp_dir().join(format!("gm-longline-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let long = "var é=1;".repeat(80_000);
    std::fs::write(dir.join("bundle.js"), format!("  short();\n{long}\n")).unwrap();
    let mut all: Vec<Diag> = (0..2_000).map(|i| d("tsc", "bundle.js", 2, "", &format!("{i}"))).collect();
    for (i, x) in all.iter_mut().enumerate() {
        x.col = i * 300;
    }
    all.push(d("tsc", "bundle.js", 1, "", "short"));
    fill_text(&dir, &mut all);
    assert_eq!(all.pop().unwrap().text, "short();");
    assert!(all.iter().all(|x| !x.text.is_empty() || x.col > long.len()), "a part of it");
    assert!(all.iter().all(|x| x.text.len() <= LONG_LINE));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn d(tool: &str, path: &str, line: usize, text: &str, msg: &str) -> Diag {
    Diag {
        tool: tool.into(),
        path: path.into(),
        line,
        col: 1,
        severity: "error".into(),
        code: "X".into(),
        message: msg.into(),
        text: text.into(),
    }
}

#[test]
fn introduced_ignores_moved_lines() {
    let base = vec![
        d("tsc", "a.ts", 10, "let x: number = 'a'", "Type 'string' is not assignable"),
        d("tsc", "a.ts", 20, "foo()", "Expected 1 arguments, but got 0."),
    ];
    let cur = vec![
        d("tsc", "a.ts", 14, "let x: number = 'a'", "Type 'string' is not assignable"),
        d("tsc", "a.ts", 24, "foo()", "Expected 1 arguments, but got 0."),
        d("tsc", "a.ts", 30, "foo()", "Expected 1 arguments, but got 0."),
    ];
    let new = introduced(&base, &cur);
    assert_eq!(new.len(), 1, "a second identical call is new; moved ones aren't");
    assert_eq!(new[0].line, 30);
}

#[test]
fn strips_screen_clears() {
    let ty = crate::toolchain::def("ty").unwrap();
    let v = parse(
        ty,
        "\x1b[H\x1b[2J\x1b[3Jsrc/a.py:21:31: error[invalid-return-type] Return type does not match\nFound 1 diagnostic\n",
        Path::new("/r"),
        "",
    );
    assert_eq!((v.len(), v[0].path.as_str(), v[0].line), (1, "src/a.py", 21));
}

#[test]
fn parses_each_format() {
    let root = Path::new("/r");
    let concise = crate::toolchain::def("ty").unwrap();
    let v = parse(
        concise,
        "src/a.py:3:8: error[unresolved-import] Cannot resolve imported module `x`\nFound 1 diagnostic\n",
        root,
        "",
    );
    assert_eq!(
        (v[0].path.as_str(), v[0].line, v[0].code.as_str(), v[0].severity.as_str()),
        ("src/a.py", 3, "unresolved-import", "error")
    );
    let ruff = crate::toolchain::def("ruff").unwrap();
    let v = parse(ruff, "pkg/b.py:1:8: F401 [*] `os` imported but unused\n", root, "svc");
    assert_eq!(
        (v[0].path.as_str(), v[0].code.as_str(), v[0].message.as_str()),
        ("svc/pkg/b.py", "F401", "`os` imported but unused")
    );
    let mypy = crate::toolchain::def("mypy").unwrap();
    let v = parse(mypy, "a.py:4:5: error: Incompatible types in assignment  [assignment]\n", root, "");
    assert_eq!((v[0].code.as_str(), v[0].message.as_str()), ("assignment", "Incompatible types in assignment"));
    let tsc = crate::toolchain::def("tsc").unwrap();
    let v =
        parse(tsc, "src/a.ts(12,5): error TS2322: Type 'string' is not assignable to type 'number'.\n", root, "web");
    assert_eq!((v[0].path.as_str(), v[0].line, v[0].col, v[0].code.as_str()), ("web/src/a.ts", 12, 5, "TS2322"));
    let dn = crate::toolchain::def("dotnet-build").unwrap();
    let v = parse(
        dn,
        "/r/api/A.cs(10,13): error CS0103: The name 'x' does not exist in the current context [/r/api/A.csproj]\n/r/api/A.cs(10,13): error CS0103: The name 'x' does not exist in the current context [/r/api/A.csproj]\n",
        root,
        "api",
    );
    assert_eq!(v.len(), 1);
    assert_eq!(
        (v[0].path.as_str(), v[0].message.as_str()),
        ("api/A.cs", "The name 'x' does not exist in the current context")
    );
    let cargo = crate::toolchain::def("clippy").unwrap();
    let line = r#"{"reason":"compiler-message","message":{"level":"warning","message":"unused variable: `x`","code":{"code":"unused_variables"},"spans":[{"is_primary":true,"file_name":"src/main.rs","line_start":3,"column_start":9}]}}"#;
    let v = parse(cargo, line, root, "");
    assert_eq!(
        (v[0].path.as_str(), v[0].severity.as_str(), v[0].code.as_str()),
        ("src/main.rs", "warning", "unused_variables")
    );
    let ox = crate::toolchain::def("oxlint").unwrap();
    let v = parse(ox, "src/a.ts:1:1: `debugger` statement is not allowed [Error/eslint(no-debugger)]\n", root, "web");
    assert_eq!(
        (v[0].path.as_str(), v[0].code.as_str(), v[0].severity.as_str(), v[0].message.as_str()),
        ("web/src/a.ts", "eslint(no-debugger)", "error", "`debugger` statement is not allowed")
    );
    let biome = crate::toolchain::def("biome").unwrap();
    let v = parse(
        biome,
        "::error title=lint/style/noVar,file=src/a.ts,line=3,endLine=3,col=1,endColumn=4::Use let or const instead of var.\n",
        root,
        "web",
    );
    assert_eq!((v[0].path.as_str(), v[0].code.as_str()), ("web/src/a.ts", "lint/style/noVar"));
}
