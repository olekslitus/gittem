# Contributing to gittem

Thank you for helping. This page covers building gittem, how commits and pull requests are written, what CI checks, and how a release is cut. People and coding agents follow the same rules; agents also read [AGENTS.md](AGENTS.md).

## Build and test

You need Rust, Node.js 24 with pnpm, and git. `gm` embeds the web GUI, so build the GUI first:

```sh
(cd web && pnpm install && pnpm build)
cargo build                       # target/debug/gm and target/debug/gittem
cargo test                        # gm's tests make throwaway git repositories
cargo fmt                         # rustfmt.toml: 120 columns
cargo clippy --all-targets -- -D warnings
(cd web && pnpm lint && npx tsc -b)
gm check                          # the rules in gittem.toml, for your change
```

[Getting started](docs/guide/getting-started.md) shows how to run a hub against your clone.

### Compile dependencies once for all worktrees

Optional, for people with several checkouts of gittem. With [sccache](https://github.com/mozilla/sccache) installed (`brew install sccache`, or `cargo install sccache --locked`):

```sh
gm cache on sccache        # for what gittem runs, such as worktree setup
eval "$(gm cache env)"     # for this shell: in each checkout, or in a direnv .envrc
```

The dependencies are then compiled once, and gittem's own crate stays incremental. A worktree from `gm worktree new` starts with a copy of `target/`, which is faster still. [Build caches](docs/guide/build-caches.md) has the measurements. Nothing about it is checked in, so a checkout without sccache builds as before, and CI keeps its own cache.

### Every feature in the GUI

What agents and the CLI can see, a person can see in the GUI. `pnpm lint` runs `web/scripts/gui-coverage.ts`, which fails when a hub route under `/api` has no caller in `web/src` and isn't in its `AGENT_ONLY` list. That list is for routes only agents need (an agent's edit primitive, a long-poll the GUI gets from its event stream), each with the reason.

### Docs

