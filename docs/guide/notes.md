# Notes: what the code doesn't say

Two settings must change together. A strange line works around a bug in a library. A note keeps such a fact next to the code, in the repository, and gittem tells it to an agent when it reaches that code.

## Try it

```sh
gm notes add src/orders.py#cancel -m "Refunds are sent by the nightly job, not here."
gm notes list src/orders.py    # the notes on a file
gm notes check                 # do they still fit the code?
```

An agent about to edit `cancel` is told the note. When the function changes, gittem asks whether the note still holds.

## Where to find it

| | |
|---|---|
| GUI | **Agents → Agent context → Notes** |
| CLI | [`gm notes`](../reference/cli.md#gm-notes) |
| MCP | [`notes`](../reference/mcp.md#notes), [`why`](../reference/mcp.md#why) |
| API | `/api/notes`, `GET /api/why` ([routes](../reference/api.md#routes)) |

## What a note is

A note is a short Markdown file in `.gittem/notes/`, committed and reviewed with the code. Its front matter says what it's anchored to and keeps a fingerprint of that code:

```text
---
anchor: crates/gm/src/worktree/remove.rs#purge_trash
kind: decision
status: proposed
fingerprint: b6e8c8b9b81c2797
sketch: 059c1019…
at: 4445cafb03f4dc8c571fff661a9067e63de6b6cd
author: claude-code
created: 2026-12-20
---
The hub's upkeep and `gm worktree rm` both purge the trash. Both read `trash_days` with the same default (3): change them together.
```

| Kind | For |
|---|---|
| `decision` | a choice that was made, and why |
| `rule` | what code here must or mustn't do |
| `gotcha` | a trap the code doesn't show (the default) |
| `concept` | how something works, in words |
| `question` | something nobody has settled yet |
| `lesson` | what went wrong before; `gm notes import` writes these [from incident write-ups](#lessons-from-incidents) and from reverts |

| Anchor | Covers |
|---|---|
| `.` | the repository |
| `crates/gm/src/worktree/` | a folder |
| `src/billing/invoice.py` | a file |
| `src/billing/invoice.py#Invoice.total` | a function, method or class |
| `crates/gm/src/worktree/remove.rs#purge_trash > for[0] > if[0]` | a block inside a function |
| `crates/gm/src/worktree/remove.rs:236` | the innermost block or function at that line, saved as one of the two above |
| `code: datetime.now() in src/app/**` | every place that [pattern](#notes-on-patterns) matches |
| `table:orders` | the table, wherever it's defined and used; also a route, unit, package and [more](#notes-on-tables-routes-and-packages) |

A note applies to everything inside its anchor, and to code that uses what it's on: a note on `purge_trash` reaches whoever edits a function that calls it. A note on a function watches its body; one on a class, file or folder watches its public surface, so edits inside don't flag it. `--watch body`, `surface` or `none` changes that.

## Writing notes

```text
$ gm notes add 'crates/gm/src/worktree/remove.rs#purge_trash' --kind decision -m "The hub's upkeep and \`gm worktree rm\` both purge the trash. Both read \`trash_days\` with the same default (3): change them together."
.gittem/notes/purge-trash-the-hub-s-upkeep-and-gm-worktree-rm.md: decision note on `crates/gm/src/worktree/remove.rs#purge_trash` (proposed: a person accepts it with `gm notes verify`)
```

An agent writes the same with the `notes` tool (`action: add`, `anchor`, `text`, `kind`). A note written by an agent (gittem recognizes Claude Code, Codex, Cursor's agent, Gemini CLI, aider, opencode, goose and amp, or `GITTEM_AGENT` set) is `proposed`, with the agent as author. Agents still see proposed notes, marked "proposed by an agent, not reviewed yet". A person accepts one by running `gm notes verify <id>`, or by deleting the `status:` line in review. The **Notes** tab in the GUI lists every note with its state and kind, counts those that need a look and those agents proposed, and has a form to add one. Notes written for sgx or Serena, and architecture decision records, come in with [`gm notes import`](../reference/cli.md#gm-notes).

## Notes on patterns

Some things are true wherever a piece of code appears, not in one file: "use `utc_now()`, local time breaks the reports". A note on a pattern reaches an agent when it reads or edits a file with such a place, and right after an edit that writes a new one.

| Written as | Matches |
|---|---|
| `code: datetime.now()` | code of that shape, whatever its spacing, as [`ast_search`](code-intelligence.md) does: `$X` stands for one expression, `$$$` for any number. Not in comments or strings |
| `text: s3://reports` | those characters in a line, in any file git doesn't ignore |
| `regex: TODO\(\w+\)` | a regular expression, line by line |

End it with ` in GLOB` to say in which files (`in src/app/**`, `in **/*.py`; a glob has a `/` or a `*`). A pattern with a glob and no prefix is `code:`.

See where it matches before you save it:

```text
$ gm notes add 'datetime.now() in src/**' --dry-run
`code: datetime.now() in src/**`: 2 places in 2 files
  src/loans.py:12
  src/reports.py:8
$ gm notes add 'datetime.now() in src/**' --kind rule -m "Use \`utc_now()\`: local time breaks the monthly report."
.gittem/notes/datetime-now-use-utc-now-local-time-breaks-the-m.md: rule note on `code: datetime.now() in src/**`, 2 places in 2 files
```

The `notes` tool takes `dry_run` too, and the form in the GUI has **Show where**. A pattern that matches nothing is refused, unless the note is a `rule`: that also speaks about code nobody has written yet. One that matches in more than 200 files is refused without `--broad`, as a note seen everywhere says little; a note on the folder may be what you want.

The agent is told the note once a session, with the lines in the file it's in. The hook looks in that one file only, and parses it only when it has the pattern's words, so the size of the repository doesn't matter. Files over 512 KB aren't searched. `gm notes check` calls the note orphaned when nothing matches any more, except a rule, which has then done its work.

## From a note to a check

A rule that agents keep breaking should fail a check, not only be told. `gm notes to-check` drafts one from a note on a pattern and says what breaks it today:

```text
$ gm notes to-check datetime-now-use-utc-now-local-time-breaks-the-m --write
gittem.toml: added `datetime-now-use-utc-now-local-time`, turned off:

  - id: datetime-now-use-utc-now-local-time
    description: 'Use `utc_now()`: local time breaks the monthly report.'
    kind: code
    language: python
    rule: { pattern: 'datetime.now()' }
    paths: 'src/**'
    source: '.gittem/notes/datetime-now-use-utc-now-local-time-breaks-the-m.md'

1 place breaks it today. Few enough to fix in the same change, with `severity: error`.
It enforces nothing until a person commits it with `enabled = true`.
```

Without `--write` it only prints the draft. With it, the [check](../reference/checks.md) goes in with `enabled = false`, and the rest of the file stays as it was. Nothing is enforced until someone turns it on in a change that's reviewed like any other. `source` links the check to its note, so the same note isn't drafted twice. In the GUI, open the note and choose **Make it a check**.

A `text:` or `regex:` note becomes a `forbid_pattern`, which reads lines, those of the notes themselves aside. A `code:` note becomes a `code` check, in the languages the pattern is found in. A note on a file, a function or a table has no pattern to check.

## Notes on tables, routes and packages

"Only billing writes `orders.status`" is about a table, and no one file is the table. A note can be on what a system is made of. It reaches an agent that reads or edits the code that defines it, or the code that uses it.

| Anchor | On | Found in |
|---|---|---|
| `table:orders` | a database table | `CREATE TABLE` and `ALTER TABLE`, migration and schema libraries (Rails, Alembic, SQLAlchemy, Django, Drizzle, JPA, Entity Framework), SQL that names it, and the code that uses its model class |
| `route:POST /api/loans/{id}` | an HTTP route; without a method, all of them | the handler, and callers in another language ([services](code-intelligence.md)) |
| `graphql:loans` | a GraphQL field | the resolver, and the documents and code that ask for it |
| `unit:web` | a service, app, job or lambda, as `services` names it | every file in its folder |
| `dep:requests` | a package | the manifests that list it, and the files that import it |
| `env:SMTP_HOST` | an environment variable | the lines of code that read it |

```text
$ gm notes add table:loans --kind rule -m "Only the nightly job writes loans.late: the desk's screen reads a copy."
.gittem/notes/loans-only-the-nightly-job-writes-loans-late-the.md: rule note on `table:loans`, 6 places in 4 files
```

`--dry-run` shows the places first. A name that isn't there is refused, with the ones close to it. The agent sees why it gets the note: "this code uses the table `loans`, through `Loan` (line 31)".

A note on a table keeps a fingerprint of its definition: `gm notes check` says it needs a look when a migration or the model changes it. The others are orphaned when what they are on is gone. They're found by name, not by a type checker, so a table whose name is built at run time, or a package imported under a name of its own, is missed. The hub looks again in the background after each index, so a hook never waits for it.

## Lessons from incidents

A postmortem is read the week it's written. As a `lesson` note on the code it is about, it reaches whoever opens that code next year.

```text
$ gm notes import --from incidents
skipped docs/postmortems/network.md: it names no code here, and no fix whose files can be read
.gittem/notes/send-digest-digest-sent-twice.md: on `app/mailer.py#Mailer.send_digest`, from incident:docs/postmortems/digest.md
Imported 1. They're proposed: a person accepts each with `gm notes verify`
```

- **Where:** the folder you give, else `docs/postmortems/`, `docs/incidents/`, `docs/outages/`, `docs/retros/`, `postmortems/`, `incidents/` and the like, by year or not. An index and templates are left out.
- **What:** the write-up's own section on lessons, else prevention, else action items, else the root cause, in a few lines, with the cause and a link. Sections can be headings, labels in bold (`**Root cause:** …`) or front matter.
- **On which code:** the files and functions the text names, when they are here and only one fits. Naming none, the code files changed by the fix it links (`Fixed in #12`, or a commit). The note is anchored to the first and shown on up to four more (`also:`). A write-up that leads to no code is listed as skipped: on the whole repository, it would be in every session's way.
- Importing again skips what's in already.

**While it's fresh.** When a test failed on three or more versions of the code before it passed, or a change follows a revert of the same file within two weeks, the check before an agent stops offers once to write a lesson. The note is proposed; you accept it.

**The same cause twice** means a note wasn't enough. `gm notes check`, the import, the `notes` tool and the **Notes** tab name lessons whose causes share most of their words, and suggest the rule to write down, with a check when a machine can verify it.

## Keeping notes true

`gm notes check` compares every note with the code it's anchored to:

```text
$ gm notes check
orphaned     crates/gm/src/worktree/remove.rs#admin_of  (the symbol is gone)
moved        crates/gm/src/worktree/remove.rs#had_commits → crates/gm/src/worktree/remove.rs#branch_had_commits  (renamed to `branch_had_commits`, unchanged)
needs a look crates/gm/src/worktree/remove.rs#purge_trash  (its code changed)
5 notes: 2 current, 1 moved, 1 need a look, 1 orphaned
```

| State | Means | What to do |
|---|---|---|
| current | the code is as it was when the note was written or last verified | nothing |
| moved | the code was renamed, moved to another file, or followed through git's renames, unchanged | `gm notes check --fix` updates the anchor |
| needs a look | the code changed (`changed` in the API) | read the note; if it holds, `gm notes verify <id>`; if not, change it, then verify it |
| orphaned | the code is gone | move the anchor or delete the note |

`check` exits 1 when a note needs a look or is orphaned, so it can run in CI. Agents don't have to run it: after an edit they're told which notes their change made stale, and they're held once at stop if they haven't dealt with them, as in the session above.

## Why code is like it is

`why` gathers what explains a function, block, file or folder: the notes on it, inside it and around it; the last 12 commits that changed its lines (git follows a function's lines back through history), each with the pull request its subject names and the first paragraph of its message; and the docs that name it.

```text
$ gm tool why anchor='crates/gm/src/worktree/remove.rs#purge_trash'
Why `crates/gm/src/worktree/remove.rs#purge_trash` is like it is (lines 232–241):

Notes:
- A decision on `crates/gm/src/worktree/remove.rs#purge_trash` (on it, proposed by an agent): The hub's upkeep and `gm worktree rm` both purge the trash. …
  [.gittem/notes/purge-trash-the-hub-s-upkeep-and-gm-worktree-rm.md]

Commits that changed lines 232–241 of `crates/gm/src/worktree/remove.rs`, newest first:
- 2026-12-20 f8761ca7c3 Sam Rivera: fix(worktree): keep a removed worktree in the trash for a day at least
  "With `trash_days: 0` the hub emptied the trash on every pass, so a worktree removed a second earlier could not be restored."
…
```

The same answer is in the GUI under **Why it's like this** when you open a symbol on the Code page, and at `GET /api/why`.
