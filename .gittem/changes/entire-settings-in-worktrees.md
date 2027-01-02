---
type: fixed
scope: worktrees
---
If you record agents' sessions with Entire, your choice not to publish them, or to keep them in another repository, holds in the worktrees gittem makes and sets up. Entire keeps it in `.entire/settings.local.json`, which git doesn't track, and a new worktree came without it: a push from there followed the committed settings and could send sessions to the code's own remote. The worktree gets the settings that hold publishing back, before any hook runs there. It doesn't get the whole file, which can hold tokens, unless the project's own `copy` list names it. A worktree you made before gets them with `gm worktree setup`.
