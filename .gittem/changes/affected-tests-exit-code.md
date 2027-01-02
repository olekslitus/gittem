---
type: changed
scope: test
breaking: true
---
`gm test --affected` exits with 77 when nothing tested the change: changed code is in a language gittem doesn't select tests for (such as Java, Ruby or Swift) and no test ran. It used to exit with 0, as if the tests had passed. `--plan --json` and jobs have `selection.untested` for it, and the reason of a job that didn't start says so. To run that code's tests, give their command for its folder under `[test.commands]` in `gittem.toml`: gittem now runs it when code there changes. A script that runs `gm test --affected` on such a change and doesn't want to stop has to allow exit code 77.
