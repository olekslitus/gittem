---
type: changed
scope: test
breaking: true
---
`gm test --affected` exits with 77 when every test should run, as after a change to `requirements.txt` or a lockfile, and gittem found no command that runs them. It said "full suite", ran nothing and exited with 0. An affected-tests job without a command of its own says that nothing tested the change, instead of that no tests are affected. Give the command with `--cmd "pytest {tests}"`, or accept exit code 77 in the script.
