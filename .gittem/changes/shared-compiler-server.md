---
type: added
scope: checks
---
.NET checks of all worktrees share one compiler server, which makes them faster: 2.8 seconds instead of 6.6 when an edit recompiled six small projects, 1.9 instead of 2.4 with one. The hub counts it with the checkers' memory and stops it after 5 minutes without a check. `compiler_server = false` under `[hub]` in your own `gittem.toml` turns it off.
