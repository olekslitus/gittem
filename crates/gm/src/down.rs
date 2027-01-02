//! `gm down`: take back what `gm up` and `gm context install --project` did in a repository.
//!
//! The hub forgets the project, and stops when it was the last one. gittem's entries come out of
//! the files it shares with other tools (`.mcp.json`, the agents' settings), which stay otherwise as
//! they are. What holds someone's work or settings (`.gittem/`, the data folder) is only listed,
//! with the command that removes it, unless `--purge` says to remove it too. Worktrees with their
//! files in what `--purge` deletes stop it: nobody gets those back.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::context_cli::{Dialect, setup};
use crate::worktree::held::{self, Folder, Held, held};

pub struct DownArgs {
    pub path: PathBuf,
    pub hub: String,
    pub purge: bool,
    pub yes: bool,
}

pub async fn run(a: DownArgs) -> anyhow::Result<()> {
    let root = a.path.canonicalize()?;
    let root = crate::up::git_root(&root).unwrap_or(root);
    println!("gm down: {}\n", root.display());
    // Where a link to it leads: its content is meant, not the link.
    let data = held::real(&crate::sysdetect::gittem_dir());
    let token = std::env::var("GITTEM_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| std::fs::read_to_string(data.join("hub.token")).ok().map(|t| t.trim().to_string()));
    let hub = Hub { url: a.hub.trim_end_matches('/').to_string(), token: token.unwrap_or_default() };

    // Asked before anything changes, so a "no" leaves everything as it was.
    let settings = Settings::of(&root, &data);
    let answers = hub.projects().await;
    // A stopped hub on this machine: what it had is in its file.
    let stored = data.join("hub-projects.json");
    let projects = match &answers {
        None if hub.local_port().is_some() => read_stored(&stored),
        _ => answers.clone(),
    };
    let others: Vec<&Value> = projects.iter().flatten().filter(|p| !is_at(p, &root)).collect();
    let remove_data = a.purge && projects.is_some() && others.is_empty() && is_data_dir(&data);
    let mut found = Held::default();
    if a.purge {
        let mut what = Vec::new();
        let mut folders = Vec::new();
        match &settings {
            Settings::None => {}
            Settings::Here(dir) => {
                what.push(format!("{} (settings, notes, extensions, changelog entries)", dir.display()));
                folders.push(Folder::Settings(dir));
            }
            Settings::Apart(..) => {}
            Settings::WithData(dir) => anyhow::bail!(
                "nothing was changed: gittem's data folder is in {}, with this repository's settings, and --purge \
                 can't tell whose is what. Look at what is in there, and delete by hand what you don't need",
                dir.display()
            ),
        }
        if root.join(crate::config::FILE).is_file() {
            what.push(format!("{} (settings, checks)", root.join(crate::config::FILE).display()));
        }
        if remove_data {
            let has = "the hub's data: token, secrets store, team, extensions' data, caches, history";
            what.push(format!("{} ({has})", data.display()));
            folders.push(Folder::Data(&data));
        }
        found = held(&folders, true);
        what.extend(purge_takes(&found, &a)?);
        if !what.is_empty() {
            confirm(&what, &a, &found)?;
            // The answer may have taken a while, and agents make worktrees meanwhile.
            anyhow::ensure!(
                held(&folders, true) == found,
                "nothing was changed: the worktrees changed meanwhile, so run it again"
            );
        }
    }

    let here = projects.iter().flatten().find(|p| is_at(p, &root));
    match (&answers, here) {
        (Some(_), Some(p)) => {
            hub.remove(p["id"].as_str().unwrap_or_default()).await?;
            println!("✓ the hub at {} forgot this project", hub.url);
        }
        (None, Some(_)) => {
            forget_stored(&stored, &root)?;
            println!("✓ the hub, which isn't running, forgot this project");
        }
        (_, None) => println!("· the hub at {} doesn't have this project", hub.url),
    }
    match hub.local_port() {
        Some(port) if projects.is_some() && others.is_empty() => {
            if crate::hub_service::stop(port).await? {
                println!("✓ stopped the hub: it has no other project");
            }
            if let Some(file) = crate::hub_service::uninstall(port)? {
                println!("✓ it no longer starts at login (removed {})", file.display());
            }
        }
        Some(_) if projects.is_some() => println!("· the hub stays for {} other project(s)", others.len()),
        _ => {}
    }

    let mcp = root.join(".mcp.json");
    if remove_mcp(&mcp)? {
        println!("✓ took gittem out of .mcp.json");
    }
    for d in [Dialect::Claude, Dialect::Codex, Dialect::Gemini] {
        let file = setup::hooks_file(d, Some(&root));
        if setup::installed(&file) {
            setup::install(&file, d, "gm", true)?;
            // Nothing else was in it: the file gittem made, and its folder.
            if std::fs::read_to_string(&file).is_ok_and(|t| t.trim() == "{}") {
                std::fs::remove_file(&file)?;
                if let Some(dir) = file.parent() {
                    std::fs::remove_dir(dir).ok();
                }
            }
            println!("✓ took gittem's hooks out of {}", file.strip_prefix(&root).unwrap_or(&file).display());
        }
    }

    if projects.is_some() && others.is_empty() {
        for (file, done) in crate::secrets::stop_protecting() {
            match done {
                Ok(()) => println!("✓ took gm's settings for secrets out of {}", file.display()),
                Err(e) => println!("· {} is left as it is: {e:#}", file.display()),
            }
        }
    } else if crate::secrets::protects() {
        println!("· gm's settings for secrets stay in your agents' settings: other projects may use them");
    }

    let mut left: Vec<(String, String)> = Vec::new();
    match &settings {
        Settings::None => {}
        Settings::Here(dir) => {
            let folder = Folder::Settings(dir);
            let now = held(&[folder], true);
            if a.purge && now.worktrees.is_empty() {
                held::delete(folder, &now, &[])?;
                purged(dir, ".gittem/", &mut left)?;
            } else {
                left.push(folder_left(dir, ".gittem/ (notes, extensions, older settings)", &now));
            }
        }
        Settings::Apart(link) => left.push((
            format!("{}, a link to this repository's settings and notes", link.display()),
            format!("rm {}    # the link; what it leads to stays", quoted(link)),
        )),
        Settings::WithData(dir) => left.push((
            format!("{} (this repository's settings and notes, and the hub's data)", dir.display()),
            "look at what is in there, and delete by hand what you don't need".into(),
        )),
    }
    let file = root.join(crate::config::FILE);
    if file.is_file() {
        if a.purge {
            std::fs::remove_file(&file)?;
            println!("✓ removed {}", crate::config::FILE);
        } else {
            left.push((format!("{} (settings, checks)", crate::config::FILE), format!("rm {}", quoted(&file))));
        }
    }
    for (d, name) in [(Dialect::Claude, "claude"), (Dialect::Codex, "codex"), (Dialect::Gemini, "gemini")] {
        let file = setup::hooks_file(d, None);
        if setup::installed(&file) {
            left.push((
                format!("hooks for every repository, in {}", file.display()),
                format!("gm context install {name} --remove"),
            ));
        }
    }
    let folder = Folder::Data(&data);
    // Once more, now that the hub has stopped: that can take a while.
    let now = remove_data.then(|| held(&[folder], true)).filter(|now| now.worktrees.is_empty());
    if let Some(now) = now {
        held::delete(folder, &now, &found.trash)?;
        purged(&data, &data.display().to_string(), &mut left)?;
    } else if is_data_dir(&data) && !matches!(settings, Settings::WithData(_)) {
        left.push(if others.is_empty() {
            data_left(&data, &held(&[folder], false))
        } else {
            (
                format!("{} (the hub's data, which other projects use)", data.display()),
                "gm down, in each of them first".into(),
            )
        });
    }
    if let Ok(gm) = std::env::current_exe() {
        left.push(("the gm command".into(), format!("rm {}", quoted(&gm))));
    }
    println!("\nLeft, with the command that removes each:");
    for (what, how) in left {
        println!("  {what}\n    {how}");
    }
    Ok(())
}

/// The repository's `.gittem/`.
enum Settings {
    None,
    Here(PathBuf),
    /// It is a link: what it leads to may be others' too.
    Apart(PathBuf),
    /// The data folder is in it: GITTEM_HOME can name any folder.
    WithData(PathBuf),
}

impl Settings {
    /// In the home folder, `.gittem` is gittem's data folder, also while GITTEM_HOME names another.
    fn of(root: &Path, data: &Path) -> Settings {
        let dir = root.join(".gittem");
        let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".gittem"));
        let of_hub = is_data_dir(&dir) || held::same(&dir, data) || home.is_some_and(|h| held::same(&dir, &h));
        if !dir.is_dir() || of_hub {
            Settings::None
        } else if held::real(data).starts_with(held::real(&dir)) {
            Settings::WithData(dir)
        } else if dir.is_symlink() {
            Settings::Apart(dir)
        } else {
            Settings::Here(dir)
        }
    }
}

