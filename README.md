# gittem

[![CI](https://github.com/olekslitus/gittem/actions/workflows/ci.yml/badge.svg)](https://github.com/olekslitus/gittem/actions/workflows/ci.yml)

**gittem warns you and your coding agents about likely merge conflicts, before anyone merges.**

Agents in separate worktrees can change the same lines without knowing it. gittem runs a small server on your machine, the hub, that compares your worktrees and the open pull requests whose branches you have fetched. You see likely conflicts in your browser. With hooks installed, agents hear about other work on their files when a session starts.

<picture>
  <source srcset="docs/images/conflicts-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/conflicts-light.webp" alt="gittem's Conflicts page: two agents, each in its own worktree, changed the same line of one file">
</picture>

**Status: an early proof of concept.** Expect rough edges, and settings that change between versions. The command below installs the latest release, currently v0.1.1. The docs and the picture show `main`, which [has more](#what-it-does).

## Try it

On Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"   # if gm isn't found; add it to your shell's settings to keep it

cd your-repository
gm up --no-install                     # start the hub and add this repository
gm context install claude --project    # the hooks for Claude Code; or codex, gemini
```

This adds `.gittem/`, an entry in `.mcp.json` and hooks in your agent's settings for this repository. Then connect your agent:

- **Claude Code:** approve `gittem` in `/mcp` if asked.
- **Codex:** run `codex mcp add gittem -- gm mcp`, and trust the hooks in `/hooks`.
- **Gemini CLI:** run `gemini mcp add gittem gm mcp`.

Start a new session of your agent, and open http://127.0.0.1:7420 with the token in `~/.gittem/hub.token`. **Conflicts** shows likely conflicts, and `gm tool conflicts` prints a summary. You can also [build from source](docs/guide/install.md#build-from-source).

## What it does

Besides [conflicts](docs/guide/conflicts.md), gittem helps agents [find code](docs/guide/code-intelligence.md) without reading whole files, [see why CI failed](docs/guide/ci.md), [wait for CI or a merge](docs/guide/watches.md), [run the tests a change reaches](docs/guide/tests.md) (it can miss some, so keep the full run in CI) and [keep notes on code](docs/guide/notes.md). [The docs](https://gittem.com/docs/) have the rest, [every feature](docs/FEATURES.md) is listed as built or planned, and the [benchmarks](https://gittem.com/benchmarks/) say where other tools do better.

**Only on `main`, not in v0.1.1:** a warning right after an edit to the same lines, recovery of wiped work from hook snapshots, an inbox of what needs you, `gm down`, `gm hub install`, and settings in `gittem.toml`.

**Not yet:** there is no Windows release, and pull requests and CI work with GitHub only. The hooks are tested in Claude Code, but not yet in Codex and Gemini CLI themselves. Cursor gets the tools and no hooks.

## What goes where

gittem needs no account or hosted service, and sends its makers nothing. The hub keeps a record of what the hooks did in `~/.gittem`, on your machine. It contacts:

- **GitHub**, to read pull requests and CI, with `gh`'s sign-in, `GITHUB_TOKEN` or `GH_TOKEN` if there is one;
- **your git remote**, to fetch the main branches and update local copies that are only behind and not checked out;
- **deps.dev and OSV**, to look up the packages in your dependency files by name and version. Private package names can be among them. `main` also asks npm and PyPI about licenses.

To turn off the last two, set `GITTEM_FETCH=off` and `GITTEM_OFFLINE=1` before the hub starts.

What gittem tells your agent, code included, goes to the model provider the agent uses. A machine you connect to run jobs uses its own checkout or downloads a copy of the project. [Teammates you pair with](docs/guide/team.md) see your branches, pull requests, agents and changed paths (you can hide the paths). Their hubs can fetch names, signatures and doc comments from your code, and build outputs you share, but not your source files.

## Remove it

With v0.1.1, for each repository:

1. On the hub's home page, under **Projects**, choose **Remove from gittem**. Its files stay.
2. Run `gm context install claude --project --remove`, or with `codex` or `gemini`.
3. Delete the `gittem` entry from `.mcp.json`. For Codex or Gemini CLI, also run `codex mcp remove gittem` or `gemini mcp remove gittem`.
4. Delete `.gittem/` if you don't need the settings and notes in it.

Then stop the hub: `lsof -nP -iTCP:7420 -sTCP:LISTEN` shows its process. Check that the command is `gm`, and `kill` its PID. Last, delete `gm` and `gittem` from `~/.local/bin`. Leave `~/.gittem`: it can hold worktrees you made or removed with `gm worktree`, with work you haven't committed.

## More

[Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Report a vulnerability](SECURITY.md) · [Vision](docs/VISION.md) · [MIT license](LICENSE)
