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

One for every 24 cores, and at least one. Set it for your machine in [your own `gittem.toml`](../reference/config.md#your-settings):

```toml
[resources]
heavy_at_once = 2 # 0: nothing waits
```

Four of the same job, started together on a Linux machine:

| Job | Cores | At once | All four done | One is done after, on average | Memory |
|---|---|---|---|---|---|
| Nushell, `cargo build` | 8 | 4 | 448 s | 446 s | 12.5 GB |
| | 8 | **1** | **429 s** | **269 s** | **3.5 GB** |
| | 22 | 4 | **270 s** | 268 s | 11.0 GB |
| | 22 | 2 | 282 s | 214 s | 6.4 GB |
| | 22 | **1** | 313 s | **194 s** | **3.6 GB** |
| Excalidraw, `vitest run` | 8 | 4 | 397 s, all four **failed** | 396 s | 15.8 GB |
| | 8 | **1** | **333 s**, all passed | **208 s** | **4.1 GB** |
| | 22 | 4 | 226 s, all four **failed** | 226 s | 34.3 GB |
| | 22 | 2 | 229 s, all four **failed** | 169 s | 17.5 GB |
| | 22 | **1** | **212 s**, all passed | **131 s** | **9.0 GB** |
| Excalidraw, `tsc` | 8 | 4 | **17 s** | **17 s** | 5.4 GB |
| | 8 | 1 | 43 s | 28 s | 0.6 GB |

- **With 8 cores**, turns cost nothing: the last job is done sooner too, and the others much sooner.
- **With many cores**, a build leaves some idle near its end, so the last of four is done later. The others are still done sooner. If builds are all you run, try `heavy_at_once = 2`.
- **Test suites** have time limits, which overlapping runs break. An agent then looks for a bug that isn't there.
- **A job that keeps one or two cores busy**, such as `tsc`, gains nothing from a turn. Leave it out of `[heavy]`, unless memory is what runs out.

Each row is one run, on a machine that was also in light use.
