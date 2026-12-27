// Plays the story of gittem.com/walkthrough/ on a hub of its own and saves each scene: a picture of the
// real GUI in both themes, and where the things the cards point at are.
//
//   node scripts/site/media/walkthrough.mjs   (needs target/release/gm, perf's Playwright and cwebp)
//
// The project, its agents and people are made up. The pull requests, CI, leftovers and inbox are
// sample data given to the GUI here; worktrees, conflicts, the teammate, the note and the snapshot are real.
import { execFileSync, spawn } from "node:child_process"
import { appendFileSync, mkdirSync, mkdtempSync, realpathSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { createRequire } from "node:module"
import { dirname, join, resolve } from "node:path"
import { setTimeout as sleep } from "node:timers/promises"
import { fileURLToPath } from "node:url"

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, "../../..")
const page = join(root, "site/walkthrough")
const gm = join(root, "target/release/gm")
const tmp = realpathSync(mkdtempSync("/tmp/gittem-tour-"))
const port = 7471
const hubUrl = `http://127.0.0.1:${port}`
const env = { PATH: process.env.PATH, HOME: tmp, GITTEM_HOME: join(tmp, ".gittem"), GITTEM_FETCH: "off", GITTEM_OFFLINE: "1", GITTEM_TOKEN: "tour", GITTEM_HUB: hubUrl, LANG: "en_US.UTF-8" }
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { env, encoding: "utf8", stdio: ["pipe", "pipe", "pipe"], ...opts })
const W = 1120, H = 700

const repo = join(tmp, "shop")
const git = (dir, ...a) => run("git", ["-C", dir, ...a])
const put = (dir, file, text) => { mkdirSync(dirname(join(dir, file)), { recursive: true }); writeFileSync(join(dir, file), text) }
const edit = (dir, file, from, to) => {
  const text = readFileSync(join(dir, file), "utf8")
  if (!text.includes(from)) throw new Error(`${file} doesn't have ${from}`)
  writeFileSync(join(dir, file), text.replace(from, to))
}

const LINE = "    return sum(line.price * line.quantity for line in order.lines)\n"
const GIFT = "    return sum(line.price * line.quantity for line in order.lines) - order.gift_card\n"
const ROUND = "    return round(sum(line.price * line.quantity for line in order.lines), 2)\n"
const BOTH = "    return round(sum(line.price * line.quantity for line in order.lines) - order.gift_card, 2)\n"

