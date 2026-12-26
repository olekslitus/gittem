---
type: fixed
scope: worktree
---

The hub fills the build caches new worktrees start with every time it should. It could skip that when another build of the template had just finished, and new worktrees then compiled everything again.
