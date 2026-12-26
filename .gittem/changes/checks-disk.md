---
type: changed
scope: checks
---
Type checks of Rust projects share the compiled dependencies between all worktrees of a repository, in `~/.gittem/build`, and that folder has a limit (8 GB, or a quarter of the free space). Nothing is compiled when the disk is nearly full, and the `target/gittem-check` folders of earlier versions are removed. `check_changes` takes `types: false` to check the rules without compiling.