/// Say that what gittem made in `dir` is gone, and what is still there.
fn purged(dir: &Path, name: &str, left: &mut Vec<(String, String)>) -> anyhow::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("✓ removed {name}");
            return Ok(());
        }
        d => d.and_then(|d| d.map(|e| e.map(|e| e.file_name())).collect::<Result<Vec<_>, _>>()),
    };
    let entries = entries.map_err(|e| anyhow::anyhow!("looking at what is left in {}: {e}", dir.display()))?;
    println!("✓ removed what gittem made in {name}");
    let names: Vec<_> = entries.iter().map(|n| n.to_string_lossy()).collect();
    left.push((
        format!("{}: gittem didn't make these, or they came meanwhile: {}", dir.display(), names.join(", ")),
        "look at them, and delete by hand what you don't need".into(),
    ));
    Ok(())
}

const WHERE: &str = "On macOS, a worktree can be in a folder beside your repository while its files are on a disk image in \
                     gittem's data folder.";

/// What `--purge` deletes beside the folders themselves, one line each. An error when that is the
/// files of a worktree, or, with `--yes`, changes that are only in the trash.
fn purge_takes(found: &Held, a: &DownArgs) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(
        found.worktrees.is_empty(),
        "nothing was changed: --purge would delete these files, which are work or may be:{}\n\
         Keep what you need: commit it, or copy it to another folder. Then do what is said below each, and run this \
         again. {WHERE}",
        found.lines("  ")
    );
    let work: Vec<String> =
        found.trashed_work().map(|t| format!("removed worktree {}\n    to keep it, {}", t.what, t.how)).collect();
    anyhow::ensure!(
        work.is_empty() || !a.yes,
        "nothing was changed: --purge also empties the trash, and --yes doesn't cover what may only be there:\n  {}\n\
         To delete it, run this in a terminal without --yes: it asks.",
        work.join("\n  ")
    );
    let rest = found.trash.len() - work.len();
    let mut takes = work;
    if rest > 0 {
        takes.push(format!("{rest} removed worktree(s) in the trash, with nothing uncommitted"));
    }
    Ok(takes)
}

