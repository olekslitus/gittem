---
type: fixed
scope: cli
---

`gm test`, `gm cache run` and `gm ext guard` now exit as a shell does when their command was killed: 137 when it was killed, as for lack of memory, not 1 as for an ordinary failure.
