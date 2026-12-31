//! The `conflicts` tool's answer: who else is changing what an agent is about to touch, cut to
//! what it can act on. The hub's own report names every pair of work and every file.

use serde_json::{Value, json};

/// Pieces of work listed one by one; the rest are counted.
const MOST: usize = 12;
/// Files of one conflict, and pieces of work that change one path.
const MOST_FILES: usize = 10;

/// How long ago the work was last changed. Whether an agent is on it follows from that: "active"
/// alone said the same of work written a minute ago and of work left two days ago.
fn last_change(w: &Value) -> Value {
    match w["changed_at"].as_u64() {
        Some(t) => json!(crate::testruns::ago(t)),
        None => Value::Null,
    }
}

/// The files of a pair that conflict, or that one side has to rebase first; not the ones that merge.
fn clashing(o: &Value) -> Value {
    let files: Vec<&Value> = o["files"].as_array().into_iter().flatten().filter(|f| f["kind"] != "file").collect();
    let mut out: Vec<Value> = files
        .iter()
        .take(MOST_FILES)
        .map(|f| {
            let first = f["ranges"].as_array().map(|r| r.iter().take(2).cloned().collect::<Vec<_>>());
            json!({ "path": f["path"], "kind": f["kind"], "ranges": first })
        })
        .collect();
    if files.len() > MOST_FILES {
        out.push(json!(format!("and {} more files", files.len() - MOST_FILES)));
    }
    json!(out)
}

/// The work that changes one path: branches stacked on one another hold the same change, so it's
/// said once, under the branch with the fewest commits. Latest first.
fn grouped(work: &Value) -> Value {
    let mut groups: Vec<(String, Vec<&Value>)> = Vec::new();
    for w in work.as_array().into_iter().flatten() {
        let key = format!("{}:{}", w["file"], w["version"]);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(w),
            None => groups.push((key, vec![w])),
        }
    }
    let latest = |g: &[&Value]| g.iter().filter_map(|w| w["changed_at"].as_u64()).max();
    groups.sort_by_key(|(_, g)| std::cmp::Reverse(latest(g)));
    let total = groups.len();
    let mut out: Vec<Value> = groups
        .into_iter()
        .take(MOST_FILES * 2)
        .map(|(_, mut g)| {
            g.sort_by_key(|w| (w["ahead"].as_u64(), w["label"].to_string()));
            let w = g[0];
            let mut v = json!({
                "file": w["file"], "label": w["label"], "agent": w["agent"], "pr": w["pr"],
                "path": if w["kind"] == "worktree" { w["id"].clone() } else { Value::Null },
                "change": format!("+{} -{}", w["added"], w["removed"]), "lines": w["lines"], "last_change": last_change(w),
            });
            if g.len() > 1 {
                let also: Vec<&str> = g[1..].iter().filter_map(|w| w["label"].as_str()).collect();
                let more = also.len().saturating_sub(5);
                let list = also[..also.len().min(5)].join(", ");
                v["same_change_in"] = json!(if more > 0 { format!("{list} and {more} more") } else { list });
            }
            v
        })
        .collect();
    if total > out.len() {
        out.push(json!(format!("and {} more changes, older ones", total - out.len())));
    }
    json!(out)
}

/// The caller's own work under other names, by how it is related.
fn same_work(related: &Value, labels: &std::collections::HashMap<&str, &Value>) -> Value {
    let mut out = json!({});
    for how in ["stacked", "copy"] {
        let ids = related.as_object().into_iter().flatten().filter(|(_, h)| *h == how);
        let names: Vec<&Value> = ids.filter_map(|(id, _)| labels.get(id.as_str()).map(|w| &w["label"])).collect();
        if !names.is_empty() {
            out[how] = json!(names.iter().take(MOST).collect::<Vec<_>>());
        }
    }
    if out == json!({}) { Value::Null } else { out }
}