/// The line about the data folder when it stays. Never a command that deletes it whole: it may have
/// worktrees' files in it when someone runs that later.
fn data_left(data: &Path, found: &Held) -> (String, String) {
    let (what, _) = folder_left(data, &format!("{} (the hub's data)", data.display()), found);
    (what, "gm down --purge    # names what it deletes, and asks; it stops for worktrees".into())
}

/// The line about a folder that stays, and what removes it: never a command that would take
/// someone's work along.
fn folder_left(dir: &Path, name: &str, found: &Held) -> (String, String) {
    let work: Vec<String> = found.trashed_work().map(|t| format!("\n      {}\n        {}", t.what, t.how)).collect();
    if found.worktrees.is_empty() && work.is_empty() {
        if found.foreign.is_empty() {
            return (name.to_string(), format!("rm -r {}", quoted(dir)));
        }
        let names: Vec<_> = found.foreign.iter().filter_map(|f| Some(f.file_name()?.to_string_lossy())).collect();
        let what = format!("{name}, with something in it that gittem didn't make: {}", names.join(", "));
        return (what, "gm down --purge    # deletes only what gittem made, and asks".into());
    }
    let mut what = format!("{name}. Don't delete it yet, it holds work, or what may be:");
    if !found.worktrees.is_empty() {
        what += &found.lines("      ");
        what += &format!("\n    {WHERE} After a restart, `gm worktree mount` in the repository mounts it again.");
    }
    if !work.is_empty() {
        what += &format!("\n    Removed worktrees, in the trash:{}", work.concat());
    }
    (what, "gm down --purge    # once you've kept what you need: it says what it deletes, and asks".into())
}

