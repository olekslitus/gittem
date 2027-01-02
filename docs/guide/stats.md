# Does gittem help?

`gm stats` counts how agents' work went on your own projects, with gittem and without it. It says what got better, what got worse, and what can't be told. It is off until you turn it on.

## Turn it on

```sh
gm stats on
gm stats          # what was counted so far
```

```text
Counting is on, for every project of this hub. Numbers only, kept on this machine.
Reading the files your agents still have, up to 60 days back. See the result in a few minutes: gm stats
The hooks can stay silent for a share of agents picked by chance, the only fair way to see whether gittem helps: gm stats on --hold-back 10
```

This covers every project of the hub, now and later. `skip` in the [settings](../reference/config.md#stats) leaves some out. Only a person can turn it on or off, not an agent.

The first count starts right away with the files your agents still have, up to 60 days back, so there is something to see within minutes. After that the hub looks once an hour. It reads slowly on purpose, and an agent is counted once it was quiet for an hour.

## Where to find it

| | |
|---|---|
| CLI | [`gm stats`](../reference/cli.md#gm-stats) |
| GUI | **Agents → Agent context → Does it help** |
| MCP | [`stats`](../reference/mcp.md#tools-made-of-commands) |
| API | [`/api/stats`](../reference/api.md#stats-apistats) |
| Settings | [`[stats]`](../reference/config.md#stats) in your own `gittem.toml` |

## What is counted

One agent is one entry. A subagent counts by itself, because it starts without knowing what the others were told. Agents with under 20 tool calls are left out.

| Number | Why it matters |
|---|---|
| Failed tool calls and failed edits | Work to do again |
| Files read again unchanged | Tokens for what it had |
| Text searches | gittem should make most of them needless |
| GitHub asked again about CI | gittem should do the waiting |
| Merge conflicts, per 10 commits | gittem should warn before |
| Times you stopped the agent | It went the wrong way |
| Minutes and tokens, per commit | What the work took in all |

By week, it also shows what gittem cost: the tokens its hooks gave an agent, how long a hook took, how often its own tools failed, and how many [reports](feedback.md) complained or said that something helped. That is where you see whether a new version of gittem is better than the last.

## Read the result with care

**With gittem, or without it** compares agents that had gittem with agents that had none of it. They worked at other times, on other tasks and often with another model. A difference there is a hint, not a proof.

**Hooks on, or silent** is the fair comparison. You choose a share of agents for which the hooks stay silent:

```sh
gm stats on --hold-back 10
```

Chance picks them, so the two groups differ in nothing else. For those agents the hooks only write down that they would have said something. They still pass on messages from teammates, refuse edits to generated files, and warn about secrets in a change and about what is left running. The agents keep gittem's MCP tools, so this measures the hooks alone.

It has a price: a silent agent isn't told about a conflict or a failing test. Leave it at 0 when the work can't afford that.

gittem says "better" or "worse" only when chance would hardly make such a difference (99 times of 100), and nothing with fewer than 20 agents on a side. "No difference found" doesn't mean there is none: more agents may show it.

## What is kept

Numbers, the project, the model and the time, in `hub-stats.json` in the [data folder](../reference/config.md#in-gittems-data-folder), for a year. No prompt, path, command or file content is kept, and a session's id is replaced by a hash. Nothing leaves your machine. `gm stats off` stops the count; delete the file to forget it.

## Limits

- Only Claude Code's files are read so far. Agents of other makers aren't counted.
- A worktree that is gone is counted by the repository's name in its path.
- Commands are recognised by their text. A search or a commit inside a script isn't seen.
- "Per commit" counts commits, not their worth.