pub(super) fn conflicts_view(r: &Value, with_paths: bool) -> Value {
    if r["pending"].as_bool() == Some(true) {
        return json!({ "pending": "gittem is still diffing in-flight work; try again in a few seconds" });
    }
    let labels: std::collections::HashMap<&str, &Value> = r["work"]
        .as_array()
        .map(|a| a.iter().filter_map(|w| Some((w["id"].as_str()?, w))).collect())
        .unwrap_or_default();
    let who = |id: &str| {
        labels.get(id).map(|w| json!({ "label": w["label"], "kind": w["kind"], "agent": w["agent"], "pr": w["pr"], "branch": w["branch"], "last_change": last_change(w), "path": if w["kind"] == "worktree" { w["id"].clone() } else { Value::Null } })).unwrap_or(json!(id))
    };
    let mut out = json!({ "target": r["base"] });
    if let Some(you) = r.get("you") {
        let me = you["work"]["id"].as_str().unwrap_or("");
        let mut overlaps: Vec<Value> = Vec::new();
        // Work that only changes the same files: named, so one can look, without the files.
        let mut same_files: Vec<Value> = Vec::new();
        for o in you["overlaps"].as_array().into_iter().flatten() {
            let other = if o["a"] == me { &o["b"] } else { &o["a"] };
            let id = other.as_str().unwrap_or("");
            if r["related"][me][id] == "copy" {
                continue;
            }
            if o["risk"] == "high" {
                overlaps.push(json!({ "with": who(id), "risk": o["risk"], "files": clashing(o) }));
            } else {
                same_files.push(labels.get(id).map_or_else(|| other.clone(), |w| w["label"].clone()));
            }
        }
        let (all, shown) = (you["work"]["high"].as_u64().unwrap_or(0) as usize, overlaps.len().min(MOST));
        overlaps.truncate(MOST);
        let same = (same_files.len(), you["work"]["low"].as_u64().unwrap_or(0));
        same_files.truncate(MOST);
        out["you"] = json!({
            "branch": you["work"]["branch"],
            "target": you["work"]["target"],
            "behind": you["work"]["behind"],
            "rebase_conflicts": you["work"]["base_conflicts"],
            "drops_changes_of_target": you["dropped"],
            "overlaps": overlaps,
            "same_files_only": same_files,
            "same_work": same_work(&r["related"][me], &labels),
            "breaks": r["breaks"].as_array().map(|a| a.iter().filter(|b| b["removes"] == me || b["user"] == me).take(10).map(|b| if b["removes"] == me {
                json!({ "you_remove": b["name"], "used_by": who(b["user"].as_str().unwrap_or("")), "at": b["used_at"] })
            } else {
                json!({ "you_use": b["name"], "removed_by": who(b["removes"].as_str().unwrap_or("")), "at": b["used_at"] })
            }).collect::<Vec<_>>()),
            "both_add": r["twins"].as_array().map(|a| a.iter().filter(|t| t["a"] == me || t["b"] == me).take(10).map(|t| {
                let (mine, other, theirs) = if t["a"] == me { (&t["a_at"], &t["b"], &t["b_at"]) } else { (&t["b_at"], &t["a"], &t["a_at"]) };
                json!({ "name": t["name"], "yours_at": mine, "with": who(other.as_str().unwrap_or("")), "theirs_at": theirs, "copy": t["copy"] })
            }).collect::<Vec<_>>()),
            "migrations": r["migrations"].as_array().map(|a| a.iter().filter(|c| c["a"] == me || c["b"] == me).take(10).map(|c| {
                let (f, other) = if c["a"] == me { (&c["for_a"], &c["b"]) } else { (&c["for_b"], &c["a"]) };
                json!({ "yours": f["mine"], "theirs": f["theirs"], "in": other.as_str().map_or_else(|| c["target"].clone(), who), "same": f["kind"], "of": f["parent"], "fix_if_you_merge_second": f["fix"] })
            }).collect::<Vec<_>>()),
            "advice": if you["work"]["base_conflicts"].as_array().is_some_and(|a| !a.is_empty()) { "Your target changed the same lines: rebase onto it now, while the conflict is small." } else if r["migrations"].as_array().is_some_and(|a| a.iter().any(|c| c["a"] == me || c["b"] == me)) { "Another migration wants the place of yours: see `migrations`. Agree who merges first; the other makes its fix." } else if !overlaps.is_empty() { "Other work changes the same lines. Coordinate: land the smaller change first, or keep your edits out of those ranges." } else { "No line conflicts with other in-flight work." },
        });
        if all > shown {
            out["you"]["overlaps_more"] = json!(all - shown);
        }
        if same.1 as usize > same.0.min(MOST) {
            out["you"]["same_files_only_more"] = json!(same.1 as usize - same.0.min(MOST));
        }
    }
    if with_paths {
        let paths = r["paths"].as_object().into_iter().flatten().map(|(p, w)| (p.clone(), grouped(w)));
        out["paths"] = Value::Object(paths.collect());
    } else {
        let high: Vec<Value> = r["overlaps"].as_array().into_iter().flatten()
            .filter(|o| o["risk"] == "high")
            .take(MOST)
            .map(|o| json!({ "a": who(o["a"].as_str().unwrap_or("")), "b": who(o["b"].as_str().unwrap_or("")), "files": clashing(o) }))
            .collect();
        if let Some(n) = r["pairs"]["high"].as_u64().filter(|n| *n > high.len() as u64) {
            out["likely_conflicts_total"] = json!(n);
        }
        out["likely_conflicts"] = json!(high);
        out["breaks"] = json!(r["breaks"].as_array().map(|a| a.iter().take(15).map(|b| json!({ "removes": who(b["removes"].as_str().unwrap_or("")), "name": b["name"], "defined_in": b["defined_in"], "used_by": who(b["user"].as_str().unwrap_or("")), "at": b["used_at"] })).collect::<Vec<_>>()));
        out["both_add"] = json!(r["twins"].as_array().map(|a| a.iter().take(15).map(|t| json!({ "name": t["name"], "a": who(t["a"].as_str().unwrap_or("")), "a_at": t["a_at"], "b": who(t["b"].as_str().unwrap_or("")), "b_at": t["b_at"], "copy": t["copy"] })).collect::<Vec<_>>()));
        out["migrations"] = json!(r["migrations"].as_array().map(|a| a.iter().take(15).map(|c| json!({ "a": who(c["a"].as_str().unwrap_or("")), "a_at": c["for_a"]["mine"], "a_fix": c["for_a"]["fix"], "b": c["b"].as_str().map_or_else(|| c["target"].clone(), who), "b_at": c["for_a"]["theirs"], "b_fix": c["for_b"]["fix"], "same": c["for_a"]["kind"], "of": c["for_a"]["parent"] })).collect::<Vec<_>>()));
        // Said only where there are some: most repositories have none.
        if let Some(a) = r["regenerated"].as_array().filter(|a| !a.is_empty()) {
            let files: Vec<Value> =
                a.iter().take(10).map(|g| json!({ "path": g["path"], "generator": g["generator"] })).collect();
            out["regenerated_on_merge"] = json!(files);
        }
        out["hotspots"] = json!(r["hotspots"].as_array().map(|a| a.iter().take(10).map(|h| json!({ "path": h["path"], "pieces_of_work": h["work"].as_array().map(|w| w.len()), "kind": h["kind"], "advice": h["advice"] })).collect::<Vec<_>>()));
    }
    out
}