const running = []
try {
  writeFileSync(join(tmp, ".gitconfig"), "[user]\n\tname = Sam\n\temail = sam@example.invalid\n[init]\n\tdefaultBranch = main\n")
  mkdirSync(repo)
  git(repo, "init", "-q")
  put(repo, "src/orders.py", `"""Orders of the shop."""\n\n\ndef total(order):\n    """What the customer pays."""\n${LINE}\n\ndef cancel(order):\n    order.state = "cancelled"\n    return order\n`)
  put(repo, "src/checkout.py", "from src.orders import total\n\n\ndef pay(order, card):\n    return card.charge(total(order))\n")
  put(repo, "src/invoice.py", "from src.orders import total\n\n\ndef invoice(order):\n    return f\"To pay: {total(order)}\"\n")
  put(repo, "src/refunds.py", "from src.orders import total\n\n\ndef refund(order):\n    return -total(order)\n")
  put(repo, "src/search.py", "def find(orders, text):\n    return [o for o in orders if text in o.customer]\n")
  put(repo, "gittem.toml", 'name = "shop"\n')
  git(repo, "add", "-A")
  git(repo, "commit", "-qm", "feat: orders, checkout and refunds")
  git(repo, "remote", "add", "origin", "https://git.example.invalid/demo/shop.git")
  const pushed = () => git(repo, "update-ref", "refs/remotes/origin/main", "main")
  pushed()
  git(repo, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")
  appendFileSync(join(repo, ".git/info/exclude"), ".claude/\n.codex/\n.cursor/\n")
  const tree = (branch, folder) => {
    const dir = join(repo, folder, branch)
    git(repo, "worktree", "add", "-q", "-b", branch, dir)
    return dir
  }
  const gift = tree("feat/gift-cards", ".claude/worktrees")
  const refund = tree("fix/refund-rounding", ".codex/worktrees")
  const search = tree("refactor/order-state", ".cursor/worktrees")
  const mails = tree("feat/cancel-email", ".claude/worktrees")
  edit(gift, "src/checkout.py", "def pay(order, card):", "def pay(order, card, gift_card=0):\n    order.gift_card = gift_card")
  edit(gift, "src/orders.py", LINE, GIFT)
  edit(refund, "src/orders.py", LINE, ROUND)
  // One renames a function another starts to use: it merges cleanly and fails after.
  edit(search, "src/orders.py", "def cancel(order):", "def cancel_order(order):")
  put(mails, "src/emails.py", "from src.orders import cancel\n\n\ndef cancel_and_tell(order, mail):\n    cancel(order)\n    mail.send(order.customer, \"Your order is cancelled.\")\n")

  const api = (p) => fetch(hubUrl + p, { headers: { authorization: "Bearer tour" } })
  const start = async (e, dir, at) => {
    running.push(spawn(gm, ["hub", "--listen", `127.0.0.1:${at}`, "--team-listen", `127.0.0.1:${at + 1}`, "--repo", dir, "--name", "laptop"], { env: e, cwd: dir, stdio: "ignore" }))
    for (let i = 0; i < 100; i++) {
      if (await fetch(`http://127.0.0.1:${at}/api/overview`, { headers: { authorization: `Bearer ${e.GITTEM_TOKEN}` } }).then((r) => r.ok, () => false)) return
      await sleep(200)
    }
    throw new Error(`the hub on ${at} didn't start`)
  }
  // A teammate with a hub of their own, on the same file.
  const home = join(tmp, "maya")
  mkdirSync(home)
  writeFileSync(join(home, ".gitconfig"), "[user]\n\tname = Maya\n\temail = maya@example.invalid\n")
  const maya = { ...env, HOME: home, GITTEM_HOME: join(home, ".gittem"), GITTEM_TOKEN: "tour-maya", GITTEM_HUB: `http://127.0.0.1:${port + 2}` }
  const theirs = join(home, "shop")
  run("git", ["clone", "-q", repo, theirs], { env: maya })
  git(theirs, "remote", "set-url", "origin", "https://git.example.invalid/demo/shop.git")
  git(theirs, "switch", "-qc", "feat/partial-refunds")
  edit(theirs, "src/refunds.py", "def refund(order):\n    return -total(order)", "def refund(order, share=1):\n    return -total(order) * share")
  run(gm, ["notes", "add", "src/orders.py#cancel", "-m", "Refunds are sent by the nightly job. Don't send one here."], { cwd: repo })
  git(repo, "add", "-A")
  git(repo, "commit", "-qm", "docs: note who sends refunds")
  pushed()
  await Promise.all([start(env, repo, port), start(maya, theirs, port + 2)])
  const invite = run(gm, ["team", "invite"]).match(/gittem-invite:[^\s'"]+/)[0]
  run(gm, ["team", "join", invite], { env: maya })

  const { chromium } = createRequire(join(root, "perf/package.json"))("@playwright/test")
  const browser = await chromium.launch({ channel: "chrome" })
  const now = Date.now()
  const iso = (min) => new Date(now - min * 60e3).toISOString()
  const pull = (number, title, branch, checks, review, additions, deletions, min) => ({ number, title, url: "#", author: "sam", state: "open", branch, base: "main", created_at: iso(min + 9), updated_at: iso(min), additions, deletions, review, checks, labels: [], head_sha: "0".repeat(40) })
  const checks = "failure"
  const forge = () => ({
    repo: { provider: "github", host: "github.com", owner: "demo", name: "shop", web_url: "#" }, auth: "token", error: null, fetched_at: now, duration_ms: 200,
    open_pulls: [pull(42, "feat: pay with a gift card", "feat/gift-cards", checks, "approved", 34, 6, 1), pull(43, "feat: email the customer on cancel", "feat/cancel-email", "success", "review_required", 12, 0, 6)],
    open_pulls_total: 2, recent_pulls: [], issues: [], issues_total: 0, boards: [],
    runs: [{ id: 1, workflow: "CI", title: "feat: pay with a gift card", url: "#", branch: "feat/gift-cards", event: "pull_request", status: "completed", conclusion: checks, no_runner: false, actor: "sam", sha: "0".repeat(40), started_at: iso(4), updated_at: iso(1), number: 118 }],
  })
  const why = "Job `test` failed at step `Run tests`\nFailing test: `tests/test_refunds.py::test_refund_of_a_gift_card`\n\n    def test_refund_of_a_gift_card():\n        order = Order(price=30, gift_card=10)\n>       assert refund(order) == -30\nE       assert -20 == -30\n\ntests/test_refunds.py:18: AssertionError\n\nThe whole log: 2,214 lines"
  const item = (id, kind, priority, title, detail, link, min) => ({ id, kind, priority, project: pid, title, detail, link, url: null, branches: [], at: now - min * 60e3, changed_at: now - min * 60e3, read: false, snoozed_until: null, done_at: null, closed_at: null, state: "open" })
  const left = (id, kind, what, undo, agent, min) => ({ id: `fx-${id}`, at: now - min * 60e3, session: null, agent, project: pid, cwd: null, kind, what, undo, url: null, here: true, closed_at: null, closed_by: null, open: true })
  const inbox = () => [
    item("a1", "credential", "urgent", "Revoke a credential that was pushed to `feat/cancel-email`", "a mail API key in src/emails.py, line 3", "/worktrees", 3),
    item("a2", "ready_to_merge", "normal", "#42 is ready to merge: feat: pay with a gift card", "CI passed, approved by maya, no conflict with main", "/pulls?q=42", 1),
  ]
  const effects = () => [
    left(1, "background", "`npm run dev` on port 3000", "kill 48213", "Claude Code", 190),
    left(2, "container", "Postgres `shop-test-db`", "docker rm -f shop-test-db", "Codex", 340),
    left(3, "worktree", "`~/code/shop-old-search`", "git worktree remove ~/code/shop-old-search", "Cursor", 2900),
  ]
  const pid = (await (await api("/api/projects")).json()).default

  const pages = {}
  for (const theme of ["light", "dark"]) {
    const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 2 })
    await ctx.addInitScript((t) => localStorage.setItem("gittem.theme", t), theme)
    const p = await ctx.newPage()
    const json = (fn) => (r) => r.fulfill({ contentType: "application/json", body: JSON.stringify(fn()) })
    await p.route(/\/api\/forge/, json(forge))
    await p.route(/\/api\/ci\/failure/, json(() => ({ text: why, error: null })))
    await p.route(/\/api\/effects/, json(() => ({ effects: effects(), total: 3, text: "" })))
    await p.route(/\/api\/inbox/, json(() => ({ items: inbox(), counts: {} })))
    await p.goto(`${hubUrl}/?token=tour`)
    pages[theme] = p
  }
  const scenes = {}
  /** One scene: a page, what to do on it, and the things cards point at. */
  async function scene(name, path, spots, act) {
    scenes[name] = {}
    for (const [theme, p] of Object.entries(pages)) {
      await p.goto(hubUrl + path)
      await p.locator("[data-slot=page-header], h1").first().waitFor()
      await sleep(1500)
      if (act) await act(p)
      await sleep(500)
      await p.mouse.move(0, 0)
      // The scratch folder's path says nothing: show the project's.
      await p.evaluate((dir) => {
        const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
        while (walk.nextNode()) if (walk.currentNode.data.includes(dir)) walk.currentNode.data = walk.currentNode.data.replaceAll(dir, "~/code")
      }, tmp)
      const png = join(tmp, `${name}.png`)
      await p.screenshot({ path: png, animations: "disabled" })
      run("cwebp", ["-quiet", "-q", "84", "-m", "6", png, "-o", join(page, "img", `${name}-${theme}.webp`)], { env: process.env })
      for (const [spot, find] of Object.entries(spots)) {
        const b = await find(p).first().boundingBox({ timeout: 4000 }).catch(() => null)
        if (!b) { console.log(`! ${name}: no ${spot}`); continue }
        scenes[name][spot] = [b.x / W, b.y / H, b.width / W, b.height / H].map((n) => +n.toFixed(4))
      }
    }
    console.log(name, JSON.stringify(scenes[name]))
  }
  /** Until the hub's conflict report has this many pairs on the same lines. */
  const pairs = async (n) => {
    for (let i = 0; i < 150; i++) {
      const c = await (await api("/api/conflicts")).json()
      if ((c.overlaps ?? []).filter((o) => o.risk === "high").length === n) return
      await sleep(200)
    }
    throw new Error(`the hub never had ${n} conflicts`)
  }
  const row = (branch) => (p) => p.locator("main").getByText(branch, { exact: true })
  const text = (t) => (p) => p.locator("main").getByText(t)
  const li = (t) => (p) => p.locator("main li").filter({ hasText: t })

  await pairs(1)
  // An agent throws its work away: the hook keeps it first.
  const hook = (dir, more) => run(gm, ["context", "hook"], { cwd: dir, input: JSON.stringify({ session_id: "5d2c91aa-tour", cwd: dir, tool_name: "Bash", tool_input: { command: "git reset --hard" }, ...more }) })
  await scene("agents", "/worktrees", { first: row("feat/gift-cards"), second: row("fix/refund-rounding"), third: row("refactor/order-state"), fourth: row("feat/cancel-email") })
  await scene("conflict", "/conflicts", { pair: li("src/orders.py") })
  await scene("break", "/conflicts?tab=breaks", { pair: li("cancel") })
  await scene("team", "/team", { maya: (p) => p.locator("main").getByText("feat/partial-refunds") })
  await scene("ci", "/pulls", { why: (p) => p.locator("main pre") }, async (p) => { await p.getByText("Why failed?").click(); await p.locator("main pre").waitFor() })
  await scene("notes", "/context?tab=notes", { note: text(/nightly job/), anchor: text("src/orders.py#cancel") }, async (p) => { await p.getByRole("tab", { name: /^Notes/ }).click(); await p.locator("main").getByText(/nightly job/).first().waitFor({ timeout: 5000 }).catch(() => console.log("! no note")) })
  await scene("left", "/effects", { one: li("npm run dev"), two: li("shop-test-db"), three: li("shop-old-search") })
  await scene("inbox", "/inbox", { key: (p) => p.locator("[data-item]").first(), ready: (p) => p.locator("[data-item]").nth(1) })
  hook(gift, { hook_event_name: "PreToolUse" })
  git(gift, "reset", "-q", "--hard")
  hook(gift, { hook_event_name: "PostToolUse", tool_response: "HEAD is now at 1" })
  await sleep(2500)
  await scene("lost", "/worktrees?q=gift-cards", { snapshot: li("reset --hard") }, async (p) => { await row("feat/gift-cards")(p).first().click(); await li("reset --hard")(p).first().waitFor({ timeout: 5000 }).catch(() => console.log("! no snapshot")); await li("reset --hard")(p).first().evaluate((e) => e.scrollIntoView({ block: "center" })) })
  await browser.close()
  const html = join(page, "index.html")
  writeFileSync(html, readFileSync(html, "utf8").replace(/const SCENES = .*/, () => `const SCENES = ${JSON.stringify(scenes)}`))
} finally {
  for (const child of running) child.kill()
  await sleep(500)
  rmSync(tmp, { recursive: true, force: true, maxRetries: 5 })
}
