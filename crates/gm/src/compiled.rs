//! Where checkers that compile write (`cargo check`, `clippy`, `dotnet build`): never into the
//! project's own build output, whose lock a person's build would wait for.
//!
//! Rust: one folder per repository, `~/.gittem/build/<repo>`, for all its worktrees and gittem's
//! copy of the base commit. Dependencies are compiled once; each checkout adds its own crates.
//! In a folder per worktree, each worktree had its own copy of every dependency. The folder has a
//! limit, and nothing is compiled when the disk is nearly full.
//!
//! Cargo takes a crate at the same place in two checkouts for the same crate: with only the
//! folder shared it shows one checkout the other's errors. It keeps a workspace's crates apart by
//! the path of `RUSTC_WORKSPACE_WRAPPER`, so each checkout has a wrapper of its own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::sysdetect::{gittem_dir, now_ms};

const GB: u64 = 1 << 30;
/// All repositories together, and never more than a quarter of what is free with it.
const MOST: u64 = 8 * GB;
/// Free space below which nothing is compiled: this, or a twentieth of a small disk.
const KEEP_FREE: u64 = 15 * GB;
/// How often the folder is measured, at most.
const MEASURE_EVERY_MS: u64 = 5 * 60 * 1000;

/// Set by the hub: also a checkout's own checks write apart, as they run while someone builds.
pub static SEPARATE_OUTPUT: AtomicBool = AtomicBool::new(false);

/// Imported by every project of a `dotnet build` before its own settings. The intermediate folder
/// (`obj/`) is in no commit and no build reads what is below `gittem-check`. The restored packages
/// (`obj/project.assets.json`) stay shared.
const DOTNET_PROPS: &str = r#"<Project>
  <PropertyGroup>
    <IntermediateOutputPath>$(BaseIntermediateOutputPath)gittem-check/</IntermediateOutputPath>
    <OutputPath>$(BaseIntermediateOutputPath)gittem-check/bin/</OutputPath>
    <CopyLocalLockFileAssemblies>false</CopyLocalLockFileAssemblies>
    <UseAppHost>false</UseAppHost>
  </PropertyGroup>
</Project>
"#;

fn compiles_rust(tool: &str) -> bool {
    matches!(tool, "cargo-check" | "clippy")
}

fn folder() -> PathBuf {
    gittem_dir().join("build")
}

