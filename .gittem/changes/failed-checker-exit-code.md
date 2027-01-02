---
type: changed
scope: checks
breaking: true
---
`gm diag` exits with 2 when it found no error but a type checker or linter failed, and `gm coverage` when a test run failed before it wrote a report. The last line names what wasn't checked. Both used to exit with 0, `gm diag` with "0 new problems" and `gm coverage` with 100% for a change it hadn't measured. Nothing changes when the tools ran. If a script stops now, run the named tool by itself to see why it fails, or accept exit code 2.
