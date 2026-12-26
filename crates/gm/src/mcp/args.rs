//! The arguments of a tool call as agents write them, turned into what the tool takes: a list for
//! comma-separated text, a number in quotes, another tool's name for the same thing. What can't be
//! read is refused by `catalog::check_args`, never dropped: an answer for the defaults reads like
//! an answer to what was asked.

use serde_json::{Map, Value, json};

/// Names that mean the same in different tools.
const SAME: &[&[&str]] = &[
    &["name", "symbol"],
    &["path", "paths", "file", "files"],
    &["query", "q", "question", "text"],
    &["pr", "number", "pull", "pull_request"],
    &["run", "run_id"],
    &["rev", "ref", "commit"],
    &["max", "limit"],
];
/// Values of a choice that mean the same.
const SAME_VALUE: &[(&str, &str)] = &[
    ("pr", "pulls"),
    ("prs", "pulls"),
    ("pull_requests", "pulls"),
    ("ci", "runs"),
    ("workflows", "runs"),
    ("todo", "markers"),
    ("todos", "markers"),
];

/// Whether text argument `p` takes several values, separated by commas.
fn takes_list(p: &Value) -> bool {
    p["description"].as_str().is_some_and(|d| d.to_lowercase().contains("comma-separated"))
}

/// `args` as the tool with this schema reads them.
pub(super) fn read(schema: &Value, args: &Value) -> Value {
    let (Some(given), Some(takes)) = (args.as_object(), schema["properties"].as_object()) else { return args.clone() };
    let mut out = Map::new();
    for (k, v) in given {
        let key = if takes.contains_key(k) || k == "project" { k.clone() } else { other_name(takes, given, k) };
        let v = takes.get(&key).map_or_else(|| v.clone(), |p| value(p, v));
        out.insert(key, v);
    }
    Value::Object(out)
}

/// The one argument the tool takes under another name, when it isn't given too.
fn other_name(takes: &Map<String, Value>, given: &Map<String, Value>, k: &str) -> String {
    let mut found = SAME
        .iter()
        .filter(|g| g.contains(&k))
        .flat_map(|g| g.iter())
        .filter(|o| !given.contains_key(**o))
        // `files` is how many in one tool, and which in another.
        .filter(|o| takes.get(**o).is_some_and(|p| **o != "files" || p["type"] != "integer"));
    match (found.next(), found.next()) {
        (Some(one), None) => one.to_string(),
        _ => k.to_string(),
    }
}

fn value(p: &Value, v: &Value) -> Value {
    match (p["type"].as_str(), v) {
        (Some("string"), Value::Array(a)) if a.iter().all(Value::is_string) && (takes_list(p) || a.len() == 1) => {
            json!(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","))
        }
        (Some("string"), Value::Number(n)) => json!(n.to_string()),
        (Some("string"), Value::String(s)) => match p["enum"].as_array() {
            Some(e) if !s.is_empty() && !e.contains(v) => {
                let low = s.to_lowercase();
                let same = SAME_VALUE.iter().find(|(a, b)| *a == low && e.contains(&json!(b)));
                same.map_or_else(|| if e.contains(&json!(low)) { json!(low) } else { v.clone() }, |(_, b)| json!(b))
            }
            _ => v.clone(),
        },
        (Some("integer"), Value::String(s)) => {
            s.trim().trim_start_matches('#').parse::<u64>().map_or_else(|_| v.clone(), |n| json!(n))
        }
        (Some("boolean"), Value::String(s)) => s.parse::<bool>().map_or_else(|_| v.clone(), |b| json!(b)),
        (Some("array"), Value::String(s)) => {
            json!(s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>())
        }
        _ => v.clone(),
    }
}

/// What is wrong with a value, for the error: None when the tool can read it.
pub(super) fn wrong(p: &Value, v: &Value) -> Option<String> {
    let is = match p["type"].as_str()? {
        "integer" => v.as_u64().is_some(),
        "number" => v.as_f64().is_some_and(|n| n >= 0.0),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => true,
    };
    if !is {
        let what = match p["type"].as_str()? {
            "integer" | "number" => "a number, 0 or more",
            "string" if takes_list(p) => "text, or a list of texts",
            "string" => "one text",
            "boolean" => "true or false",
            "array" => "a list",
            _ => "an object",
        };
        return Some(format!("is {what}, not `{v}`"));
    }
    let of = p["enum"].as_array()?;
    let known = v.as_str().is_some_and(str::is_empty) || of.contains(v);
    (!known).then(|| {
        let list: Vec<String> = of.iter().filter_map(Value::as_str).map(|x| format!("`{x}`")).collect();
        format!("is one of {}, not `{}`", list.join(", "), v.as_str().unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_read_as_agents_write_them() {
        let of = |tool: &str, args: Value| {
            let s = super::super::catalog::schema(tool).unwrap();
            let args = read(s, &args);
            super::super::catalog::check_args(tool, &args).map(|()| args).map_err(|e| e.to_string())
        };
        assert_eq!(of("conflicts", json!({ "paths": ["a.rs", "b/c.rs"] })), Ok(json!({ "paths": "a.rs,b/c.rs" })));
        assert_eq!(of("conflicts", json!({ "path": "a.rs" })), Ok(json!({ "paths": "a.rs" })));
        assert_eq!(of("github", json!({ "kind": "prs" })), Ok(json!({ "kind": "pulls" })));
        assert_eq!(of("symbol_context", json!({ "symbol": "charge" })), Ok(json!({ "name": "charge" })));
        assert_eq!(of("ci_failure", json!({ "number": "#12" })), Ok(json!({ "pr": 647 })));
        let refused = |tool: &str, args: Value| of(tool, args).unwrap_err();
        assert!(refused("github", json!({ "kind": "everything" })).contains("is one of `pulls`"));
        assert!(refused("conflicts", json!({ "paths": { "a": 1 } })).contains("text, or a list of texts"));
        assert!(refused("read_symbol", json!({ "name": ["a", "b"] })).contains("is one text"));
        assert!(refused("ci_failure", json!({ "pr": "the last" })).contains("is a number"));
        // Given both ways: not ours to choose.
        assert!(refused("conflicts", json!({ "path": "a", "paths": "b" })).contains("doesn't take `path`"));
    }
}
