# Heavy work in turn

Four agents that each start a full build at the same moment slow each other down, and one may run out of memory. gittem has one queue per machine for such work. Every agent and person on the machine shares it, whatever project they work in.

| | |
|---|---|
| GUI | **Machines → Resources**, under **Heavy work** |
| CLI | [`gm run --heavy`](../reference/cli.md#heavy-work), [`gm resources turns`](../reference/cli.md#gm-resources) |
| MCP | [`run_job`](../reference/mcp.md#run_job) with `heavy`, [`resources`](../reference/mcp.md#resources) with `action: turns` |
| API | [`/api/turns`](../reference/api.md#resources-apiresources) |

## Run something in its turn

```
$ gm run --heavy cpu -- cargo build --release
gm: waiting for a turn: `pnpm build` in shop, for 40 s; about 2 min to go
gm: its turn, after 2 min
```

It starts when its turn comes, and ends with the command's exit code. Use `--heavy memory` for work that fills the memory, such as a large link step or a browser test suite: two of those never run at once, however many turns the machine has.

In a project with [secrets](secrets.md), the command gets them as with any `gm run`. `--no-secrets` leaves them out. A project without secrets needs nothing set up.

- **The order** is first come, first served.
- **How long** it will take is known once each command before it has run in a turn on this machine.
- **A job that crashes or is cancelled** gives up its turn at once. The queue is files that the jobs hold, so it works without a hub too.
- **Heavy work that heavy work starts** belongs to the same turn and doesn't wait.

An agent can start it in the background and do something else. Its own tool wakes it when the command ends.

## Commands that are always heavy

List them in the project's [`gittem.toml`](../reference/config.md#heavy), for everyone:

```toml
[heavy]
cpu = ["cargo build --release*", "pnpm build"]
memory = ["pnpm e2e*"]
```

- **An agent that runs one without a turn** is refused by its hook, with the command that waits for one.
- **`gm verify`** waits for a turn before a step that runs one. The step's time limit starts with its turn. Verifications the hub runs (`gm verify --record`) have [their own queue](checks.md) and don't wait here.

A command that isn't listed but ran with `--heavy` before, and usually takes 20 seconds or more, is recognized too. An agent that forgets `--heavy` is then refused only while all the turns are taken.

## How many at once

One for every 10 cores, and at least one. Set it for your machine in [your own `gittem.toml`](../reference/config.md#your-settings):

```toml
[resources]
heavy_at_once = 2 # 0: nothing waits
```

Four clean release builds of ripgrep, started together:

| Machine | At once | All four done | One is done after, on average |
|---|---|---|---|
| 8 cores | 4 | 43.0 s | 42.7 s |
| 8 cores | 2 | 42.1 s | 31.5 s |
| 8 cores | **1** | 43.1 s | **27.0 s** |
| 22 cores | 4 | 21.9 s | 21.1 s |
| 22 cores | **2** | 23.8 s | **17.9 s** |
| 22 cores | 1 | 32.8 s | 20.5 s |

In turn, the last build is done at about the same time as before, and the others much sooner. A build doesn't keep many cores busy to its end, so a large machine is faster with two.
