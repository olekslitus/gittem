# Install, update, remove

The [quick start](getting-started.md) is enough for most people. This page has the other ways to install gittem, how to keep it running and up to date, and how to take it out.

## Install a release

```sh
curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh
```

It puts `gm` and `gittem` (one program, two names) in `~/.local/bin`, after checking the archive's SHA-256. There are builds for Linux and macOS, on x86_64 and arm64. On Linux they need glibc 2.34 or newer, as in Ubuntu 22.04, Debian 12 and RHEL 9; not musl (Alpine). `GITTEM_VERSION=0.1.1` picks a release, and `GITTEM_INSTALL_DIR` another folder.

If your shell then doesn't find `gm`, add `~/.local/bin` to your `PATH`.

## Build from source

You need Rust (cargo), Node.js with pnpm, and git. Docker is optional (for the cloud node). The hub embeds the GUI, so build the GUI first:

```sh
git clone https://github.com/olekslitus/gittem && cd gittem
(cd web && pnpm install && pnpm build)
cargo build --release          # produces target/release/gm
cargo install --path crates/gm # puts gm and gittem on your PATH
```

## Start the hub at login

`gm up` starts the hub in the background, and a restart of the machine ends it.

```sh
gm hub install      # start it now, at every login, and again after a crash
gm hub status       # does it run, and with which projects?
gm hub stop         # stop it
```

