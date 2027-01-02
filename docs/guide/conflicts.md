# Conflicts before the merge

Two agents in two worktrees can change the same lines without knowing it. gittem compares work in progress across worktrees and open pull requests, uncommitted edits included, and tells the agents while the change is still small.

## Try it

With [hooks](context.md#install-the-hooks) installed there is nothing to call. After an edit, an agent reads:

```text
Other work in flight on this file:
`fix/empty-subjects` changes the same lines (lines 136 yours, 136 theirs).
[whichever merges second has the conflict: agree who goes first,
 keep your change to those lines small, or build on theirs]
```

To ask, before you start on some files or for all your work:

```sh
gm tool conflicts paths='["src/orders.py"]'   # who is changing this file?
gm tool conflicts                             # what will my branch collide with?
gm wait --until conflict                      # exit when a new conflict appears
```

## What to do about one

- **A likely conflict:** land the smaller change first, or keep edits out of the shared lines.
- **Needs a rebase:** rebase now, while the conflict is small.
- **A break:** the other branch uses what yours removes. Keep the old name until it lands, or tell its author.

![The Conflicts page: two agents, Codex and Claude Code, changed the same line of one file](../images/conflicts-light.webp)

## Where to find it

| | |
|---|---|
| GUI | **Work → Conflicts** |
| CLI | `gm tool conflicts`, [`gm base`](../reference/cli.md#gm-base) |
| MCP | [`conflicts`](../reference/mcp.md#conflicts) |
| API | [`/api/conflicts`](../reference/api.md#conflicts-before-they-happen-apiconflicts) |

## What the page shows

- **Likely conflicts:** pairs of work that change the same lines (risk high), both add the same file with different content, or both change a file git can't merge, such as an image.
- **Needs a rebase:** work whose target branch already changed the same lines since it started.
- **Hotspots:** files that three or more pieces of work change, with advice for the kind of file (lockfile, changelog, generated file, registry, migration, plain file).
- **Breaks:** work that removes or renames a function, class or constant that other work starts using. Both merge cleanly, and the second one doesn't build. Also here: two that add the same new name, and [parallel migrations](#parallel-migrations).
- **Regenerated on merge** (under Hotspots): generated files several pieces of work change, where [conflicts in them resolve themselves](checks.md#generated-code). They aren't counted as conflicts.
- **In flight:** every piece of work and the files it changes, so you can see who is editing a file.

A "piece of work" is a worktree (uncommitted edits and untracked files included) or an open pull request whose branch has been fetched. A worktree whose PR is already merged or closed, and that has no new uncommitted changes, is finished and left out. On one large repository, that removed 17 finished worktrees and dropped "needs a rebase" from 19 to 11.

Every work name links to its worktree or PR. `/conflicts?work=<id>` (what the badges on Worktrees and Pull requests open) narrows the lists to one piece of work, with all its conflicts; the page itself lists the 200 worst pairs and counts the rest.

## How prediction works

1. **Per-target diffs.** Each piece of work is compared with the branch it merges into. For a PR that is its base branch. For a worktree it is the long-lived branch it started from most recently (`origin/develop`, `origin/main`, ...). Work aimed at different targets is never paired. Diffs come from `git merge-base` and `git diff -U0`.
2. **Line shifting.** Each hunk is moved into the target's current line numbers, using the target's own changes since the merge base. Two branches that started at different points therefore compare like with like.
3. **Overlap.** Two changes conflict when their line ranges overlap or touch (git also conflicts on adjacent lines). Changes to different parts of one file are listed as low risk: they merge cleanly. A file one side renamed is compared under its old name, as git does.
4. **The same change twice.** Each hunk carries a hash of its text. The same edit on both sides, as with a cherry-pick, doesn't count as a conflict. Branches stacked on one another are compared from the commit where they part, as git would merge them. A file whose changes the target already has, as after a squash merge, is no longer that branch's work. And when most of what the smaller of two branches changes is in the other too (rebased, or begun again under a new name), they are listed as copies of the same work, not as a conflict.
5. **Files without lines.** Git can't merge an image, a font or another binary: whoever merges second throws one version away. Two that change one conflict, unless both end with the same content. Files with `-merge` or `merge=binary` in `.gitattributes` count the same way, and files with `merge=union` never conflict.
6. **Rebase marking.** If one side already conflicts with its own target in a file, the overlap in that file is marked `rebase`: rebasing comes first, and it may change the picture.
7. **Breaks.** Each diff's removed lines are read for what they define (`def`, `fn`, `fun`, `class`, `function`, `func`, `struct`, top-level `const`, a C function or `#define`, and the like), and its added lines for the names they use. Notes and documentation pages (Markdown, reStructuredText, plain text) only name code, so they don't count. A name one piece of work stops defining and another starts using is a break. Only names of four letters or more that the project defines once count, so a common method name isn't mistaken for another one's; a definition removed and added again was changed or moved, not removed.

Each pass is cached per piece of work and per target diff, and reruns only when a worktree, PR or target moves. A piece of work with more than 1,500 changed files (a rename or a reformat) is listed with its files but not compared line by line.

**Measured** on a large production monorepo with 117 pieces of work (33 worktrees, 84 PRs): a cold pass takes 12 s in the background. Scored against real merges (`git merge-tree` in a throwaway mirror: merge A into the target, then B on top) on 69 PR pairs, pair-level precision is 85% and recall is 100%. File-level: 82% precision, 100% recall. In practice it doesn't miss real conflicts, and about one warning in seven is a pair that would have merged cleanly. On a repository where agents keep 90 pieces of work open, many of them stacked on one another, git finds a conflict in 279 of the 294 pairs named (95%). Files in which one side already conflicts with the target are marked `rebase` and not counted there.

**How to act:**
- A likely conflict: land the smaller change first, or keep edits out of the shared line ranges.
- Needs a rebase: rebase onto the target now, while the conflict is small.
- A hotspot: follow the advice shown. For a lockfile, that usually means regenerating it after rebasing, not merging it by hand.
- To be told when a new conflict appears, add a [watch](watches.md) with the `conflict` event.

**Agent and CLI:** MCP `conflicts {paths?}`. Without `paths` it answers for the agent's own work (found from the directory `gm mcp` runs in) plus the top likely conflicts and hotspots. With `paths` it says who is changing each path. API: `GET /api/conflicts?paths=&here=` ([reference](../reference/api.md#conflicts-before-they-happen-apiconflicts)).

**Before removing something:** after an edit removes or renames a definition the branch started with, the agent is told who still uses it where its checkout can't show it: other worktrees and open pull requests that start using it, and the uses the target branch gained since the checkout branched. `find_references` ends with the same list. A watch with the `conflict` event fires for a new break, and an agent's session starts with the breaks its work is part of.

**Two agents writing the same helper:** when two pieces of work aimed at the same branch each add a definition of one new name in one module (the same file, or the same package in languages such as Go and Java), whichever merges second defines it twice. When two modules next to each other get nearly the same helper (two agents each writing `parseRows`), that is a copy, and gittem says so. Two modules that use one name for different code are left alone. The Conflicts page lists the pair under **Breaks**, each agent is told after the edit that adds it (and at session start), with where the other one's is, and a watch's `conflict` event fires.

## Parallel migrations

Two branches each add a database migration after the one that was last when they started. Git merges both without a conflict and each passes CI, but together the history has two heads, and the deploy fails. gittem reads the migrations each piece of work adds, uncommitted ones included, and says so while both are in flight:

> `add-stock` (PR #41) also adds an Alembic migration after `b2`: `db/versions/d3_stock.py`; yours is `db/versions/c3_isbn.py`. […] Whichever merges second changes its own; if it's yours: in `db/versions/c3_isbn.py`, set `down_revision = "d3"` (it is `"b2"`).

Once one has merged, the other is told the same about its base, before and after it rebases, until its migration is moved. gittem names the change and doesn't make it.

| Migrations | Two in one place |
|---|---|
| Alembic | The same `down_revision`, single or in a tuple; an environment's `versions` folders count as one history |
| Django | The same dependency within the app |
| Numbered SQL files (`0042_isbn.sql`, `V42__isbn.sql`, `000042_isbn.up.sql`), Drizzle, goose's Go files | The same number in one folder |
| Timestamped files run by Flyway, goose, golang-migrate or the Supabase CLI | A timestamp earlier than one the base already has, which these tools refuse or skip |

Several heads are often fine, so these aren't reported: branches that add after different heads; a branch started with `branch_labels`; a change that joins the heads with a merge migration or squashes the ones it replaces; a history whose base already has a fork nobody joined; and timestamped migrations that run in any order (Rails, Laravel, Prisma, plain SQL). A parent worked out in code (`down_revision = latest()`) isn't guessed.

The pair is on the Conflicts page under **Breaks**, with each side's change. Agents hear it after the edit that adds the migration, at session start and before they stop, and the `conflicts` tool lists it under `migrations`. A watch's `conflict` event fires for both branches. [`gm base`](../reference/cli.md#gm-base) says it for the base, with no hub running.

**While the agent works:** after each edit, by an edit tool or a shell command, the agent is told when other work in flight changes the same file and whether it's the same lines. Before it stops, it's told when the branch it merges into moved and changed the same lines as its change, with the rebase command, so the conflict is resolved now, by the agent that made the change.

**Limits:** conflicts are textual, from diffs. Breaks are found by name, for definitions written on one line: a removal that changes behavior without changing a name isn't detected. gittem checks local worktrees separately. For branches not checked out locally, it considers only the 100 most recently updated open pull requests, and only if their branch has been fetched. Those from forks are usually missing. The report doesn't list the ones it skipped.
