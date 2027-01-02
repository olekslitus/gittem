# gittem

[![CI](https://github.com/olekslitus/gittem/actions/workflows/ci.yml/badge.svg)](https://github.com/olekslitus/gittem/actions/workflows/ci.yml)

**gittem warns you and your coding agents when their changes to one repository will conflict, before anyone merges.**

Agents in separate worktrees can't see each other's changes. gittem runs a small server on your machine, the hub, that compares every worktree and open pull request. You see the result in your browser, and your agents are told when a session starts. It works beside your agent, GitHub and CI, and replaces none of them.

<picture>
  <source srcset="docs/images/conflicts-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/conflicts-light.webp" alt="gittem's Conflicts page: two agents, each in its own worktree, changed the same line of one file">
</picture>

**Status: an early proof of concept.** Expect rough edges, and settings that change between versions. The command below installs v0.1.1, from 19 December 2026. The docs and the picture show `main`, which [has more](#not-in-v011-yet).

## Try it

On Linux or macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh

cd your-repository
gm up --no-install                     # start the hub and add this repository
gm context install claude --project    # let it tell Claude Code what matters; or codex, gemini
```

Start a new session of your agent there, and open http://127.0.0.1:7420. The page asks for the token in `~/.gittem/hub.token`.

Codex and Gemini CLI need one more command: `codex mcp add gittem -- gm mcp`, or `gemini mcp add gittem gm mcp`. You can also [build from source](docs/guide/install.md#build-from-source).

## What it does

- [Finds conflicts](docs/guide/conflicts.md) line by line, in uncommitted edits too.
- [Finds code](docs/guide/code-intelligence.md) for an agent without reading whole files.
- [Says why CI failed](docs/guide/ci.md): the failing test and its error.
- [Wakes an agent](docs/guide/watches.md) when CI finishes or a pull request merges.
- [Runs the tests a change reaches](docs/guide/tests.md). It can miss some, so keep the full run in CI.
- [Keeps notes on code](docs/guide/notes.md) for the next agent that edits it.

[The docs](https://gittem.com/docs/) have the rest, and [every feature](docs/FEATURES.md) is listed as built or planned. The [benchmarks](https://gittem.com/benchmarks/) say where other tools do better.

**Not yet:** there is no Windows release, and pull requests and CI work with GitHub only. The hooks are tested in Claude Code, but not yet in Codex and Gemini CLI themselves. Cursor gets the tools and no hooks.

### Not in v0.1.1 yet

These are on `main` and come with the next release:

- telling an agent right after its edit that someone else is changing the same lines;
- bringing back uncommitted work that an agent wiped;
- the inbox, and the list of what agents left running;
- `gm down`, `gm hub install`, and settings in `gittem.toml` instead of `.gittem/project.yaml`.

## What goes where

gittem has no account, no server of its own and no usage tracking. The hub:

- reads pull requests and CI from GitHub, if `gh` is signed in or `GITHUB_TOKEN` is set;
- fetches the main branches from your git remote, unless `GITTEM_FETCH=off`;
- looks up your public packages by name and version on deps.dev, OSV, npm and PyPI, unless `GITTEM_OFFLINE=1`.

Set those two variables where the hub starts, such as in front of `gm up`.

What gittem tells your agent, code included, goes to that agent's model provider. If you connect a machine to run jobs, it gets a copy of the project. If you [pair with a teammate](docs/guide/team.md), their hub gets branch and file names, the code index (names, signatures and doc comments) and build outputs you share, but not your source files.

## Remove it

With v0.1.1:

1. In each repository, run `gm context install claude --project --remove`. Then delete the `gittem` entry in `.mcp.json`, and `.gittem/`, which holds its settings and any notes you wrote.
2. Stop the hub: `pkill -f "gm hub"`.
3. Delete the program: `rm ~/.local/bin/gm ~/.local/bin/gittem`.

Leave `~/.gittem`, the hub's data. If you used `gm worktree new` on macOS, it can hold those worktrees' files, with work you haven't committed.

## More

[Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Report a vulnerability](SECURITY.md) · [Vision](docs/VISION.md) · [MIT license](LICENSE)