/// The repository a checkout is of, as a folder name; the same for gittem's copy of its base.
fn repository(root: &Path) -> String {
    let copy = root.strip_prefix(gittem_dir().join("base")).ok().and_then(|p| p.components().next());
    match copy {
        Some(c) => c.as_os_str().to_string_lossy().into_owned(),
        None => {
            // Worktrees of a repository without a remote share its git folder.
            let common = crate::git::read_trimmed(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
            let id = match crate::gitstate::origin(root) {
                Some(_) => crate::parse_cache::repo_id(root),
                None => common.unwrap_or_else(|| root.to_string_lossy().into_owned()),
            };
            blake3::hash(id.as_bytes()).to_hex()[..20].to_string()
        }
    }
}

/// A program that runs the compiler (or clippy's) as it is, at a path only this checkout has.
/// None where cargo wouldn't keep the checkout's crates apart by it.
fn wrapper(cmd: &Command, repo: &Path, tool: &str, root: &Path, unit: &str) -> Option<PathBuf> {
    let manifest = std::fs::read_to_string(root.join(unit).join("Cargo.toml")).unwrap_or_default();
    let set = |k: &str| std::env::var_os(k).is_some() || cmd.get_envs().any(|(n, _)| n == k);
    // A crate left out of the workspace isn't run through the wrapper.
    if cfg!(windows) || manifest.contains("exclude") || set("RUSTC_WORKSPACE_WRAPPER") {
        return None;
    }
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let dir = repo.join("checkouts").join(&blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex()[..20]);
    let (name, runs) =
        if tool == "clippy" { ("clippy", "exec clippy-driver \"$@\"") } else { ("rustc", "exec \"$@\"") };
    let file = dir.join(name);
    if !file.is_file() {
        std::fs::create_dir_all(&dir).ok()?;
        // Complete before it has its name: another check may start with it at any time.
        let new = dir.join(format!("{name}.{}", uuid::Uuid::new_v4().simple()));
        let text = format!("#!/bin/sh\n{runs}\n");
        #[cfg(unix)]
        crate::files::write_program(&new, &text).ok()?;
        #[cfg(not(unix))]
        std::fs::write(&new, text).ok()?;
        std::fs::rename(&new, &file).ok()?;
    }
    Some(file)
}

/// Give a tool that compiles its own output folder.
pub fn separate(cmd: &mut Command, tool: &str, root: &Path, unit: &str) {
    let copy = root.starts_with(gittem_dir().join("base"));
    if !copy && !SEPARATE_OUTPUT.load(Ordering::Relaxed) {
        return;
    }
    match tool {
        t if compiles_rust(t) => {
            let unit_of = unit.to_string();
            let unit = if unit.is_empty() { "root".into() } else { unit.replace('/', "-") };
            let repo = folder().join(repository(root));
            match wrapper(cmd, &repo, t, root, &unit_of) {
                Some(w) => {
                    // `cargo clippy` is `cargo check` with a wrapper of its own.
                    if t == "clippy" {
                        let args: Vec<_> = cmd.get_args().map(|a| a.to_owned()).collect();
                        let mut check = Command::new(cmd.get_program());
                        check.args(args.iter().map(|a| if a == "clippy" { "check".into() } else { a.clone() }));
                        check.envs(cmd.get_envs().filter_map(|(k, v)| Some((k.to_owned(), v?.to_owned()))));
                        if let Some(d) = cmd.get_current_dir() {
                            check.current_dir(d);
                        }
                        *cmd = check;
                    }
                    cmd.env("RUSTC_WORKSPACE_WRAPPER", w).env("CARGO_TARGET_DIR", repo.join("shared").join(unit));
                }
                None => {
                    let own = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex()[..20].to_string();
                    cmd.env("CARGO_TARGET_DIR", repo.join(own).join(unit));
                }
            }
        }
        "dotnet-build" => {
            let file = crate::sysdetect::gittem_dir().join("run/dotnet-check.props");
            let there = std::fs::read(&file).is_ok_and(|t| t == DOTNET_PROPS.as_bytes());
            let write = || {
                std::fs::create_dir_all(file.parent()?).ok()?;
                let new = file.with_extension(format!("{}.new", uuid::Uuid::new_v4().simple()));
                std::fs::write(&new, DOTNET_PROPS).and_then(|()| std::fs::rename(&new, &file)).ok()
            };
            if there || write().is_some() {
                cmd.arg(format!("-p:CustomAfterMicrosoftCommonProps={}", file.display()));
            }
        }
        _ => {}
    }
}

/// Why a tool that compiles isn't run now: the disk is nearly full.
pub fn no_room(tool: &str) -> Option<String> {
    if !compiles_rust(tool) {
        return None;
    }
    let (free, total) = crate::machine::disk_at(&gittem_dir())?;
    let keep = KEEP_FREE.min(total / 20);
    (free < keep).then(|| {
        format!(
            "not run: it compiles, and only {} GB of the disk is free (gittem compiles nothing below {} GB)",
            free / GB,
            keep / GB
        )
    })
}

/// After a run: keep the folder within its limit.
pub fn ran(tool: &str) {
    static MEASURED: AtomicU64 = AtomicU64::new(0);
    let (now, last) = (now_ms(), MEASURED.load(Ordering::Relaxed));
    if !compiles_rust(tool)
        || now.saturating_sub(last) < MEASURE_EVERY_MS
        || MEASURED.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err()
    {
        return;
    }
    std::thread::spawn(|| {
        keep_within_limit();
    });
}

/// Bring the folder under its limit. Returns the bytes freed.
pub fn keep_within_limit() -> u64 {
    let dir = folder();
    let free = crate::machine::disk_at(&dir).map_or(u64::MAX, |(free, _)| free);
    let freed = shrink(&dir, |size| MOST.min(size.saturating_add(free) / 4));
    if freed > 0 {
        tracing::info!("disk: {} MB of checkers' build output removed", freed >> 20);
    }
    freed
}

/// Below `dir`, remove whole folders until what is left is at most
/// `most(size)`: first what cargo keeps to recheck a crate faster, then the compiled crates, the
/// longest unused first. Cargo compiles again what it doesn't find.
fn shrink(dir: &Path, most: impl Fn(u64) -> u64) -> u64 {
    let below = |d: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    let mut total = size(dir).0;
    let most = most(total);
    if total <= most {
        return 0;
    }
    let mut freed = 0;
    // `<repo>/<shared or a checkout's own>/<unit>/<profile>`
    let profiles: Vec<PathBuf> =
        below(dir).iter().flat_map(|r| below(r)).flat_map(|o| below(&o)).flat_map(|u| below(&u)).collect();
    // A cargo that is compiling holds the lock: its folder is left for the next time.
    let mut locks = vec![];
    let idle: Vec<PathBuf> = profiles
        .into_iter()
        .filter(|p| {
            [".cargo-lock", ".cargo-build-lock"].iter().all(|l| {
                let Ok(f) = std::fs::File::options().write(true).open(p.join(l)) else { return true };
                let free = f.try_lock().is_ok();
                locks.push(f);
                free
            })
        })
        .collect();
    // One compiled crate, where cargo keeps each in a folder of its own.
    let units = |p: &PathBuf| below(&p.join("build")).iter().flat_map(|k| below(k)).collect::<Vec<_>>();
    let steps: [Vec<PathBuf>; 3] = [
        idle.iter().flat_map(|p| below(&p.join("incremental"))).collect(),
        idle.iter().flat_map(units).filter(|u| u.join("fingerprint").is_dir()).collect(),
        idle.clone(),
    ];
    for step in steps {
        let mut parts: Vec<(std::time::SystemTime, u64, PathBuf)> = step
            .into_iter()
            .map(|p| {
                let (len, at) = size(&p);
                (at, len, p)
            })
            .collect();
        parts.sort();
        for (_, len, p) in parts {
            if total <= most {
                return freed;
            }
            if std::fs::remove_dir_all(&p).is_ok() {
                total = total.saturating_sub(len);
                freed += len;
            }
        }
    }
    freed
}

/// The bytes below a folder, and when a file in it was last written.
fn size(dir: &Path) -> (u64, std::time::SystemTime) {
    let mut out = (0, std::time::SystemTime::UNIX_EPOCH);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        let (len, at) = if m.is_dir() { size(&e.path()) } else { (m.len(), m.modified().unwrap_or(out.1)) };
        out = (out.0 + len, out.1.max(at));
    }
    out
}

