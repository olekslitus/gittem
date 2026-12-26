# Verify: run what CI would run

Pushing to find out whether CI passes costs minutes each time. `gm verify` reads your GitHub Actions workflows and runs, on this machine, the steps your change would start, with only the tests it reaches.

## Try it

```sh
gm verify --plan          # what would run, and what is left out
gm verify                 # run it, before the push
gm verify --only check    # only lint and type checks
```

## Where to find it

| | |
|---|---|
| GUI | **Work → Worktrees**: an open row shows its verified result |
| CLI | [`gm verify`](../reference/cli.md#gm-verify), [`gm verified`](../reference/cli.md#gm-verified), [`gm ci verified`](../reference/cli.md#gm-ci-verified) |
| MCP | [`verify`](../reference/mcp.md#verify), `verified` |
| API | [`/api/verify`, `/api/verified`](../reference/api.md#verified-results-apiverify-apiverified) |

## How it picks what to run

`gm verify` reads the repository's GitHub Actions workflows and keeps the jobs a pull request with this change would start: workflows that run on pull requests or on pushes to any branch, whose path filters the change matches. Lint and type checks run as CI writes them. Test steps are narrowed to the tests the change reaches, as [`gm test`](tests.md) selects them. Then come the repository's own checks: the `kind = "command"` checks in `gittem.toml` whose `paths` the change touches, and its pre-commit hooks on the changed files when no workflow runs them. Everything left out is listed with its reason. A test step whose runner finds no test in the files it was given isn't verified: it's marked `?`, its files are named and the exit code is 1, unless another step has the same files. `--plan` shows the plan without running anything:

```text
$ gm verify --plan
gm verify: 2 changed files against origin/main (4445cafb0), the default branch of `origin`. CI would start 3 jobs in ci.yml. The repository's own checks: clippy. Tests the change reaches: 3 of 4 test files.

ci.yml · Web GUI
  check  (web) pnpm lint
  check  (web) pnpm format:check
  build  (web) pnpm build

ci.yml · gittem checks
  build  cargo build --locked --bin gm
  run    ./target/debug/gm check --base "$BASE"
  run    ./target/debug/gm changelog check --base "$BASE"

gittem.toml · clippy
  check  cargo clippy --all-targets -- -D warnings

Left out:
  sets up the runner (11): actions/checkout@3d3c42e5…; actions/setup-node@8fccf151…; pnpm install --frozen-lockfile; Rust (rust-toolchain.toml), and 3 more
  its condition is false here (2): Format; Clippy
  needs CI to fill in ${{ github.event.before }} (1): Base
  no Rust crate is affected (1): Test
  …
  workflow pages.yml: runs on pushes to main
  workflow release.yml: runs on tags
```

| Kind of step | What `gm verify` does |
|---|---|
| `check` | runs as written; `pre-commit/action` on the changed files only |
| `test` | narrowed to the affected tests for pytest, `go test`, `cargo test` and nextest, vitest and jest, tox and nox; skipped when it reaches none; whole when the change can affect every test |
| `build`, `run` | runs as written |
| `setup` | left out: the worktree is assumed ready. `--setup` runs the installs too |
| `ci` | left out: uploads, containers, CI's own variables |

Steps that reach outside the checkout (cloud CLIs, deploys and publishes, secret pulls, stopping processes, `git push`) are left out unless you pass `--allow-side-effects`. Steps that need GNU tools a Mac lacks are reported as an environment mismatch, not a failure. A matrix runs one version of each toolchain on this machine's OS. A failed step shows its failing tests and the lines that say why. `--only check,test` runs some kinds, `--job NAME` some jobs, `--all` runs test steps whole, `--fail-fast` stops at the first failure, `--logs DIR` keeps each step's output. It exits `1` when a step fails. Every rule is in [`gm verify`](../reference/cli.md#gm-verify).

The `verify` tool runs the same for an agent. With uncommitted changes it runs where the agent is and keeps no record. On a committed tree the hub runs it and keeps a signed result.

## Verified results: `--record` and `gm verified`

`gm verify --record` asks the hub to run the verification on the worktree's committed tree and keep the result, signed with the hub's key. The worktree must have no uncommitted changes, so the result belongs to one commit and tree. It builds on the newest passing result of `HEAD` or the 30 commits before it: a test step that passed there runs only the tests the diff since reaches, and one whose tests didn't change is carried over. The record holds every step that ran with its result and log, what was left out and why, the toolchain versions and the machine. An agent can start a verification, but nothing lets it write or edit a result.

`gm verified` shows the result for a commit (default `HEAD`), and whether its signature checks out:

```text
$ gm verified
5e1f0c3a9b27 verified: 6 steps passed in 2m36s on build-box (macos, aarch64).
Tree 5d0e2b7f91a4, compared with 4445cafb03f4 (3 changed files; tests: 3 of 4 test files). Started 2026-12-20T14:02:11Z.
Signed by hub 7c1e9a40 (this hub): the signature checks out.

ci.yml · Web GUI
  ok   check    14.2 s  pnpm lint
  ok   check     3.1 s  pnpm format:check
  ok   build    41.8 s  pnpm build
…
```

It exits `0` for a valid passing result, `1` for a failed or invalid one, and `2` when the commit has none. It says whose key signed it: this hub, a teammate's hub (by its pinned key, see [`gm team`](../reference/cli.md#gm-team)), or a key this hub doesn't know. A record edited after it was signed, or whose tree doesn't match the commit, is reported as not matching. The worktree row on **Worktrees** shows it under **Verified here**.

## Skip a CI job a trusted hub verified: `gm ci verified`

A pull request whose commit a trusted hub verified doesn't need CI to run the same steps again. To let CI skip them:

1. Trust the hub: `gm verified --key` prints the hub's public key as a line (`<key>  user@host`). Add it to `trusted_keys` under `[ci]` in `gittem.toml`. Review and merge it like any change.
2. Say where skips are allowed, in `gittem.toml` on the base branch: `verified_skips = ["main"]` lets pull requests into `main` skip, and `full_suite = ["release/*"]` never skips for those.
3. Publish the result with the push: `gm verify --record --publish` posts the commit status `gittem/verified` and pushes the signed record as `refs/gittem/verified/<commit>`.
4. In each job, with `gm` on the runner's `PATH`, ask before the steps:

```yaml
- uses: actions/checkout@v4
- id: gittem
  run: gm ci verified --job ${{ github.job }} --matrix '${{ toJSON(matrix) }}'
- run: pytest
  if: steps.gittem.outputs.verified != 'true'
```

`gm ci verified` needs no hub: it reads git and the GitHub Actions event, and fetches the base commit and the record itself. It sets the step outputs `verified` and `reason`, writes the reason to the job summary, and never fails the job:

```text
verified, skipping: verified on ana@build-box at 2026-12-20T14:02:11Z: 3 steps passed (3 of 4 test files)
not verified, running: CI runs a different tree than the one verified: the base moved since 5e1f0c3a9b27 was verified. Rebase or merge, verify again and push
```

A job is skipped only when the record is for the pull request's head and its signature checks out, the signing key is in `trusted_keys` in `gittem.toml` on the base commit (never on the change itself), CI checked out exactly the verified tree, `[ci]` in `gittem.toml` on the base allows it, and the record holds this job with these matrix values and every step passed. Pushes never skip, so the full suite still runs on the default branch. `GITTEM_VERIFIED=off` turns it off. [`gm ci escapes`](ci.md#what-the-prs-checks-missed-gm-ci-escapes) shows what that full suite caught and the pull requests' checks didn't.
