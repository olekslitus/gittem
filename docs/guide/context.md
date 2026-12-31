# Context and hooks

An agent doesn't know that a file is generated, that a test is flaky, or that someone else is changing the same lines. With hooks, gittem tells it at the moment it matters: a few short lines, each with the reason it's there.

## Try it

```sh
gm context install claude                          # or codex, or gemini; then start a new session
gm context show edit --path src/orders.py          # what an agent would be told before this edit
gm context ledger                                  # what agents were told
```

Hooks answer in 10–20 ms around a file, and say nothing when there is nothing to say.

## Where to find it

| | |
|---|---|
| GUI | **Agents → Agent context**: **Told** (what each session was told), **Notes** (every note, its state, and a form to add one) |
| CLI | [`gm context`](../reference/cli.md#gm-context) (`install`, `show`, `ledger`), [`gm notes`](../reference/cli.md#gm-notes) |
| MCP | [`context`](../reference/mcp.md#context) for agents without hooks, [`notes`](../reference/mcp.md#notes), [`why`](../reference/mcp.md#why) |
| API | `POST /api/context`, `GET /api/context/ledger`, `GET` and `POST /api/notes`, `GET /api/why` ([routes](../reference/api.md#routes)) |

## How it works

The agent's hooks run `gm context hook` at each moment. It sends the hub the moment, the file, the prompt or the command, and the hub picks what to say from the code index, the notes, the enforced rules, git history and the work in flight. Selection is by rules and the dependency graph, not by a model. The answer goes back to the agent as extra context for that step; Claude Code shows it as the hook's "additional context".

With no hub, or a hub that doesn't answer in a few seconds, the hook prints nothing and exits 0, so the agent carries on as if there were no hook.

## Install the hooks

```sh
gm context install claude            # Claude Code
gm context install codex             # Codex
gm context install gemini            # Gemini CLI
gm context install claude --project  # this repository only, to commit for the team
gm context install claude --remove   # take gittem's hooks out again
```

| Agent | Your settings | With `--project` | Hook command |
|---|---|---|---|
| Claude Code | `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`) | `.claude/settings.json` | `gm context hook` |
| Codex | `~/.codex/hooks.json` (or `$CODEX_HOME/hooks.json`) | `.codex/hooks.json` | `gm context hook --agent codex` |
| Gemini CLI | `~/.gemini/settings.json` | `.gemini/settings.json` | `gm context hook --agent gemini` |

In your own settings the command is `gm`'s full path, so an agent started from a launcher with a short `PATH` still finds it; in a project file it's plain `gm` when `gm` is on your `PATH`, so it works on every teammate's machine. For Claude Code, `install` adds six hooks:

```json
{
  "hooks": {
    "SessionStart":     [{ "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 10 }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 10 }] }],
    "PreToolUse":  [{ "matcher": "Read|Edit|MultiEdit|Write|NotebookEdit|Grep|Bash", "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 5 }] }],
    "PostToolUse": [{ "matcher": "Edit|MultiEdit|Write|Bash", "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 5 }] }],
    "PostToolUseFailure": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 5 }] }],
    "Stop":             [{ "hooks": [{ "type": "command", "command": "/usr/local/bin/gm context hook", "timeout": 30 }] }]
  }
}
```

Running `install` again adds nothing twice and brings an older install up to date. `--remove` takes out only the hooks whose command is gittem's, and leaves your other settings alone. Codex runs new hooks once you trust them with `/hooks` in Codex. The hooks find the hub through `GITTEM_HUB` (default `http://127.0.0.1:7420`) and its token through `GITTEM_TOKEN` or `~/.gittem/hub.token`.

The Claude Code plugin brings the same hooks. Use the plugin or `gm context install`, not both, or each hook runs twice ([setup](agents.md#setup)).

## Moments

| Moment | Claude Code | Codex | Gemini CLI | Budget |
|---|---|---|---|---|
| `session_start` | `SessionStart` | `SessionStart` | `SessionStart` | 2,500 |
| `compacted` | `SessionStart` after a compaction | same | `PreCompress`, given with the next prompt or tool result | 1,500 |
| `prompt` | `UserPromptSubmit` | `UserPromptSubmit` | `BeforeAgent` | 3,000 |
| `read` | before `Read` | before a shell `cat`, `head`, `tail`, `nl`, `sed`, `bat` or `less` of one file | `read_file` | 2,000 |
| `search` | before `Grep`, or a shell `grep`, `rg`, `git grep`, `ag` or `ack` | before a shell search | `grep_search`, `search_file_content`, or a shell search | 1,500 |
| `edit` | before `Edit`, `MultiEdit`, `Write` or `NotebookEdit` | before `apply_patch`, for each file it changes (three at most) | `write_file`, `replace` | 2,500 |
| `edited` | after `Edit`, `MultiEdit` or `Write` | after `apply_patch` | after `write_file`, `replace` | 1,500 |
| `did` | after a shell command that may write (anything but a plain read such as `cat`, `grep`, `sed -n` or `git diff`) | same | same | 2,000 |
| `tests` | before a shell test command (`pytest`, `cargo test`, `go test`, `pnpm test`, `gm test` and the like) | same | same | 2,000 |
| `filing` | before `gh issue create` or `gh pr create` | same | same | 2,000 |
| `tested` | after a shell test command, with its output | same | same | 2,000 |
| `failed` | after a shell command that exits with an error (`PostToolUseFailure`) | after one, when its result has the exit code | after one | 2,000 |
| `stop` | `Stop` | `Stop` | `AfterAgent` | 3,000 |

Before a shell command that throws away uncommitted work (`git reset --hard`, `git clean`, `rm -r`) the hook also takes a snapshot of the checkout, and after it tells the agent what is gone and how to [get it back](worktrees.md#going-back). Only this part needs no hub.

Budgets are in characters. Agents edit through the shell too (`sed -i`, `perl -pi`, a script, a formatter): after such a command the hub looks at which of the checkout's files it changed, a commit made in the same command included. It counts them as the session's edits, as it does with an edit tool's. A command that works in another checkout (`cd ../shop-fix && …`, `git -C ../shop-fix …`) is answered for that one. gittem remembers every checkout a session edited: a stop checks each of them and a compaction says where each stands, with the checkout named. When a `cd` can't be followed (`cd "$(mktemp -d)"`), nothing is claimed about the folder. Gemini CLI can't be told anything before a tool runs, so what it would be told before a read, search or edit comes with that tool's result. A command that needs Docker gets one more check before it runs: when the engine isn't running, gittem starts it ([resources on demand](resources.md)).

What each moment can contain, in brief:

| Moment | What it can say |
|---|---|
| `session_start` | the project, branch and files changed against the base; how far behind the base it is; other agents' work on the same files; the branch's pull request and its CI; unread messages for the branch; that the repository's commit hooks don't run here, with the command that fixes it; who is on the issue the branch is for |
| `compacted` | [where the work stands](#after-a-compaction) |
| `prompt` | where the files and functions the prompt names are, and the notes on them; if the best match is exact and leads the rest, other files that match; who is on an issue it names |
| `read` | the notes on the file, inside it, on its folders and on code it uses; the architecture docs that name it; that it's generated; the repository's own agent rules for its path |
| `search` | for a search for a name the index defines: where it's defined, who uses it, the notes on it |
| `edit` | the notes on what's changing; who uses it; a revert that changed the same function; a flaky test in the file; the files that usually change with it; the enforced rules for the path. An edit to a generated file is refused |
| `edited`, `did` | notes whose code the edit changed; the tests that use what changed; other agents' work on the same file, and whether it's the same lines; names the edit removes that other work still uses; [contracts it breaks](checks.md#breaking-changes-to-contracts), with who uses them; [a credential it adds](checks.md#credentials-in-a-change); new type and lint errors, with the next step, once the checkers have run |
| `filing` | the issue or pull request that is [there already](in-flight.md#the-same-work-twice) |
| `tests`, `tested` | that [this machine is overloaded](tests.md#on-an-overloaded-machine), and tests known to be flaky; then whether each failure is the change's, fails on the base too, is flaky, or comes from this machine |
| `failed` | the one thing that helps with [a command that failed](#when-a-command-fails), when gittem knows it |
| `stop` | for a session that edited files: the base moved and changed the same lines (with the rebase command), new type and lint errors, code edited since the last test run that the base branch doesn't have yet, failing rules, a changelog entry, broken doc references, notes that need a look; for any session, what it left outside the repository |

Every item in full: [the agent's view](agents.md#context-without-asking) and the [`context` tool](../reference/mcp.md#context).

## When a command fails

After a shell command fails, the agent gets at most one line, the one thing gittem knows about it:

| The failure | What gittem says |
|---|---|
| A failure that went away before | what ran between that failure and the same command passing: ``The same failure went away 2 days ago after `make migrate`.`` |
| A port that's taken | which program holds it, its pid and folder, and whether to use it, stop it or take another port |
| A package script that isn't there | the folder whose `package.json` has it, or this one's scripts with a close name |
| No `Cargo.toml`, `package.json`, `pyproject.toml` or the like where the command ran | the folder that has it |
| A path that doesn't exist, written from the wrong folder | the path from where the command ran, or where the only file with that name is |
| A program that isn't found | how this repository runs it (`uv run pytest`, `pnpm exec vite`), or the install that's missing |
| A module or package that isn't found | the environment to run in, or the install that's missing |
| Nothing answers on a port | the service of `gittem.toml` or the compose file that has that port, and the command to start it |
| The wrong package manager | the one the lockfile is for |

```text
gittem context (each item says why it's here):
- The `build` script is in `web/package.json`: `cd web && pnpm run build`. [read from the repository's package.json files]
```

Any other failure gets nothing: the command's own output says more. The same line isn't given twice in a session, not even after a compaction. A test command whose tests ran and failed gets the [label of each failure](tests.md) instead.

To know what ended a failure, the hub keeps, per repository in `~/.gittem/cmdfail/`, a hash of the failure and the commands that ran before the same command passed: two at most, and only when no code was edited in between, as then the edit was the fix. Commands that look like they hold a secret are never kept, nor is what a command printed. It stays on your machine.

`gm context show failed --command 'npm run build' --output -` answers for any command, with what it printed on stdin.

## After a compaction

When a long session's context is summarized, details go missing, and what the summary says may be out of date. Right after it, the agent gets the task's state as gittem knows it:

```text
gittem: your context was summarized. Where the work stands now:
- Branch `prices`: 3 files changed against `origin/main`, 1 not committed. This session edited `src/books.py`, `tests/test_books.py`. [read from git just now]
- The last test run (`uv run pytest`) failed: `tests/test_books.py::test_price`; files were edited since. [run 4 min ago, and no run after it passed]
- Notes on this work:
  - `src/books.py` (rule, needs a look: its code changed): Prices are in cents. [in `.gittem/notes/`; each comes whole when you next read or edit its code]
```

It also names other commands that failed and haven't passed since, and repeats what the session was told about [failed commands](#when-a-command-fails), as that's said once. It leaves out what the agent keeps on its own: its instruction files, the plan and the conversation's summary. A session that changed nothing gets nothing. Everything else gittem told it before starts over, and comes again when the agent next reads or edits that code.

What each agent allows differs. Claude Code and Codex start the session again after a compaction (`SessionStart` with `source: compact`), and the hook answers there. Their `PreCompact` and `PostCompact` hooks can't add context. Gemini CLI has only `PreCompress`, which can't add any either: gittem asks the hub then, keeps the answer, and gives it with the next prompt or tool result.

## A session, moment by moment

A Claude Code session in a worktree fixes the trash bug from [code intelligence](code-intelligence.md#from-an-issue-to-its-callers). You type "trash_days = 7 in gittem.toml is ignored, removed worktrees still go after 3 days. Check purge_trash." Before the agent has done anything, it gets:

```text
gittem context (each item says why it's here):
- `purge_trash` function at crates/gm/src/worktree/remove.rs:232 `pub fn purge_trash(repo: &Repo, days: u64) -> usize`; used in 1 other file that imports it: `crates/gm/src/worktree/mod.rs` [the prompt names `purge_trash`]
- …
- A decision note on `crates/gm/src/worktree/remove.rs#purge_trash`: The hub's upkeep and `gm worktree rm` both purge the trash. Both read `trash_days` with the same default (3): change them together. [on `purge_trash`, which the prompt names; proposed by an agent, not reviewed yet]
- Files that match the prompt, best first: `crates/gm/src/worktree/mod.rs` (TrashEntry, Repo.root), `crates/gm/src/hub/lifecycle.rs` (status, spawn_auto_setup), … [the best match is exact (defines purge_trash) and leads the rest; the others rank by text and the dependency graph, not by a model, and may be off. The `explore` tool shows their code]
```

Before it edits `remove.rs`, the notes it already has aren't repeated:

```text
gittem context (each item says why it's here):
- `purge_trash` is used in 1 other file that imports it: `crates/gm/src/worktree/mod.rs` [you're editing `purge_trash`; `find_references` lists each use]
- 6 enforced rules cover `crates/gm/src/worktree/remove.rs`: `rust-not-coupled-to-web` (error): … [`gm check` enforces these in CI]
- Files that usually change with `crates/gm/src/worktree/remove.rs`: `crates/gm/src/worktree/create.rs` (3 of 3 commits) [from the last 177 commits; a change here often needs them too]
```

After the edit, the decision note no longer matches its code:

```text
gittem context (each item says why it's here):
- The decision note on `crates/gm/src/worktree/remove.rs#purge_trash` describes code that changed (its code changed): "The hub's upkeep and …" Check it still holds, then `gm notes verify purge-trash-the-hub-s-upkeep-and-gm-worktree-rm`; if it doesn't, change `.gittem/notes/purge-trash-the-hub-s-upkeep-and-gm-worktree-rm.md` [notes are kept true with the code they describe]
```

When the agent tries to stop without dealing with it, the hook holds it back once:

```text
gittem: before you stop, this change still has:
- The decision note on `crates/gm/src/worktree/remove.rs#purge_trash` describes code that changed (its code changed): … [notes are kept true with the code they describe]
```

## Budgets and repeats

- **Each moment has a budget** (the table above). Items are ranked, and what doesn't fit is named at the end: ``(Left out for space: …. The `context` tool returns them.)``
- **An item is given once per session**, unless its text changes. A note that's shown before a read isn't shown again before the edit.
- **Hints about named code** (a file, a function, files that match a prompt) are given once per session even if they change, and at most three from one prompt to the next.
- **A cleared or compacted session starts over**: the agent forgot what it was told, so it's told again, except about [failed commands](#when-a-command-fails). After a compaction it first gets [where the work stands](#after-a-compaction).
- **The end of a turn takes 4 seconds at most.** Everything the stop looks at shares that time, in all the checkouts the session edited, side by side. It waits up to 1.5 seconds for a type check that is due, and not at all for one that can't be done by then. What isn't finished is said once ("The type check of your last edits isn't finished"), and its errors come with the session's next step.
- **Stopping is held once.** When the agent goes on because of the hook, the next stop isn't held again; it's held later only if the list changed. A session that only read isn't held.
- **A prompt nobody typed** (a background task's notification) gets nothing.

`[context]` in [`gittem.toml`](../reference/cli.md#project-settings) tunes it for the repository:

```toml
# gittem.toml
[context]
hints = "default" # exact: only names written as code and defined once; off: no hints
messages = "team" # teammates' messages agents are told about: team, all or off
agent_rules = true # point agents at the repository's rule files for a path
similar = true # who is on an issue already, and issues like the one being filed
```

## What agents were told

Every answer to a session, and every answer with something in it, goes to a ledger: the moment, each item's key and size, what was left out, what was already given, and how long the hub took. For a stop it also has how long each step took and which weren't finished, shown on a line of its own: `checkers 1502 ms, rules 310 ms, …; not finished: checkers`.

```text
$ gm context ledger --session 288a09e3-…
288a09e3  shop               session_start  280 ms  720 ch  where (644 ch)
288a09e3  shop               prompt         346 ms  1241 ch  sym:crates/gm/src/worktree/remove.rs#purge_trash (187 ch), note:purge-trash-deletion-runs-in-the-background-a-pu (188 ch), note:purge-trash-the-hub-s-upkeep-and-gm-worktree-rm (198 ch), explore:d63484a9f0e02cbb (246 ch)
288a09e3  shop               read            69 ms  792 ch  note:admin-of-a-linked-worktree-s-git-is-a-file-that (171 ch), note:had-commits-a-branch-made-and-never-committed-to (188 ch), note:worktree-folder-rule (174 ch)  (+2 already given)
288a09e3  shop               edit            23 ms  774 ch  users:crates/gm/src/worktree/remove.rs#purge_trash (86 ch), rules:crates/gm/src/worktree/remove.rs (352 ch), cochange:crates/gm/src/worktree/remove.rs (118 ch)  (+3 already given)
288a09e3  shop               edited         260 ms  830 ch  note-state:purge-trash-deletion-runs-in-the-background-a-pu:Orphaned (242 ch), note-state:purge-trash-the-hub-s-upkeep-and-gm-worktree-rm:Changed (432 ch)
288a09e3  shop               stop           209 ms  1093 ch  BLOCKED stop-note-state:admin-of-a-linked-worktree-s-git-is-a-file-that:Orphaned (205 ch), …
```

The second column is the end of the folder the agent asked from, with a `+` for a subagent: subagents have their session's id, so the folder tells them apart. `--in <folder>` shows only what was asked there. `--json` adds each item's reason, the agent and the checkout. Each subagent is told things on its own: what one was given isn't held back from the next. In the GUI, **Agents → Agent context → Told** lists the same answers with each item's reason, the tokens they came to, and the stops held and edits refused; click a session to see only its answers. The hub keeps the last 2,000 answers in memory and appends every one to `~/.gittem/context-ledger.jsonl`, which moves to `context-ledger.1.jsonl` at 20 MB.

An agent that gets something irrelevant or wrong can [say so](feedback.md): that session doesn't get it again, and you see which kinds of item earn their tokens.

## What an agent would be told

`gm context show` asks for a moment without a session, so it shows everything, even what a session would already have been given:

```text
$ gm context show edit --path crates/gm/src/worktree/cli.rs
gittem context (each item says why it's here):
- A question note on `crates/gm/src/worktree/cli.rs#empty_trash`: Should emptying the trash wait for the background deletions to finish? [on `empty_trash`, in this file; proposed by an agent, not reviewed yet]
- A rule note on `crates/gm/src/worktree/`: Worktree code runs from `gm worktree` and inside the hub alike: report progress through the `log` callback it is given, never print. [on `crates/gm/src/worktree/`, which holds this file]
- `crates/gm/src/worktree/cli.rs` is imported directly by 46 files: `crates/gm/src/notes.rs`, `crates/gm/src/up.rs`, … and 41 more [you're editing this file]
- 6 enforced rules cover `crates/gm/src/worktree/cli.rs`: … [`gm check` enforces these in CI]
(3 ms)
```

Use it to check what a new note or rule adds before an agent meets it. It takes `session-start`, `prompt` (with `--prompt TEXT`, or `-` for stdin), `read`, `edit`, `edited` and `failed` (with `--command` and `--output`). What's left before stopping depends on what a session edited, so `show stop` has nothing to say; the ledger shows the stops sessions were held at.

## Agents without hooks

An agent whose client has no hooks can ask for the same answer with the [`context`](../reference/mcp.md#context) tool, at the moments it chooses: `moment` and, as the moment needs, `path`, `prompt`, `pattern` or `command`. The tool always answers in full, like `gm context show`:

```text
$ gm tool context moment=read path=crates/gm/src/worktree/cli.rs
gittem context (each item says why it's here):
- A question note on `crates/gm/src/worktree/cli.rs#empty_trash`: Should emptying the trash wait for the background deletions to finish? [on `empty_trash`, in this file; proposed by an agent, not reviewed yet]
- A rule note on `crates/gm/src/worktree/`: … [on `crates/gm/src/worktree/`, which holds this file]
```

Your own tools can call `POST /api/context` with a `session` to get the once-per-session behaviour the hooks have.

## Notes

A note is a short fact about the code, kept in the repository and told to agents when they reach that code. Notes have [their own page](notes.md).

## Why code is like it is

`why` gathers the notes, commits, pull requests and reviews behind a piece of code. It is [with the notes](notes.md#why-code-is-like-it-is).

## Limits

- Context is chosen by rules and the code graph. A hint about files that match a prompt can be off, and says so.
- The Codex and Gemini CLI hooks are tested against the payloads their documentation describes; Claude Code's are the ones used in gittem's benchmarks. Codex counts a shell `cat`, `head`, `tail`, `nl`, `sed`, `bat` or `less` of one file as a read; other ways of reading a file get nothing.
- What a hook can say depends on the hub's index: code the index leaves out has no symbols to hint at ([code intelligence](code-intelligence.md#how-the-index-works)).
- A slow hub costs the agent nothing but the context: the hook gives up and says nothing.
- Notes are files in the checkout. A note written in one worktree reaches agents in other checkouts once it's merged into theirs.
- The GUI can add notes but not accept a proposed one; run `gm notes verify` or edit the file.

## See also

- [The agent's view](agents.md): the whole workflow, with every item each moment can carry.
- [Code intelligence](code-intelligence.md): the tools agents use to find and read code.
- [Health](health.md): the other tabs of the Agent context page.
