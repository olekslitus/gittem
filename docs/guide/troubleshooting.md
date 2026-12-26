# When something goes wrong

Find what you see below. These three commands answer most questions, and change nothing:

```sh
gm hub status         # does the hub run, and does it have this repository?
gm context check      # agent rules that never load, and commit hooks that don't run
gm config             # which settings files are read, and what in them is wrong
```

The hub's log is `~/.gittem/hub.log`.

## The agent doesn't use gittem

1. **Start a new session.** An agent reads its tools and hooks when a session starts.
2. **Start it inside the repository**, or in one of its worktrees. gittem uses the folder to tell which project and branch are meant.
3. **Approve the tools.** In Claude Code, `/mcp` should list `gittem` as connected. In Codex, trust the hooks in `/hooks`.
4. **Look at what it was told:** `gm context ledger`. An empty list means that the hooks don't run: `gm context install claude` adds them.
5. **It has the tools and still greps?** Add [the snippet for AGENTS.md](agents.md#a-snippet-for-your-agentsmd).

Hooks that can't reach a hub say nothing and let the agent go on. So a hub that stopped looks like an agent that is told nothing.

## `can't reach the hub`

The hub isn't running. `gm up` in the repository starts it, and `gm hub install` makes it start at every login. If it runs at another address, set `GITTEM_HUB` to it. A command that finds no hub exits with `3`, so a script can tell this from a failure.

## The GUI asks for a token

Paste what is in `~/.gittem/hub.token`. The token lets anyone who has it run commands on your machines, so don't share it.

## Every hook runs twice

You have both the Claude Code plugin and the hooks from `gm context install`. Keep one: `gm context install claude --remove` takes out the second.

## No pull requests or CI

The hub reads GitHub as you. Sign in with `gh auth login`, or set `GITHUB_TOKEN` where the hub runs, then `gm hub restart`. The repository's `origin` must be on GitHub, and only GitHub Actions is supported. If it worked before, `gm github` shows whether GitHub's hourly limit is used up. [What gittem needs from GitHub](ci.md#what-gittem-needs-from-github).

## Answers are about another repository

The hub answers for the project that holds your folder, and for its default project when none does. Add the repository with `gm up`, or name one: `gm tool explore project=shop query="…"`. `gm tool list_projects` lists the names.

## It compares my change with the wrong branch

`gm base` says which branch it uses, and why. To set it:

```toml
# gittem.toml
[branches]
default = "develop"
```

## A command or tool from these docs doesn't exist

These pages follow the `main` branch, which can be ahead of the release you installed. Compare `gm --version` with the [releases](https://github.com/olekslitus/gittem/releases), and [update](install.md#update). To use what isn't released yet, [build from source](install.md#build-from-source).

## The hub uses too much memory

`gm resources memory` shows how much it uses and may use, and `gm resources memory 512MB` sets the amount. Only a person can set it. [How the hub keeps to it](system.md#memory).

## Something else

Look for it in the [open issues](https://github.com/olekslitus/gittem/issues), or open one with the output of `gm --version` and the last lines of `~/.gittem/hub.log`. Read those lines first: they can name your branches and pull requests. An agent can note a problem for you with [`gm feedback`](feedback.md).
