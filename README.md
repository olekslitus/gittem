# gittem

[![CI](https://github.com/olekslitus/gittem/actions/workflows/ci.yml/badge.svg)](https://github.com/olekslitus/gittem/actions/workflows/ci.yml)

**gittem warns you and your coding agents about likely merge conflicts, before anyone merges.**

Agents in separate worktrees can change the same lines without knowing it. gittem runs a small server on your machine, the hub, that compares your worktrees and the open pull requests whose branches you have fetched. You see likely conflicts in your browser, and agents hear about other work on their files when a session starts. It works beside your agent, GitHub and CI.

<picture>
  <source srcset="docs/images/conflicts-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/conflicts-light.webp" alt="gittem's Conflicts page: two agents, each in its own worktree, changed the same line of one file">
</picture>

**Status: an early proof of concept.** Expect rough edges, and settings that change between versions. The command below installs the latest release, currently v0.1.1. The docs and the picture show `main`, which [has more](#not-in-v011-yet).

## Try it

On Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"   # if gm isn't found; add it to your shell's settings to keep it

cd your-repository
gm up --no-install                     # start the hub and add this repository
gm context install claude --project    # let it tell Claude Code what matters; or codex, gemini
```

This adds `.gittem/`, an entry in `.mcp.json` and hooks in your agent's settings for this repository. Without `--no-install`, `gm up` also installs the tools and dependencies your project declares.

- **Codex** also needs `codex mcp add gittem -- gm mcp`, and your approval of the hooks in `/hooks`.
- **Gemini CLI** also needs `gemini mcp add gittem gm mcp`.

Then start a new session of your agent, and open http://127.0.0.1:7420 with the token in `~/.gittem/hub.token`. **Conflicts** shows what will collide; `gm tool conflicts` says the same in a shell. You can also [build from source](docs/guide/install.md#build-from-source).

## What it does

- [Finds likely conflicts](docs/guide/conflicts.md) line by line, in uncommitted edits too.
- [Finds code](docs/guide/code-intelligence.md) for an agent without reading whole files.
- [Says why CI failed](docs/guide/ci.md): the failing tests and errors, from GitHub Actions logs.
- [Wakes an agent](docs/guide/watches.md) that waits for CI or a merge.
- [Runs the tests a change reaches](docs/guide/tests.md). It can miss some, so keep the full run in CI.
- [Keeps notes on code](docs/guide/notes.md) for the next agent that edits it.

[The docs](https://gittem.com/docs/) have the rest, and [every feature](docs/FEATURES.md) is listed as built or planned. The [benchmarks](https://gittem.com/benchmarks/) say where other tools do better.

**Not yet:** there is no Windows release, and pull requests and CI work with GitHub only. The hooks are tested in Claude Code, but not yet in Codex and Gemini CLI themselves. Cursor gets the tools and no hooks.

### Not in v0.1.1 yet

On `main`, and in the next release: telling an agent right after its edit that someone else changes the same lines, restoring uncommitted work that an agent wiped (the hooks save it first), one inbox for what needs you, a list of what agents left running, `gm down`, `gm hub install`, and settings in `gittem.toml` instead of `.gittem/project.yaml`.

## What goes where

gittem needs no account, has no server of its own and sends its makers nothing. What it told your agents is kept in `~/.gittem` on your machine. The hub contacts:

- **GitHub**, to read pull requests and CI, with `gh`'s sign-in, `GITHUB_TOKEN` or `GH_TOKEN` if there is one;
- **your git remote**, to fetch the main branches and update local copies that are only behind and not checked out;
- **deps.dev and OSV**, to look up the packages in your lockfiles by name and version. Private package names can be among them. `main` also asks npm and PyPI about licenses.

To turn off the last two, set `GITTEM_FETCH=off` and `GITTEM_OFFLINE=1` before the hub starts.

What gittem tells your agent, code included, goes to the model provider the agent uses. A machine you connect to run jobs gets a copy of the project. [Teammates you pair with](docs/guide/team.md) see your branches, pull requests, agents and changed paths, and their hubs can fetch names, signatures and doc comments from your code, and build outputs you share. They don't get your source files.

## Remove it

With v0.1.1, in each repository:

1. Run `gm context install claude --project --remove`, or with `codex` or `gemini` if you installed those.
2. Delete the `gittem` entry from `.mcp.json`. For Codex and Gemini CLI, also run `codex mcp remove gittem` or `gemini mcp remove gittem`.
3. Delete `.gittem/` if you don't need the settings and notes in it.

Then stop the hub with `pkill -f "gm hub"`, and delete `gm` and `gittem` from `~/.local/bin`. Leave `~/.gittem`: on macOS it can hold the files of worktrees you made with `gm worktree new`, with work you haven't committed.

## More

[Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Report a vulnerability](SECURITY.md) · [Vision](docs/VISION.md) · [MIT license](LICENSE)
