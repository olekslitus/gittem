---
type: fixed
scope: cli
---
Commands such as `gm up` and `gm test --affected` no longer print gittem's own log lines between their answers, and log lines in a file or a pipe have no color codes. `RUST_LOG=info` shows them again.
