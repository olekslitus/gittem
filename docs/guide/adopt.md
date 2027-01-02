# Bring an existing project to gittem

You have a repository, perhaps with agents already working in it on one or more machines. gittem goes in beside them: it reads the repository and its worktrees, changes no branch, and stops no agent. This page is the order to do it in. For a first look on one repository, the [quick start](getting-started.md) is enough.

- [1. The first machine](#1-the-first-machine)
- [2. Agents that are already running](#2-agents-that-are-already-running)
- [3. More machines](#3-more-machines)
- [4. Your team](#4-your-team)
- [What to turn on, in which order](#what-to-turn-on-in-which-order)
- [What changes in daily work](#what-changes-in-daily-work)
- [Take it out again](#take-it-out-again)

## 1. The first machine

[Install `gm`](getting-started.md#1-install), then in the repository's main checkout:

```sh
gm onboard --dry-run    # what the repository has and lacks; writes nothing
gm up --no-install      # start the hub, add the repository, write gittem.toml and .mcp.json
gm hub install          # optional: keep the hub running after a crash and at every login
```

`gm up` writes two files, `gittem.toml` and a `gittem` entry in `.mcp.json`. Read them and commit them to the default branch: that is how every other checkout, machine and teammate gets the same setup. The hub's token is never written into the repository.

The hub finds the worktrees that exist, whichever tool made them, and the open pull requests when `gh` is signed in. Open http://127.0.0.1:7420 and look at **Work → Worktrees** and **Work → Conflicts**: the work in flight is there before any agent uses gittem.

## 2. Agents that are already running

A session reads its MCP servers and hooks when it starts, so a running one goes on as before, without gittem. There is no need to stop it. Connect the next one:

- **Claude Code:** install the plugin for your account. It brings the MCP server, the hooks and the workflow, and works in every worktree at once:

  ```sh
  /plugin marketplace add olekslitus/gittem
  /plugin install gittem@gittem
  ```

- **Codex and Gemini CLI:** add the MCP server and the hooks for your account:

  ```sh
  codex mcp add gittem -- gm mcp   && gm context install codex
  gemini mcp add gittem gm mcp     && gm context install gemini
  ```

**Worktrees made before you committed `.mcp.json`** don't have the file, and a session in them doesn't find gittem through it. The setup for your account above doesn't depend on it. Otherwise they get it when their branch next takes in the default branch.

To bring in a long session now, end it at a good moment and resume it (`claude --resume`): it keeps its conversation and starts with gittem.

When everyone works in worktrees, nobody updates the main checkout. That is fine: [code search](code-intelligence.md) then answers agents in worktrees from the default branch as last fetched.

## 3. More machines

Which one you need depends on what the other machine does:

| The other machine | Set up | What you get |
|---|---|---|
| Has its own clone, with agents working in it | Its own hub: step 1 there, then pair the two | Agents on each machine hear about the other's work on the same files, and can send messages |
| Only runs work for you (tests, builds) | A node: `gm node --hub http://<hub>:7420 --token <token>` | [Jobs](system.md) go to the machine that is free |
| Runs agents, but can't hold the code index, or is a container | [`/mcp` over HTTP](../reference/mcp.md) with a key from `gm hub key add` | The agents there read code through your hub |

To pair two hubs, each needs an address the other reaches, such as one on your private network:

```sh
gm hub install --team-listen <its address>:7421    # on both, each with its own
gm team invite                                       # on the first: prints the next line
gm team join 'gittem-invite:…'                       # on the second
```

Paired hubs share branch names, pull request numbers, agent names and the paths being changed. Code stays on its machine. A node is different: anyone with the hub's token can run commands on it, so give that only to machines you own.

## 4. Your team

Once `gittem.toml` and `.mcp.json` are on the default branch, a teammate installs `gm`, runs `gm up` in their clone, and has the same tools, checks and test commands as you. Each person has a hub of their own; nobody depends on yours.

Pair hubs with `gm team invite`, as above. One invite each is enough: your hub introduces a new member to the others. See [Team](team.md).

Someone who doesn't want gittem does nothing. The two files don't affect them, except that Claude Code asks once whether to use the server named in `.mcp.json`.

## What to turn on, in which order

Everything at once is hard to judge. A good order:

1. **The first day: reading and warnings.** The MCP tools and the hooks. They only inform, and block nothing.
2. **The first week: waiting and tests.** Have agents use [`gm wait`](ci.md) instead of polling CI, and [`gm test --affected`](tests.md) before a push. CI still runs everything.
3. **When you trust it: rules.** Turn what your agent instructions repeat into [checks](checks.md), first as warnings.
4. **When you need it:** [resources](resources.md) that start on demand, [build caches](build-caches.md) shared between worktrees, [secrets](secrets.md) without `.env` files.

Tell agents to report what was wrong or got in the way, with the `feedback` tool or [`gm feedback`](feedback.md). The reports stay on your machine, and show after a week what to turn off. To see in numbers whether gittem helps in your projects, turn on [`gm stats`](stats.md).

## What changes in daily work

- **You** keep using your coding agent as before, and open the [inbox](inbox.md) to see what needs you: a red pull request, a conflict, a question.
- **An agent** hears at the start of a session where it is and what happened, before an edit who uses the code, and after it who else is changing the same lines.
- **Before it says it is done**, it runs `check_changes`: the rules, types and tests its change touches.
- **After a push** it waits in the background, and wakes when CI fails or the pull request merges.

[An agent's workflow](agents.md) has each step with its tool.

## Take it out again

`gm down` in the repository removes gittem from it: the hub forgets the project, and gittem's entries leave `.mcp.json` and the agent settings. It lists what is left, with the command that removes each. Remove a plugin with `/plugin`, and the login service with `gm hub uninstall`. Your branches, worktrees and pull requests are as they were. Before you delete `~/.gittem` as well, read [what is in it](install.md#remove): it can hold the files of worktrees.