fn confirm(what: &[String], a: &DownArgs, found: &Held) -> anyhow::Result<()> {
    println!("--purge deletes for good:");
    for w in what {
        println!("  {w}");
    }
    if a.yes {
        println!();
        return Ok(());
    }
    let again = if found.trashed_work().next().is_some() { "in a terminal" } else { "with --yes" };
    anyhow::ensure!(std::io::stdin().is_terminal(), "nothing was changed: run it again {again} to delete these");
    print!("Delete? [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    anyhow::ensure!(matches!(answer.trim(), "y" | "Y" | "yes"), "nothing was changed");
    println!();
    Ok(())
}

pub fn quoted(p: &Path) -> String {
    let s = p.display().to_string();
    let plain = s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    if plain { s } else { format!("'{}'", s.replace('\'', r"'\''")) }
}

/// GITTEM_HOME can name any folder: only one a hub wrote to is gittem's to delete.
fn is_data_dir(p: &Path) -> bool {
    p.join("hub.token").is_file()
}

fn is_at(project: &Value, root: &Path) -> bool {
    project["path"].as_str().is_some_and(|p| Path::new(p).canonicalize().is_ok_and(|p| p == root))
}

/// Take the `gittem` server out of an `.mcp.json`, and the file when nothing else is in it.
fn remove_mcp(path: &Path) -> anyhow::Result<bool> {
    let Ok(text) = std::fs::read_to_string(path) else { return Ok(false) };
    let mut v: Value = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("{} isn't valid JSON ({e}): take the gittem entry out by hand", path.display()))?;
    let Some(servers) = v["mcpServers"].as_object_mut() else { return Ok(false) };
    if servers.shift_remove("gittem").is_none() {
        return Ok(false);
    }
    let empty = servers.is_empty() && v.as_object().is_some_and(|o| o.len() == 1);
    if empty {
        std::fs::remove_file(path)?;
    } else {
        std::fs::write(path, serde_json::to_string_pretty(&v)? + "\n")?;
    }
    Ok(true)
}

/// The projects a hub that isn't running would load.
fn read_stored(file: &Path) -> Option<Vec<Value>> {
    let v: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    v["projects"].as_array().cloned()
}

fn forget_stored(file: &Path, root: &Path) -> anyhow::Result<()> {
    let mut v: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    if let Some(ps) = v["projects"].as_array_mut() {
        ps.retain(|p| !is_at(p, root));
    }
    Ok(crate::files::write_atomic(file, &serde_json::to_vec_pretty(&v)?)?)
}

struct Hub {
    url: String,
    token: String,
}

