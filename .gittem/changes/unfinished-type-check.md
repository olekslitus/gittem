---
type: fixed
scope: checks
---
`check_changes` no longer says `ok: true` with 0 type and lint errors when a type checker or linter of the project crashed or isn't installed. `ok` is null then, and `types_not_checked` names the checker, its folder and the reason. An agent is also told at the end of its turn. An error another checker found still makes `ok` false, and a tool that gittem only suggests doesn't count.
