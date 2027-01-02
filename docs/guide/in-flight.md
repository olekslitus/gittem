# Work in flight

What is being changed right now, by whom, and is any of it about to go wrong? The hub watches every worktree, pull request and job, and shows them in one place.

![The Conflicts page: two agents, Codex and Claude Code, changed the same line of one file](../images/conflicts-light.webp)

## Try it

Open **Work** in the GUI's sidebar, or ask from a shell:

```sh
gm worktree list              # every checkout, and its branch
gm similar "slow checkout"    # is someone on this already?
gm effects                    # what agents started and left behind
```

| Page | URL | Question it answers |
|---|---|---|
| [Worktrees](#worktrees) | `/worktrees` | What is every checkout of this repo doing? |
| [Pull requests](#pull-requests) | `/pulls` | What is open on GitHub, and is CI green? |
| [Conflicts](conflicts.md) | `/conflicts` | Which pieces of work will collide when they merge? |
| [Watches](watches.md) | `/watches` | Tell me (or my agent) when something happens. |
| [Jobs](#jobs) | `/jobs` | Run a command on the best machine and see its output. |
| [Left behind](#left-behind) | `/effects` | What did agents start, publish or hold that's still there? |
| [CI wait](#ci-wait) | `/ci-wait` | Where does the time go between push and merge, and which tests are flaky? |

The hub keeps all of this current on its own. It watches every project and its git worktrees for file changes (FSEvents / inotify), and reindexes once writes go quiet. Git always runs read-only (`GIT_OPTIONAL_LOCKS=0`, fsmonitor off), so watching someone's checkout never touches it.

A worktree nobody writes to costs nothing: git is asked about a checkout only after something in it changed, and only about the changed files. Files git ignores don't count. While nobody uses the hub (no page open, no agent or command asked for 10 minutes, no watch), it doesn't recompute conflicts and looks up pull requests every 5 minutes. The next look brings both up to date first.

## Worktrees

**Question:** what is every checkout of this repo doing right now?

**What you see:** one row per git worktree of the project, with:
- branch and the subject of its HEAD commit;
- ahead / behind the default branch;
- uncommitted changes (the first 50 files);
- last write, from the file watcher, and **active** if it was written to in the last 2 minutes;
- the agent that made it, from its location (Claude Code, Codex, Conductor, Cursor, Orca, pico, and others);
- its pull request (open, draft, merged or closed), looked up by branch name;
- for worktrees gittem made or set up: who asked for it, how long it took, and its local services' port offset.

Filters: **All**, **Active now**, **Uncommitted changes**, **PR merged**, plus a text filter (`/worktrees?q=<text>` opens it prefilled).

Each row also shows:
- a **conflict badge** ("2 conflicts" or "rebase") when the worktree will collide with other work or with its target. It opens Conflicts narrowed to that worktree;
- the **PR chip**, which opens that PR on Pull requests;
- a **bell**: click to watch the worktree (merged, closed, CI, reviews, new conflicts), click again to stop.

**New worktree**, **Remove** (in an open row), the **Template** line and the **Removed** list (with **Restore**) make and clean up worktrees from this page. How they work: [worktrees guide](worktrees.md). An open row also has **Run setup again** (env files, installs and the other setup steps) and **Stop its services** (what gittem started there).

An open row shows what's known about its change, the same answers agents get:
- whether [the base moving](watches.md#the-base-moved-does-it-matter) matters to it;
- the type and lint errors the change introduced, with **check now**;
- its last failing test run, each failure [labelled](../reference/cli.md#gm-failures) as this change's, the base's, flaky or this machine's;
- whether it has the [changelog entry](changelog.md#the-check) it needs;
- its [verified result](../reference/api.md#verified-results-apiverify-apiverified);
- on the main checkout, what the change reaches: the files it touches and reaches, the tests to run and why each one runs.

**How to act:** "PR merged" lists worktrees whose work has landed. Open one and click **Remove**: uncommitted changes go to the trash with it, so nothing is lost. `gm worktree clean` removes every landed worktree that has nothing uncommitted.

**Agent and CLI:** the `worktrees` MCP tool and [`gm worktree`](../reference/cli.md#gm-worktree) make and remove worktrees. The `conflicts` MCP tool includes worktrees as pieces of work. API: `GET /api/worktrees` ([reference](../reference/api.md#worktrees-apiworktrees)) and the [lifecycle routes](../reference/api.md#worktree-lifecycle).

**Limits:** the PR is matched by branch name, so a worktree whose branch name differs from the PR's head branch shows no PR.

## Pull requests

**Question:** what is open on GitHub, what just merged, and why is CI red?

**What you see:** a mirror of the project's GitHub repository (from its `origin` remote):
- open pull requests, with checks state, review decision and branch;
- recently merged or closed pull requests;
- open issues;
- project boards, with open items per status column.

Each open PR row also has a **conflict badge** when it will collide with other work, a **bell** to watch it, and, when checks fail, a link from the checks icon to that branch's CI runs on [Jobs](#jobs). **Ready?** says whether it's ready to merge by the repository's rules, and what's left: what needs the author, what's still running, unresolved review threads. **Why failed?** (when checks fail) shows the failed jobs, the failing tests and the log lines around them, as agents get them from `ci_failure`. `/pulls?q=<text>` opens the list filtered, and `&state=recent` opens the merged-or-closed list.

The old URL `/forge` redirects here.

**How it reads GitHub:** with `GITHUB_TOKEN`, `GH_TOKEN`, or the `gh` CLI's sign-in. The page says which one it used, never the token. Data is cached for 60 seconds and refreshed in the background. If GitHub can't be read, the page shows the error and keeps the last good data. Project boards need the `read:project` scope: `gh auth refresh -s read:project`. Everything else works without it.

**Similar**, on an issue or a pull request, and **Already filed?** beside the issue filter, look for [the same work done twice](#the-same-work-twice).

**Agent and CLI:** MCP `github {kind?: pulls|runs|issues|boards, q?}`. API: `GET /api/forge` ([reference](../reference/api.md#github-apiforge)).

**Limits:** GitHub only. A clone of a local checkout follows that checkout's `origin`.

### The same work twice

**Question:** has someone filed this already, or started on it?

Two agents given the same issue both fix it, and a bug gets filed for the third time. With [gittem's hooks](context.md) installed, an agent hears of it without asking:

- **When it starts on an issue** (the prompt or the branch names one): who is on it. An open pull request that closes it, another agent's session of the last two hours, another worktree with a branch for it, a teammate's branch, a claimed board task, the person it's assigned to.
- **Before `gh issue create`**: the issue or pull request that says the same, when there's a near match.
- **Before `gh pr create`**: another open pull request for the same issue, or one that was merged for it since the branch began.

It tells, and never refuses. The agent or you decide whether it's the same.

```
$ gm similar --number 412
#412  Login fails after a day (open)
  on it: pull request #431 "fix: renew the session" by ann (open)

#398 Session renewal throws TokenExpired
    closed issue, https://github.com/acme/app/issues/398
    shares: TokenExpired, renewSession
```

**How it compares:** by the words two texts share, the rare ones counting most and the title more than the description. A duplicate or a pull request leads to the issue it's for. No model reads anything, and nothing leaves your machine but the reads from GitHub. So it finds an issue that names the same function or error, and misses one that says the same in other words.

**What it covers:** the latest 3,000 open issues and 500 open pull requests, and those closed in the last 90 days (1,000 issues and 500 pull requests). They are read once, then only what changed, and kept in `~/.gittem/cache/similar/`, readable only by you.

**Measured** on nine public repositories, 25 December 2026, with 120 issues of the last four months that people closed as duplicates, each asked about as if it were about to be filed:

| | |
|---|---|
| The original is among the first three | 50 of 120 (42%) |
| Of the 88 whose original gittem had read | 57% |
| On the four repositories the ranking wasn't tuned on | 19 of 69; of the 41 read, 46% |
| The original is named to the agent unasked | 8 of 120 |
| It speaks on an issue nobody marked as a duplicate | 19 of 360 (5%); some of those are the same work all the same |
| Time for an answer | 6 ms, after a first read of 4 to 20 seconds |

So search before you file: silence doesn't mean that there is none. On a repository with far more than 3,000 open issues, older ones aren't found (VS Code has 17,000, and 16 of 40 originals had been read). [How it's measured](https://github.com/olekslitus/gittem/tree/main/bench/features).

A branch is for an issue when its name says so: `412-fix-login`, `ann/412-fix-login`, `fix/issue-412`, `gh-412`.

**Agent and CLI:** [`gm similar`](../reference/cli.md#gm-similar), MCP [`similar`](../reference/mcp.md#similar), `POST /api/similar`. `similar = false` under [`[context]`](../reference/config.md) turns the hints off.

## Conflicts

Which pieces of in-flight work will collide when they merge, and which need a rebase now. It has [its own page](conflicts.md).

## Watches

A watch tells you, or wakes an agent, when CI fails, a review lands or a conflict appears. It has [its own page](watches.md).

## Jobs

**Question:** what ran, did it pass, and can I run this command on the best machine?

**What you see:** one history, newest first, of two kinds of job:
- **On your machines:** commands run by gittem, with status, node and why that node was picked. Selecting one streams its log.
- **GitHub Actions:** the project's CI runs, mirrored from GitHub. Selecting one shows its status, duration, trigger, branch and commit, the same workflow's recent runs, and the latest run of every workflow. Full logs open on GitHub.

Filter the history with **All**, **Your machines** or **GitHub Actions**, or by text. `/jobs?source=ci&q=<branch>` opens one branch's CI runs; a PR's failing-checks icon links there. The header shows the CI pass rate over the latest runs. CI runs were on Pull requests before; `/pulls?tab=runs` redirects here.

Jobs run in the project selected in the top bar.

**How to act:** type a command and pick a node, or leave **Auto (placement policy)**. Cancel a running job from its row.

- **Placement.** Auto picks an always-on machine you own (desktop or server) first, then a cloud node, and a laptop last. Among equals, it prefers a node that has a checkout of the project, then the one with fewer running jobs and lower CPU. It skips nodes that don't have the command's tool (`cargo`, `pnpm`, `uv`, `python3`, `go`, `docker`, `git`, ...). Each job records the reason, for example "auto: mac-mini is always-on machine you own (preferred), idle, has `cargo`".
- **Where it runs.** In the node's `--workdir` if that is the project's checkout. Otherwise the node syncs a snapshot of the project from the hub (only changed files move). `git` commands need a real checkout.
- **Affected tests.** A job with `affected` runs only the tests the current change affects (see [`gm test`](../reference/cli.md#gm-test)). If nothing is affected, or the changed code is in a language gittem doesn't select tests for, no job is created and the GUI says which.
- **Wake jobs.** Jobs started by a [watch](watches.md) are tagged "wake · <event>". Their command starts with `export GITTEM_EVENT_KIND=...`.
- **Secrets.** When the project has a [secrets policy](secrets.md), pick a stage and the command runs with its secrets (`gm run --stage`). Jobs an agent asked for show **by <agent>** and run under agent rules: see [jobs and local services](secrets.md#jobs-and-local-services).
- **Stopping.** Cancelling a job stops everything it started. When a job ends, anything it left running in the background is stopped too. Long-running processes belong in [local services](local-services.md).

**Agent and CLI:** MCP `run_job {command, node?, affected?, base?, stage?}` waits up to 10 minutes and returns the job with the last 200 lines of output. MCP `github {kind: "runs", q?}` lists CI runs. CLI `gm test` runs affected tests locally. API: `POST /api/jobs`, `GET /api/jobs/:id?wait=` ([reference](../reference/api.md#routes)).

**Limits:** a job is a shell command; there is no pipeline definition yet. Nodes are described in [system.md](system.md#nodes).

## Left behind

**Question:** what did agents start, publish or hold that's still there?

**What you see:** every lasting effect of an agent's commands, newest first: servers and containers still running, ports held, packages installed, branches pushed, pull requests opened, messages sent, and the hub's watches and jobs agents started. Each shows who did it, in which session and folder, and the command that undoes it; leftovers (still running or holding something) are marked and counted at the top. **Mark done**, **Remove watch** or **Cancel job** closes one, and gittem closes a container, worktree, branch or database it finds gone. **Open** and **With what was undone** switch between what's still open and everything. The CLI shows the same with [`gm effects`](../reference/cli.md#gm-effects), and an agent is told at its stop what it left running.

## CI wait

**Question:** where does the time go between push and merge, and which tests are flaky?

**What you see:** for pull requests merged in the last 7 to 90 days, the wait from push to merge split into CI running, CI queued and waiting for review, with the longest waits, the authors and workflows, what the slowest runs waited on, and uneven shards. Below: where the slowest runs' time went by job, failures on the default branch that the merged PRs' checks missed, and the **flaky tests**: tests that failed and then passed on a re-run of the same commit, how often, in which jobs, with the last failed run, and the tests quarantined on the default branch.