impl Hub {
    async fn projects(&self) -> Option<Vec<Value>> {
        let r = reqwest::Client::new()
            .get(format!("{}/api/hub", self.url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?;
        if !r.status().is_success() {
            return None;
        }
        r.json::<Value>().await.ok()?["projects"].as_array().cloned()
    }

    async fn remove(&self, id: &str) -> anyhow::Result<()> {
        let url = format!("{}/api/projects/{}", self.url, crate::text::urlencode(id));
        let r = reqwest::Client::new().delete(url).bearer_auth(&self.token).send().await?;
        anyhow::ensure!(r.status().is_success(), "the hub didn't remove the project: {}", r.status());
        Ok(())
    }

    /// The hub's port, when its address is this machine.
    fn local_port(&self) -> Option<u16> {
        let (host, port) = self.url.strip_prefix("http://")?.rsplit_once(':')?;
        matches!(host, "127.0.0.1" | "localhost" | "[::1]").then(|| port.parse().ok())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(worktree: bool, trash: &[bool]) -> Held {
        let mut h = Held::default();
        if worktree {
            let (what, how) = ("2 uncommitted changes".into(), "gm worktree rm /src/shop.worktrees/tax".into());
            h.worktrees.insert("/src/shop.worktrees/tax".into(), held::Item { what, how });
        }
        h.trash = trash
            .iter()
            .map(|work| held::Trashed {
                at: "/home/ann/.gittem/worktrees/gift-1/trash/gift-1".into(),
                what: "/src/gift (gift)".into(),
                how: "gm worktree restore gift-1".into(),
                work: *work,
            })
            .collect();
        h
    }

    #[test]
    fn purge_never_takes_work_along_unasked() {
        let args = |yes| DownArgs { path: ".".into(), hub: String::new(), purge: true, yes };
        let takes = |h: &Held, yes| purge_takes(h, &args(yes)).map_err(|e| e.to_string());
        assert_eq!(takes(&found(false, &[]), true).unwrap(), Vec::<String>::new());
        // A worktree's files: whatever the flags say.
        for yes in [false, true] {
            let e = takes(&found(true, &[]), yes).unwrap_err();
            assert!(
                e.contains("/src/shop.worktrees/tax: 2 uncommitted changes") && e.contains("gm worktree rm"),
                "{e}"
            );
        }
        // Changes only the trash has: named in the question, and not covered by --yes.
        let trash = found(false, &[true, false]);
        let asked = takes(&trash, false).unwrap();
        assert!(asked[0].contains("/src/gift (gift)") && asked[0].contains("gm worktree restore gift-1"), "{asked:?}");
        assert!(asked[1].starts_with("1 removed worktree(s)"), "{asked:?}");
        assert!(takes(&trash, true).unwrap_err().contains("without --yes"));
        assert!(takes(&found(false, &[false]), true).is_ok());
    }

    /// The home folder can be a project, and GITTEM_HOME can name any folder.
    #[test]
    fn the_data_folder_is_never_a_repositorys_settings() {
        let home = std::env::temp_dir().join(format!("gm-down-{}", uuid::Uuid::new_v4().simple()));
        let (data, repo) = (home.join(".gittem"), home.join("shop"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(repo.join(".gittem")).unwrap();
        assert!(matches!(Settings::of(&repo, &data), Settings::Here(_)));
        assert!(matches!(Settings::of(&home, &data), Settings::None));
        assert!(matches!(Settings::of(&home.join("none"), &data), Settings::None));
        assert!(matches!(Settings::of(&repo, &repo.join(".gittem")), Settings::None));
        // A data folder that only this project uses, in the folder `gm init` has git ignore.
        std::fs::create_dir_all(repo.join(".gittem/cache/home")).unwrap();
        assert!(matches!(Settings::of(&repo, &repo.join(".gittem/cache/home")), Settings::WithData(_)));
        #[cfg(unix)]
        {
            std::fs::create_dir_all(home.join("linked")).unwrap();
            std::os::unix::fs::symlink(repo.join(".gittem"), home.join("linked/.gittem")).unwrap();
            assert!(matches!(Settings::of(&home.join("linked"), &data), Settings::Apart(_)));
        }
        // Another setup's, while GITTEM_HOME names a second one.
        std::fs::write(data.join("hub.token"), "t").unwrap();
        assert!(matches!(Settings::of(&home, &home.join("second")), Settings::None));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn down_gives_no_command_that_deletes_work() {
        let left = |h: Held| folder_left(Path::new("/home/ann/.gittem"), "the data", &h);
        assert_eq!(left(found(false, &[false])).1, "rm -r /home/ann/.gittem");
        assert!(data_left(Path::new("/home/ann/.gittem"), &Held::default()).1.starts_with("gm down --purge"));
        let (what, how) = left(Held { foreign: vec!["/home/ann/.gittem/mine".into()], ..Held::default() });
        assert!(what.ends_with("didn't make: mine") && how.starts_with("gm down --purge"), "{what}\n{how}");
        for h in [found(true, &[]), found(false, &[true]), found(true, &[true])] {
            let (what, how) = left(h);
            assert!(!how.contains("rm -r") && !what.contains("rm -r"), "{what}\n{how}");
            assert!(what.contains("gm worktree rm") || what.contains("gm worktree restore"), "{what}");
        }
    }

    #[test]
    fn only_gittems_entry_leaves_mcp_json() {
        let dir = std::env::temp_dir().join(format!("gm-down-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(".mcp.json");
        assert!(!remove_mcp(&f).unwrap(), "no file");
        std::fs::write(&f, r#"{"mcpServers":{"gittem":{"command":"gm"},"other":{"command":"x"}}}"#).unwrap();
        assert!(remove_mcp(&f).unwrap());
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({ "mcpServers": { "other": { "command": "x" } } }));
        assert!(!remove_mcp(&f).unwrap(), "already out");
        std::fs::write(&f, r#"{"mcpServers":{"gittem":{"command":"gm"}}}"#).unwrap();
        assert!(remove_mcp(&f).unwrap());
        assert!(!f.exists(), "the file gm up made");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stopped_hub_forgets_only_this_project() {
        let dir = std::env::temp_dir().join(format!("gm-down-{}", uuid::Uuid::new_v4().simple()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let f = dir.join("hub-projects.json");
        let stored =
            serde_json::json!({ "default": "a", "projects": [{ "id": "a", "path": a }, { "id": "b", "path": b }] });
        std::fs::write(&f, stored.to_string()).unwrap();
        forget_stored(&f, &a.canonicalize().unwrap()).unwrap();
        let left = read_stored(&f).unwrap();
        assert_eq!(left.iter().map(|p| p["id"].as_str().unwrap()).collect::<Vec<_>>(), ["b"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_hub_elsewhere_isnt_this_machines() {
        let port = |url: &str| Hub { url: url.into(), token: String::new() }.local_port();
        assert_eq!(port("http://127.0.0.1:7420"), Some(7420));
        assert_eq!(port("http://100.64.0.1:7420"), None);
        assert_eq!(port("https://hub.example.com"), None);
    }
}
