# Quick start

In about five minutes, your coding agent knows your code and the work around it. You need Linux or macOS, and a git repository.

## The short way: let your agent do it

Paste this into your coding agent, started in your repository:

```prompt
Set up gittem in this repository. Read https://gittem.com/setup.md and follow its steps: install the gm command, start the hub, add this repository, and connect yourself over MCP and hooks. Then try its tools on this repository and on the other projects I name, and tell me what they add and how they compare with what I use now. Ask me before installing anything, and when you're done, tell me what you set up and how to undo it.
```

It asks before it installs anything, and ends by telling you how to undo it. These are [the steps it follows](../../site/setup.md). To do it by hand, read on.

## 1. Install

```sh
curl -fsSL https://raw.githubusercontent.com/olekslitus/gittem/main/scripts/install.sh | sh
```

This puts `gm` in `~/.local/bin`. [Other ways to install](install.md).

## 2. Add your repository

```sh
cd your-repository
gm up
```

```text
✓ started a hub at http://127.0.0.1:7420 (log: ~/.gittem/hub.log)
✓ project shop (settings written to gittem.toml): added to http://127.0.0.1:7420
✓ toolchain recorded in gittem.toml ([tools]), so teammates and agents use the same ones
…
✓ agents: gittem's MCP tools added to .mcp.json (Claude Code and others read it)
```

`gm up` starts gittem's server, the hub, in the background. It also installs what your project declares and lacks, with the project's own tools; `gm up --no-install` leaves that out. Commit the two files it writes, `gittem.toml` and `.mcp.json`, and your teammates get the same setup.

## 3. Connect your agent

The hooks tell your agent what matters while it works. The tools let it ask.

| Agent | Hooks | Tools |
|---|---|---|
| Claude Code | `gm context install claude` | in `.mcp.json` already; approve `gittem` in `/mcp` if asked |
| Codex | `gm context install codex`, then trust them in `/hooks` | `codex mcp add gittem -- gm mcp` |
| Gemini CLI | `gm context install gemini` | `gemini mcp add gittem gm mcp` |
| Cursor, now Grok Build | none yet | editor and Agents Window: in `.cursor/mcp.json`, see below. Terminal UI: in `.mcp.json` already |
| Any other | none | run `gm mcp` as an MCP server over stdio |

For Cursor's editor and Agents Window, put this in `.cursor/mcp.json` in the repository. If the file is there already, add only the `gittem` entry:

```json
{
  "mcpServers": {
    "gittem": { "command": "gm", "args": ["mcp"] }
  }
}
```

This follows [its documentation](https://docs.grok.com/build/agents-window/mcp); we haven't tried it there yet.

Then **start a new session** of your agent, inside the repository. Sessions that already run don't pick this up.

Claude Code can also get both as [a plugin](agents.md#setup). Use the plugin or the commands above, not both, or each hook runs twice.

## 4. See it work

Ask your agent something about your code, such as "where do we retry failed payments?". It should call `explore` instead of grepping. You can ask the same from a shell:

```sh
gm explore "where do we retry failed payments"
```

Then see what your agents are told. Pick a file many others use:

```sh
gm context show edit --path src/orders.py
```

The part people notice most comes when a second agent works in another worktree. Once both change the same lines, [each is told](conflicts.md) before either merges. [Run agents in parallel](../walkthroughs/parallel-agents.md) shows it step by step.

## 5. Open the GUI

Go to http://127.0.0.1:7420. The first visit asks for the token, which is in `~/.gittem/hub.token`. Start with **Conflicts** and **Worktrees** under **Work**. ⌘K searches everything.

Pull requests and CI show up when the hub can read GitHub: sign in once with `gh auth login`.

## If you don't want it

```sh
gm down
```

It takes gittem out of the repository and your agent's settings, and lists what is left with the command that removes each. [More about removing it](install.md#remove).

## Next

- [Run agents in parallel](../walkthroughs/parallel-agents.md): two agents, no collisions.
- [Fix a bug, issue to merge](../walkthroughs/fix-a-bug.md): one whole task.
- [An existing project](adopt.md): agents already at work, more machines, your team.
- [When something goes wrong](troubleshooting.md).
