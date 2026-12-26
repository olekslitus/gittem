---
type: fixed
scope: checks
---

A type check that is stopped, or a `gm verify` step that takes too long, now ends with everything it started. A program that was just being started could be missed: it kept running, and the check waited for it.
