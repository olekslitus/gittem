# Watches: be woken, don't poll

An agent that waits for CI asks GitHub again and again, and pays for each question. A watch turns that around: the hub waits, and wakes the agent when something happens.

## Try it

```sh
gm wait --pr 123 --until ci       # exits when CI has passed or failed
gm wait --pr 123 --until ready    # exits when it can merge, or needs you
```

Run it as a background command: the agent goes on when it exits. The exit code says how it went: `0` for good news, `2` for a failure, `124` for a timeout.

An agent can also park: `watch {"resume": true}` ends its turn, and the hub resumes its session when CI fails, changes are requested or a conflict appears.

## Where to find it

| | |
|---|---|
| GUI | **Work → Watches**, and the bell on each worktree and pull request |
| CLI | [`gm wait`](../reference/cli.md#gm-wait) |
| MCP | [`watch`](../reference/mcp.md#watch), [`wait_for`](../reference/mcp.md#wait_for) |
| API | [`/api/watches`](../reference/api.md#watches-wake-an-agent-when-something-happens-apiwatches) |

## What a watch can wait for

A watch names a target: a PR number, a branch or a worktree. With no target, it watches the whole project (for project-wide events such as `ci_failed` or `job_failed`). It also names the events it wants:

| Event | Fires when |
|---|---|
| `merged`, `closed`, `reopened` | the PR changes state |
| `ci_failed`, `ci_passed` | the last commit's checks or a workflow run finish |
| `approved`, `changes_requested` | a review decision changes |
| `conflict` | a new high-risk overlap or rebase conflict appears for that work |
| `base_moved` | the target branch moves. A watch on a worktree with a change of its own is told what a rebase would bring in: [does it matter?](#the-base-moved-does-it-matter) |
| `job_failed`, `job_succeeded` | a job finishes |
| `message` | a teammate or their agent writes to you, or to that branch ([Team](team.md#messages-people-and-agents-talk)) |
| `board` | a task is added to the team board, or a task you created or hold is claimed or updated |
| `diagnostics` | the hub's check after an edit finds more type or lint errors in a worktree than before ([diagnostics](checks.md#type-and-lint-errors-gm-diag-and-diagnostics)) |
| `ready`, `not_ready` | the pull request is [ready to merge](ci.md#ready-to-merge), or something needs its author first |

The default set is `merged, closed, ci_failed, ci_passed, approved, changes_requested, conflict, message`.

**Where events come from:** GitHub events are transitions between snapshots of the PR and its runs. The hub polls GitHub every 30 seconds for projects that have a watch. A watched PR that isn't open is looked up by number, so watching an already-merged PR fires at once. Conflict events come from the conflict report, job events from the job system.

**What you see:** the active watches (target, events, who is watching, expiry), the recent events, a **New watch** form, and a link to this section. The page doesn't repeat the ways to be woken; they are [below](#three-ways-to-be-woken). On Worktrees and Pull requests, the bell on each row watches it in one click.

## The base moved: does it matter?

When the default branch moves, the hub traces what it gained since each watched worktree branched off, and the worktree's own change, through the code index to the test files each reaches. A watch on that worktree (or its branch) gets one `base_moved` event that says which of these it is:

| Verdict | Title | What to do |
|---|---|---|
| Disjoint | `main moved (3 commits, 5 files): nothing it changed reaches your change or its tests` | Nothing yet. A verified result for the worktree's commit still holds after a rebase, and the event says so. |
| Tests | `… it reaches 2 of the 9 test files your change reaches` | After a rebase, run those test files again (they're named). Rebase early. |
| Same files | `… it changed 1 file you changed too` | Rebase now, while the difference is small. |
| Everything | `… it can affect every test` | It changed dependencies or test configuration: rebase and run the full suite. |

Watches on other targets, or on the whole project, get the move itself (`main moved to 1a2b3c4d`). The MCP tool `conflicts` and `GET /api/base-impact?cwd=` give the same answer on demand.

The base only moves here when someone fetches it, so the hub does: every 5 minutes it fetches the default branch, `develop`, `dev` and `staging` (or the branches `branches: keep_current:` names), and fast-forwards a local copy that is only behind and checked out nowhere. A branch that falls behind is told how far, and to rebase once it's 30 commits behind, is missing a commit 3 days old, or changed a file the base changed too: in the agent's context at the start of a session and when it gets worse, and on demand with [`gm base`](../reference/cli.md#gm-base) or the `base` tool.

## Changes a merge would drop

A branch deletes `src/parse.py`; meanwhile someone fixes a bug in it on `main`. The merge conflicts once, the deletion is kept, everything is green, and the fix is gone unless someone carries it to where that code went. gittem asks about it before and after that merge, naming the commit: in `gm base`, in the `conflicts` tool, before an agent stops, in the ready-to-merge answer and on the worktree's row. See [`gm base`](../reference/cli.md#gm-base).

## Three ways to be woken

1. **`gm wait` (a shell command that exits).** Run it as a background command; the agent resumes when it exits.

   ```sh
   gm wait --pr 123 --until merged,ci
   gm wait --pr 123 --until ready     # ready to merge as the repository defines it, or what needs you
   ```

   Exit codes: `0` on the event, `2` if it was a failure (CI failed, changes requested, a conflict, a job failed, not ready), `124` on `--timeout`. `--until` accepts the event names plus the shorthands `ci` (both CI events), `review` (both review events), `ready` ([ready to merge](../reference/cli.md#ready-to-merge): CI, the required reviews, threads answered) and `any`. It survives hub restarts, because the watch is stored on the hub, and what happened while the hub was down fires once it is back.

2. **MCP `wait_for` (a long-poll from the agent).** The call blocks until the event, for up to 590 seconds (default 540). On timeout it returns a watch id and a `since` value: call again with them to keep waiting without missing anything in between.

3. **A wake command (a job the hub runs).** Give the watch a `wake` shell command. When the watch fires, the hub runs it as a [job](in-flight.md#jobs). The event is passed in environment variables, never pasted into the command:

   | Variable | Value |
   |---|---|
   | `GITTEM_EVENT_KIND` | the event, e.g. `ci_failed` |
   | `GITTEM_PR` | the PR number, or empty |
   | `GITTEM_EVENT_SEQ` | the event's sequence number |
   | `GITTEM_EVENT_B64` | the whole event as base64-encoded JSON |

   For example, to resume a Claude Code session when CI fails:

   ```
   watch { "pr": 123, "events": ["ci_failed"], "wake": "claude -p \"CI on #$GITTEM_PR: $GITTEM_EVENT_KIND. Fix it.\" --resume <session>" }
   ```

   **Park** does this for the agent: `watch { "resume": true }` from the agent's worktree. The hub knows which Claude Code session works there from gittem's hooks, and fills in a wake command. That command resumes the session in its worktree, with a prompt naming the event kind and PR. The event's text stays in the environment. The events default to `ci_failed`, `changes_requested` and `conflict`. The agent can then stop waiting and start its next task in another worktree. The node that runs the wake job needs `claude` on its `PATH`. The resumed session runs headless (`claude -p`) with its usual permission settings, so anything they don't allow is refused rather than asked. Parking before the hooks have seen a session in that worktree is refused, and so are agents other than Claude Code; give `wake` for those.

   Wake jobs don't trigger watches themselves, so a wake job that fails can't start a loop.

Watches live in `~/.gittem/hub-watches.json`. They expire after `hours` (default 24, max 168), or after the first event with `once`.

**Measured:** a job failure woke `gm wait` in 0.21 s.

**Agent and CLI:** MCP `watch` and `wait_for`, CLI `gm wait`. API: `POST/GET /api/watches`, `GET /api/watch/events` ([reference](../reference/api.md#watches-wake-an-agent-when-something-happens-apiwatches)).

**Limits:** GitHub events can arrive up to about 30 seconds late, because they come from polling.