[`docs/`](docs/README.md) is the source of [gittem.com/docs](https://gittem.com/docs/). [`docs/SUMMARY.md`](docs/SUMMARY.md) sets the sidebar's order; `scripts/site/build.py` turns the pages into the site, plus a Markdown copy of each page and `llms.txt` for agents. A change that adds a command, an MCP tool or a hub route documents it in the reference, and a new feature gets a page or a section of one. Check the docs, then build the site to look at it:

```sh
python3 scripts/site/build.py --check --gm target/debug/gm  # links, anchors, and every command, tool and route documented
python3 scripts/site/build.py /tmp/site && python3 -m http.server -d /tmp/site 8000
```

Links between pages are relative `.md` links, so they work on GitHub too. Pages outside the sidebar (`spec/`, `demo/`, `VISION.md`) link to GitHub from the site.

### Desktop app

[`desktop/`](desktop) is an Electron window around the GUI, with `gm` in it:

```sh
cd desktop && pnpm install
pnpm start                        # the app, with ../target/release/gm
pnpm test                         # its logic, without Electron
pnpm dist                         # an installer for this machine, in dist/
pnpm smoke --open dist/mac-arm64/gittem.app      # macOS: start it as Finder does, and check what it shows
pnpm smoke -- dist/linux-unpacked/gittem-desktop # the same on Linux
```

`pnpm smoke` uses a data folder, a repository and a port of its own, so it leaves your hub alone; it opens windows for about a minute. All icons come from `brand/icon.svg` and `brand/glyph.svg` (the menu bar): change those, run `pnpm icons` and commit the pictures it writes.

A macOS app built this way is signed by nobody, and its file name says `UNSIGNED`. It never uses a signing identity from your keychain. It runs on the Mac that built it; one that downloaded it warns, and may refuse to open it. Only the release workflow [signs it](#sign-the-macos-app).

### Other repositories

A feature that works on gittem's own repository may not work on others. [`bench/features/`](bench/features/README.md) runs the newer features on 17 pinned open-source repositories in 11 languages, without running their code. Add a check there with a new feature, and run it before calling the feature done:

```sh
cargo build --release -p gm
python3 bench/features/run.py --feature breaks          # one check, every repository
python3 bench/features/run.py --repo django             # every check, one repository
```

## Commits

Commit messages follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):

```
type(scope): what the commit does, in the imperative

Why, if it isn't obvious from the change. Wrap the body at about 72 characters.

BREAKING CHANGE: what callers have to change, when they do.
```

| Type | For | In a release |
|---|---|---|
| `feat` | something users can do that they couldn't before | minor |
| `fix` | a bug fix | patch |
| `perf` | the same behaviour, faster or smaller | patch |
| `refactor` | code changes that change no behaviour | none |
| `docs` | documentation only | none |
| `test` | tests only | none |
| `build` | the build, dependencies, packaging | none |
| `ci` | CI and release workflows | none |
| `chore` | anything else that users don't see | none |
| `style` | formatting only | none |
| `revert` | undoing an earlier commit | patch |

A `!` after the type or scope (`feat(cli)!: ...`), or a `BREAKING CHANGE:` footer, marks a change that breaks callers. Before 1.0 that bumps the minor version.

The scope is optional and names the area: `hub`, `node`, `context`, `mcp`, `cli`, `checks`, `changelog`, `worktrees`, `team`, `in-flight`, `code`, `services`, `agents`, `web`, `desktop`, `site`, `docs`, `bench`, `ci`. Keep the first line under 100 characters.

```
feat(context): tell agents when their branch is far behind its base
fix(hub): keep the token out of logs
docs: explain the release steps
ci: build release archives for Linux arm64
```

The `conventional-commits` rule in [gittem.toml](gittem.toml) enforces this. To check each message as you commit, turn on the repository's hooks once per clone:

```sh
git config core.hooksPath .githooks
```

The `commit-msg` hook runs `gm check --message-file`; it needs `gm` on your `PATH`. Agents can check a message first with the `check_changes` MCP tool's `message` argument.

Commits from before 0.1.0 don't follow the convention; CI only checks the commits of each change.

## Changelog entries

Users read [CHANGELOG.md](CHANGELOG.md); it is written per release from entries, not from commit messages. A change users would notice gets an entry in `.gittem/changes/`:

```sh
gm changelog add -t added --scope context "Agents hear when their branch is far behind its base, with the rebase command."
```

Types are those of Keep a Changelog: `added`, `changed`, `deprecated`, `removed`, `fixed`, `security`. Write what changed for the people who use gittem, not how. `gm changelog check` fails when a change moves the public surface without an entry. See the [changelog guide](docs/guide/changelog.md).

## Pull requests

- Give the pull request a Conventional Commits title: a squash merge makes it the commit message.
- Keep each commit one logical change, with its tests and docs.
- CI must pass.

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every pull request and every push to `main`:

| Job | What it runs |
|---|---|
| Web GUI | `pnpm lint`, Prettier, `pnpm build` (which type-checks with `tsc -b`) |
| gm (Linux, macOS) | `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` (Linux), `cargo test` |
| Desktop app | the tests in `desktop/test/` |
| gittem checks | `gm check` on the change (enforced rules and commit messages), the pull request title, the docs (`scripts/site/build.py --check`), `gm changelog check` |

[`.github/workflows/desktop.yml`](.github/workflows/desktop.yml) runs when a change touches `desktop/`. It builds `gm` and the [desktop app](#desktop-app)'s installers for each platform, then installs, starts and removes each one on its own system ([`desktop-try.yml`](.github/workflows/desktop-try.yml)). The installers and screenshots stay with the run for a week.

The Rust toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml), which rustup reads here and in CI, so everyone builds with the same compiler and a new clippy release can't fail CI by surprise. Raise it in its own commit.

## Releases

Versions follow [semantic versioning](https://semver.org); tags are `v<version>`. A release is cut from `main`:

1. `gm changelog pending` lists the entries waiting and the version they ask for. It also says when the commits since the last tag ask for more, such as a `feat!:` commit with no breaking entry.
2. `gm changelog release` moves the entries into `CHANGELOG.md` under the new version, sets that version in the files listed in [gittem.toml](gittem.toml) (gm's Cargo.toml and Cargo.lock, the desktop app, the Gemini extension), and prints the commands for the rest:
   ```sh
   git add CHANGELOG.md .gittem/changes crates/gm/Cargo.toml desktop/package.json plugins/gemini/gemini-extension.json Cargo.lock
   git commit -m "chore(release): v0.2.0"
   git tag -a v0.2.0 -m "v0.2.0"
   git push origin HEAD v0.2.0
   ```
3. The pushed tag starts [`.github/workflows/release.yml`](.github/workflows/release.yml). It checks that the tag matches gm's version and has a CHANGELOG.md section, that its commit is on `main`, and that CI passed there (it waits for a run that is still going). Then it builds `gm` and `gittem` for Linux and macOS (x86_64 and arm64), and the desktop app's installers with the same `gm`.
4. Approve the **macOS app** jobs: open the run, **Review deployments**, `release`. They [sign the app](#sign-the-macos-app).
5. Each installer is installed, started and removed on its own system. Then the workflow publishes a GitHub release with the archives, the installers, their SHA-256 sums and the version's section as notes. Without the signing secrets the release has no macOS app, and the run says so.

Each file is also attested: `gh attestation verify <file> --repo olekslitus/gittem` says which commit and workflow made it.

`scripts/install.sh` installs the latest release. A failed release can be built again from the Actions tab: Release, **Run workflow**, with the tag chosen under **Use workflow from**, so that the workflow fits the version. A version that is published isn't replaced, because people may have pinned its checksums: fix the problem in a new version. To replace its files all the same, tick **Replace**; the same checks apply, which are there since 0.2.0. A run that was interrupted while publishing leaves a draft release: delete it, then run the workflow again.

To try all of it without a release, run the workflow from the Actions tab on `main` with **Dry run** ticked and no tag. It builds, signs and tries everything, and publishes nothing; the files stay with the run.

### Sign the macOS app

macOS opens a downloaded app only when it is signed with an Apple Developer ID and notarized by Apple. The workflow does both with five secrets. They are in the `release` [environment](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments), not in the repository's own secrets, so only the **macOS app** jobs get them, only on `main` and version tags, and only after a person approved. Pull requests never do. A person with a paid Apple Developer account sets this up once. Apple must have nothing waiting for you: sign in at [developer.apple.com/account](https://developer.apple.com/account) and accept any new agreement, or notarizing fails.

1. **The environment.** In the repository's Settings → Environments, make `release`. Add yourself under **Required reviewers**. Under **Deployment branches and tags** choose **Selected branches and tags**, and add the branch `main` and the tag `v*`.
2. **The certificate.** In Keychain Access → My Certificates, find `Developer ID Application: <name> (<team>)`. Take the one of the team that publishes gittem: its name is shown to everyone who looks at the app's signature. If there is none, the team's account holder makes it in Xcode → Settings → Accounts → Manage Certificates. Open the triangle beside it to see that its private key is there, then right-click the certificate → Export, as `gittem.p12`, with a new long password.
3. **The notary key.** In [App Store Connect](https://appstoreconnect.apple.com/access/integrations/api) → Users and Access → Integrations → Team Keys, make a key with the role **Developer**. Download `AuthKey_<key id>.p8`, which is offered once, and note the key ID and the issuer ID above the list. Check them, which prints a list or "No submission history":
   ```sh
   xcrun notarytool history --key AuthKey_<key id>.p8 --key-id <key id> --issuer <issuer id>
   ```
4. **The secrets.** `gh` asks for the values that aren't files:
   ```sh
   base64 -i gittem.p12 | gh secret set MACOS_CERTIFICATE --env release
   gh secret set MACOS_CERTIFICATE_PASSWORD --env release
   gh secret set APPLE_API_KEY_P8 --env release < AuthKey_<key id>.p8
   gh secret set APPLE_API_KEY_ID --env release
   gh secret set APPLE_API_ISSUER --env release
   gh secret list --env release     # the five names
   ```
   Then delete `gittem.p12`, and keep the `.p8` and the password where you keep passwords. GitHub never shows a secret again, and nobody else needs to see them: type them into `gh` yourself, not into a chat or an agent.
5. **Check it.** Start a dry run as above and approve it under **Review deployments**. A missing or misspelled secret fails the **macOS app** jobs and is named there. `scripts/release/check-macos-app.sh` runs in it, and its log ends with `source=Notarized Developer ID`. Download `desktop-macos-arm64` from the run, open the DMG and start the app: macOS asks once whether to open something from the internet, and names no unknown developer.

The certificate is valid for five years, and apps signed with it before then keep opening. To stop trusting a leaked one, revoke it at [developer.apple.com](https://developer.apple.com/account/resources/certificates/list); revoke the key in App Store Connect.