See [`gm hub`](../reference/cli.md#gm-hub).

## Update

Install the new version the way you installed the old one, then:

```sh
gm hub restart
```

The hub becomes the new version with its ports open, so agents' new requests wait a moment instead of failing. Only on macOS, a hub you installed with `gm hub install` closes its ports for that moment.

Services you started run again, except those with [`restart = "no"`](../reference/config.md#services). Agents you started on the Worktrees page end, and so do services that agents started: start them again. Agents pick up new tools in their next session.

**From 0.1.1, once:** that hub can't hand over, so stop it and start it again: `gm hub stop`, then `gm up` in a repository. `gm hub status` shows the new version. Your projects, notes, watches and secrets stay. If `gm hub stop` finds no hub although the old one answers, install `lsof`, which it needs for a hub this old, or stop the hub the way you started it.

If you installed the hooks with `gm context install claude` (or `codex`, `gemini`), run that again: a new version can add hooks.

## Add a project

A hub can serve several projects (repositories). Add them in any of these ways:

| You have | Run | What happens |
|---|---|---|
| An empty folder | `gm init [path]` | `git init -b main`, `gittem.toml` with an example check, `AGENTS.md`, `CLAUDE.md` (which imports `AGENTS.md`) and `.gitignore`, then adds the project to the hub. Existing files are never overwritten. |
| An existing repository | `gm onboard [path]` | Indexes it and reports git, the GitHub origin and sign-in, languages, test files and runners, CI/CD, agent rule files and gaps, checks (and how many prose rules could become checks), and the services map. Writes only `gittem.toml` (if missing) and adds the project to the hub. `--dry-run` writes nothing. |
| A path, and a running hub | `gm hub --repo PATH` | Adds PATH if needed and makes it the default project. |

`gm init` on a folder that already has code onboards it instead. Projects are remembered in `~/.gittem/hub-projects.json`. Switch between them in the GUI's top bar.

## Desktop app

A window of its own for the GUI, with `gm` inside. Releases don't have it yet; build it from a clone, after [`gm`](#build-from-source):

```sh
cd desktop && pnpm install
pnpm start   # without packaging it
pnpm dist    # an installer for this machine, in desktop/dist/
```

| System | File | Install |
|---|---|---|
| macOS 13 or later | `gittem-desktop-<version>-macos-<arm64 or x86_64>-UNSIGNED.dmg` | Open it and drag gittem to Applications |
| Debian 12, Ubuntu 22.04 or later | `gittem-desktop-<version>-linux-<arm64 or x86_64>.deb` | `sudo apt install ./gittem-desktop-*.deb` |
| Other Linux desktops | `gittem-desktop-<version>-linux-<arm64 or x86_64>.AppImage` | `chmod +x` it and open it |

`UNSIGNED` means that Apple doesn't know who made the app. It runs on the Mac that built it; one that downloaded it warns, and may refuse to open it.

On Ubuntu take the `.deb`. Chromium puts a sandbox around the page that the app shows, and since 24.04 Ubuntu allows that only to programs with permission for it, which the `.deb` brings. An AppImage on a system that doesn't allow it runs without the sandbox.

The app uses the hub that already runs on `127.0.0.1:7420`, whatever its version, and leaves it running when you quit. If there is none, it asks for a repository the first time, starts `gm hub`, and joins this machine as a node. What the app started stops when you quit it. To keep a hub for your agents whether the app is open or not, run [`gm hub install`](#start-the-hub-at-login) once: the app then uses that one.

- **Closing the window.** On macOS the app stays in the menu bar, and the hub and the node keep running. On Linux closing the window quits the app, because many desktops have no tray to find it in again.
- **More repositories.** **Hub → Choose repository…** adds one to the hub that runs. On Linux, Alt shows the menu.
- **Tools.** An app opened from Finder or a launcher doesn't get your shell's `PATH`. The app asks your login shell for it, so that the hub finds git, language tools and agents where you do. After changing your shell's `PATH`, quit the app and open it again.
- **Commands.** The `gm` in the app is for the app. For `gm` in a terminal, and for your agents, [install a release](#install-a-release) too.
- **Logs.** **Hub → Open logs folder**: `~/Library/Logs/gittem/` on macOS, `~/.config/gittem-desktop/logs/` on Linux.
- **Port taken.** If another program has port 7420, the app says so and starts nothing.

To remove it, quit it and delete the app, or run `sudo apt remove gittem-desktop`. Its own settings are in `~/Library/Application Support/gittem/` on macOS and `~/.config/gittem-desktop/` on Linux. The hub's data in `~/.gittem` is shared with the commands; see [Remove](#remove).

## What the GUI has

The hub serves its GUI at http://127.0.0.1:7420. The first visit asks for the token, which is in `~/.gittem/hub.token`; `gm hub` also prints a URL with the token in it. Each group in the sidebar answers one question:

| Group | Question | Pages | Guide |
|---|---|---|---|
| Home | What needs me? | Counts that need attention, across everything below | |
| Work | What's happening right now? | Worktrees, Team, Pull requests, Conflicts, Watches | [work in flight](in-flight.md) |
| Agents | What are my agents doing? | Agent context, Left behind | [agent context](health.md#agent-context), [left behind](in-flight.md#left-behind) |
| Code | What is this code? | Code, Services, Dependencies, Design system, Changelog | [codebase map](codebase.md) |
| Health | Is the code getting better or worse? | Coverage, Dead code, Comments | [health](health.md) |
| Ship | What's running and live? | Jobs, CI wait | [jobs](in-flight.md#jobs), [CI wait](in-flight.md#ci-wait) |
| Machines | What runs the work? | Nodes, Resources | [machines](system.md), [resources](resources.md) |
| Settings | How is it set up? | Settings, Secrets | [settings](system.md#settings), [secrets](secrets.md) |

Press ⌘K to search. Pages that show sample data (previews of planned features) are hidden unless you turn on **Settings → Show previews**.

## Run the pieces yourself

```sh
gm hub --repo ~/src/my-repo                     # hub on 127.0.0.1:7420
gm node --token <token> --workdir ~/src/my-repo # this machine as a node
```

The hub prints a URL like `http://127.0.0.1:7420/?token=<token>`. Open it once: the GUI stores the token and removes it from the address bar. When its output goes to a file, the hub leaves the token out and says where it is (`~/.gittem/hub.token`). If the token is ever rejected, the GUI asks you to paste it.

The hub's token comes from `--token`, else `GITTEM_TOKEN`, else `~/.gittem/hub.token` (created if missing). The other commands read `GITTEM_HUB` and `GITTEM_TOKEN` from the environment, so you can export them once instead of passing `--hub` and `--token` each time.

To connect an agent to a hub at another address or with another token:

```sh
claude mcp add gittem -- gm mcp --hub http://127.0.0.1:7420 --token <token>
```

## A demo from a clone

```sh
scripts/demo.sh                 # hub + this machine + a cloud node (Docker container), indexes this repo
SIM_DESKTOP=1 scripts/demo.sh   # also adds a simulated always-on "mac-mini" node, to show job placement
scripts/demo.sh ~/src/some-repo # index and run jobs against another repo
scripts/demo.sh stop
```

The script:
- builds the web GUI and `gm`;
- starts the hub on `127.0.0.1:7420` (set `PORT` to change it);
- connects this machine as a node, with the repo as its working directory;
- starts a cloud node in a Docker container, if Docker is running;
- prints the GUI URL and the Claude Code MCP command, and opens the GUI.

Logs go to `target/demo/*.log`. The token is kept in `~/.gittem/hub.token` (created if missing).

## Remove

```sh
gm down             # in each repository
gm down --purge     # in the last one: also delete gittem's own files, after asking
gm hub uninstall    # if you had it start at login
```

`gm down` makes the hub forget the repository, and takes gittem's entries out of `.mcp.json` and the agent settings. The hub stops when that was its last project. The command lists what is left, with the command that removes each.

`gm down --purge` also deletes:

- `.gittem/` and `gittem.toml` in the repository: your settings, checks, notes, extensions and changelog entries. Commit first what you want to keep;
- when no other project uses the hub, `~/.gittem`: the token, the secrets store, caches, history, and the trash of worktrees you removed.

It lists them and asks first. It deletes by name, so a file of yours with another name stays, and is listed. **Don't delete `~/.gittem` by hand** while you have worktrees. On macOS, a worktree of a large repository (10,000 files or more, unless you set it otherwise) has its folder beside your checkout, but its files are on [a disk image](worktrees.md) in `~/.gittem`.

`gm down --purge` changes nothing when it finds a worktree there, or something it can't look at. It says what in it isn't committed or pushed, and what to do. Keep what you need, run `gm worktree rm` on it, and try again. With `--yes`, it also stops for removed worktrees whose uncommitted changes are only in the trash: `gm worktree restore` brings them back. Without `--yes`, it asks whether to delete them.

Without `--purge` those worktrees stay. After a restart, `gm worktree mount` in the repository mounts them again, which the hub did before.

A Claude Code plugin is removed with `/plugin`. Last, delete `gm` and `gittem` from `~/.local/bin`.
