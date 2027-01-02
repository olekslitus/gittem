# gittem documentation

gittem lets you run many coding agents on one repository without collisions. It is a hub on your own machine: it indexes your code, watches every worktree and pull request, and tells each agent what it needs to know. You keep your agent, your GitHub and your CI.

**New here?** The [quick start](guide/getting-started.md) takes about five minutes. gittem is open source, and `gm down` takes it out again.

## What do you want to do?

| You want | Start with |
|---|---|
| Two agents at once that don't break each other's work | [Run agents in parallel](walkthroughs/parallel-agents.md) · [Conflicts](guide/conflicts.md) · [Worktrees](guide/worktrees.md) |
| Agents that find code without reading whole files | [Reading code](guide/code-intelligence.md) |
| Agents that know your team's rules and traps | [Context and hooks](guide/context.md) · [Notes](guide/notes.md) · [Checks](guide/checks.md) |
| To know why CI failed, without reading the log | [CI failed: is it your change?](walkthroughs/red-ci.md) · [CI](guide/ci.md) |
| Agents that wait without polling | [Watches](guide/watches.md) |
| Faster feedback before a push | [Tests a change affects](guide/tests.md) · [Verify](guide/verify.md) |
| Services and secrets for agents, without `.env` files | [Services and secrets](walkthroughs/services-and-secrets.md) |
| One list of what needs you | [Inbox](guide/inbox.md) |
| To bring in a project with agents already at work | [An existing project](guide/adopt.md) |
| To connect your team, or more machines | [Team](guide/team.md) · [Machines](guide/system.md) |
| To know whether it helps on your own code | [Does gittem help?](guide/stats.md) · [Benchmarks](https://gittem.com/benchmarks/) |
| To fix a problem with gittem | [When something goes wrong](guide/troubleshooting.md) |

To look something up: [commands](reference/cli.md), [MCP tools](reference/mcp.md), [HTTP API](reference/api.md), [settings](reference/config.md), [checks](reference/checks.md), [environment variables](reference/environment.md). For the words these docs use, see [concepts](guide/concepts.md).

## How it fits together

```diagram
  Claude Code, Codex, Gemini CLI, any MCP client        You, in a browser or the desktop app
        │  MCP (gm mcp) · CLI (gm …) · hooks                    │  web GUI
        ▼                                                       ▼
  ┌──────────────────────────────── gm hub ────────────────────────────────┐
  │ code index · context engine · work in flight · checks · CI · team      │
  └──────┬──────────────────────────┬──────────────────────────┬───────────┘
         │                          │                          │
   your repositories          GitHub (read, and          nodes: this machine, an
   and their worktrees        your token only)           always-on box, containers
```

Everything is one binary, `gm` (also installed as `gittem`):

| Part | Command | What it is |
|---|---|---|
| Hub | [`gm hub`](reference/cli.md#gm-hub) | A server on your machine (`127.0.0.1:7420` by default). It indexes projects, watches worktrees and GitHub, runs checks and jobs, and serves the GUI and the [HTTP API](reference/api.md). |
| MCP server | [`gm mcp`](reference/cli.md#gm-mcp) | What an agent talks to. It lists a few tools by default and reaches the rest through one `gittem` tool. See [MCP tools](reference/mcp.md). |
| CLI | [`gm …`](reference/cli.md) | The same tools for people, scripts, hooks and CI. Every MCP tool also runs as `gm tool NAME`. |
| Hooks | [`gm context install`](reference/cli.md#gm-context) | Hooks for Claude Code, Codex and Gemini CLI that tell an agent what matters at the moment it matters. |
| Nodes | [`gm node`](reference/cli.md#gm-node) | Machines that run jobs for the hub: your laptop, a desktop that's always on, cloud containers. |
| GUI | `http://127.0.0.1:7420` | Pages for work in flight, the codebase, health and machines. The macOS desktop app opens the same GUI. |

gittem needs no account and has no server of its own. You run the hub, and it keeps its index on your machine. Depending on what you use, gittem contacts:

- GitHub, with your own sign-in or a GitHub App you connect;
- your git remote: by default, the hub fetches the default branch and any of `main`, `master`, `develop`, `dev` and `staging` it knows about every 5 minutes. `GITTEM_FETCH=off` stops that, and [`[branches]`](reference/config.md#branches) changes it;
- deps.dev, OSV, npm and PyPI, with the names and versions of your dependencies, to look up versions, licenses and vulnerabilities. It leaves out packages it recognizes as private, but some private names can be among them, such as those in Go, NuGet and pinned Python requirements files. `GITTEM_OFFLINE=1` stops all of it;
- toolchain installers and your project's package registries, when `gm up` installs something you're missing; `--no-install` stops that;
- AWS, in a project that keeps its secrets there: when you sync them, and when `gm up` runs without `--no-install`;
- the services and databases that commands reach through gittem's [secrets proxies](guide/secrets.md);
- the hubs of teammates you pair with, which can get names, signatures and doc comments from your code: [what is shared](guide/team.md#security);
- machines you connect to run jobs: a job can get [a copy of the project](guide/system.md#where-jobs-run).

Commands, agents and [extensions](guide/extensions.md) that gittem starts make connections of their own. Your agent may send what gittem tells it, code included, to its model provider.

## For agents reading this

Every page here is Markdown at the same address with `.md` added: `https://gittem.com/docs/guide/worktrees.md`. [llms.txt](https://gittem.com/llms.txt) lists them all, and [llms-full.txt](https://gittem.com/docs/llms-full.txt) has every page in one file. To set gittem up in a repository, follow [setup.md](https://gittem.com/setup.md). Once connected, call `explore` with your task before you grep, and `check_changes` before you say you are done; [the workflow](guide/agents.md) has the rest.

## About these pages

They come from [`docs/`](https://github.com/olekslitus/gittem/tree/main/docs) in the repository, which also has the [feature list](FEATURES.md), the [vision](VISION.md) and the [specs](spec/09-roadmap.md). Found something wrong? [Open an issue](https://github.com/olekslitus/gittem/issues), or edit the page on GitHub.