/// Remove the folder older versions of gittem compiled into, in each checkout and in the copies
/// of base commits. Returns the bytes freed.
pub fn drop_old(checkouts: impl Iterator<Item = PathBuf>) -> u64 {
    let copies = std::fs::read_dir(gittem_dir().join("base")).into_iter().flatten().flatten();
    let all = checkouts.chain(copies.map(|e| e.path().join("tree")));
    all.map(|c| drop_old_in(&c, 3)).sum()
}

fn drop_old_in(dir: &Path, deep: usize) -> u64 {
    let old = dir.join("target/gittem-check");
    let mut freed = 0;
    if old.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        let len = size(&old).0;
        if std::fs::remove_dir_all(&old).is_ok() {
            freed += len;
        }
    }
    if deep > 0 {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let skip = matches!(name.to_str(), Some("target" | "node_modules" | ".git" | ".venv" | "dist"));
            if !skip && e.file_type().is_ok_and(|t| t.is_dir()) {
                freed += drop_old_in(&e.path(), deep - 1);
            }
        }
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let d = std::env::temp_dir().join(format!("gm-compiled-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    fn write(p: &Path, len: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; len]).unwrap();
    }

    #[test]
    fn the_longest_unused_goes_first_and_a_running_build_stays() {
        let d = scratch();
        let at = |p: &str| d.join(p);
        write(&at("shop/shared/root/debug/incremental/old/a"), 100);
        write(&at("shop/shared/root/debug/deps/lib"), 100);
        let day = std::time::Duration::from_secs(86_400);
        let old = std::fs::File::options().write(true).open(at("shop/shared/root/debug/incremental/old/a")).unwrap();
        old.set_modified(std::time::SystemTime::now() - day).unwrap();
        write(&at("shop/shared/root/debug/incremental/new/a"), 100);
        write(&at("till/shared/root/debug/deps/lib"), 100);
        write(&at("till/shared/root/debug/.cargo-lock"), 0);
        assert_eq!(shrink(&d, |_| 400), 0);
        assert_eq!(shrink(&d, |_| 300), 100);
        assert!(
            !at("shop/shared/root/debug/incremental/old").exists()
                && at("shop/shared/root/debug/incremental/new").exists()
        );

        let building = std::fs::File::options().write(true).open(at("till/shared/root/debug/.cargo-lock")).unwrap();
        building.lock().unwrap();
        assert_eq!(shrink(&d, |_| 0), 200);
        assert!(!at("shop/shared/root/debug").exists() && at("till/shared/root/debug/deps/lib").exists());
        // Not only dropped: a program another test starts just then has a copy of it for a moment.
        building.unlock().unwrap();
        assert_eq!(shrink(&d, |_| 0), 100);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn a_checkout_is_not_shown_the_errors_of_another() {
        let d = scratch();
        let repo = d.join("build");
        let checkout = |name: &str, body: &str| {
            let c = d.join(name);
            write(&c.join("src/lib.rs"), 0);
            std::fs::write(c.join("src/lib.rs"), body).unwrap();
            std::fs::write(c.join("Cargo.toml"), "[package]\nname = \"till\"\nversion = \"0.1.0\"\n").unwrap();
            c
        };
        let good = checkout("good", "pub fn total() -> u32 { 1 }\n");
        let bad = checkout("bad", "pub fn total() -> u32 { \"one\" }\n");
        let check = |c: &Path| {
            let mut cmd = Command::new("cargo");
            cmd.args(["check", "--offline"]).current_dir(c).env("CARGO_TARGET_DIR", repo.join("shared"));
            let w = wrapper(&cmd, &repo, "cargo-check", c, "").unwrap();
            cmd.env("RUSTC_WORKSPACE_WRAPPER", w).output().unwrap().status.success()
        };
        assert!(!check(&bad) && check(&good) && !check(&bad) && check(&good));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn all_worktrees_and_the_copy_of_the_base_share_a_folder() {
        let d = scratch();
        let git = |dir: &Path, args: &[&str]| {
            let mut c = Command::new("git");
            c.arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@localhost"]).args(args);
            assert!(c.output().unwrap().status.success(), "{args:?}");
        };
        git(&d, &["init", "-q", "-b", "main"]);
        git(&d, &["commit", "-q", "--allow-empty", "-m", "start"]);
        git(&d, &["worktree", "add", "-q", "wt"]);
        assert_eq!(repository(&d), repository(&d.join("wt")));
        assert_ne!(repository(&d), repository(&scratch()));
        git(&d, &["remote", "add", "origin", "https://example.com/acme/shop.git"]);
        assert_eq!(repository(&d), repository(&d.join("wt")));
        let copy = crate::diagnostics::base_dir(&d).join("tree");
        assert_eq!(repository(&copy), repository(&d));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
