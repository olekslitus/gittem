// Takes the picture of gittem's own screen on gittem.com's front page (site/img/you-*.webp), in light
// and dark, for a wide screen and a phone: the Conflicts page of a hub of its own, on the page's
// example project. Two branches really change the same lines there, and gittem finds it.
//
//   node scripts/site/media/screen.mjs   (needs target/release/gm, perf's Playwright and cwebp)
import { execFileSync, spawn } from "node:child_process"
import { mkdirSync, mkdtempSync, realpathSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { createRequire } from "node:module"
import { dirname, join, resolve } from "node:path"
import { setTimeout as sleep } from "node:timers/promises"
import { fileURLToPath } from "node:url"

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, "../../..")
const page = join(root, "site")
const gm = join(root, "target/release/gm")
const tmp = realpathSync(mkdtempSync("/tmp/gittem-tour-"))
const port = 7471
const hubUrl = `http://127.0.0.1:${port}`
const env = { PATH: process.env.PATH, HOME: tmp, GITTEM_HOME: join(tmp, ".gittem"), GITTEM_FETCH: "off", GITTEM_OFFLINE: "1", GITTEM_TOKEN: "tour", GITTEM_HUB: hubUrl, LANG: "en_US.UTF-8" }
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { env, encoding: "utf8", stdio: ["pipe", "pipe", "pipe"], ...opts })

const repo = join(tmp, "shop")
const git = (dir, ...a) => run("git", ["-C", dir, ...a])
const put = (dir, file, text) => { mkdirSync(dirname(join(dir, file)), { recursive: true }); writeFileSync(join(dir, file), text) }
const edit = (dir, file, from, to) => {
  const text = readFileSync(join(dir, file), "utf8")
  if (!text.includes(from)) throw new Error(`${file} doesn't have ${from}`)
  writeFileSync(join(dir, file), text.replace(from, to))
}

const running = []
try {
  writeFileSync(join(tmp, ".gitconfig"), "[user]\n\tname = Sam\n\temail = sam@example.invalid\n[init]\n\tdefaultBranch = main\n")
  mkdirSync(repo)
  git(repo, "init", "-q")
  put(repo, "src/orders.py", `"""Orders of the shop."""\n\n\ndef total(order):\n    """What the customer paid."""\n    return sum(line.price * line.quantity for line in order.lines)\n\n\ndef cancel(order):\n    """Stop an order that hasn't shipped."""\n    order.state = "cancelled"\n    return order\n`)
  put(repo, "src/account.py", "from src.orders import cancel\n\n\ndef on_cancel_click(order, page):\n    cancel(order)\n    page.show(\"Your order is cancelled.\")\n")
  put(repo, "src/support.py", "from src.orders import cancel\n\n\ndef support_cancel(order, reason):\n    order.reason = reason\n    return cancel(order)\n")
  put(repo, "gittem.toml", 'name = "shop"\n')
  run(gm, ["notes", "add", "src/orders.py#cancel", "-m", "Refunds are sent by the nightly job. Don't send one here."], { cwd: repo })
  git(repo, "add", "-A")
  git(repo, "commit", "-qm", "feat: orders, accounts and support")
  git(repo, "remote", "add", "origin", "https://git.example.invalid/demo/shop.git")
  git(repo, "update-ref", "refs/remotes/origin/main", "main")
  git(repo, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")
  const tree = (branch) => {
    const dir = join(tmp, "worktrees", branch)
    git(repo, "worktree", "add", "-q", "-b", branch, dir)
    return dir
  }
  const STATE = '    order.state = "cancelled"\n'
  edit(tree("feat/refund-on-cancel"), "src/orders.py", STATE, `    if order.state == "paid":\n        order.refund_due = True\n${STATE}`)
  edit(tree("fix/shipped-orders"), "src/orders.py", STATE, `    if order.state == "shipped":\n        raise ValueError("already shipped")\n${STATE}`)
  edit(tree("feat/cancel-message"), "src/account.py", "Your order is cancelled.", "Your order is cancelled. We'll email you.")

  const api = (p) => fetch(hubUrl + p, { headers: { authorization: "Bearer tour" } })
  running.push(spawn(gm, ["hub", "--listen", `127.0.0.1:${port}`, "--repo", repo, "--name", "laptop"], { env, cwd: repo, stdio: "ignore" }))
  /** Until the hub runs and its conflict report has the pair on the same lines. */
  const found = async () => {
    for (let i = 0; i < 300; i++) {
      const c = await api("/api/conflicts").then((r) => (r.ok ? r.json() : null), () => null)
      if ((c?.overlaps ?? []).some((o) => o.risk === "high")) return
      await sleep(200)
    }
    throw new Error("the hub never found the conflict")
  }
  await found()

  const { chromium } = createRequire(join(root, "perf/package.json"))("@playwright/test")
  const browser = await chromium.launch({ channel: "chrome" })
  const SIZES = { wide: { width: 1120, height: 700 }, phone: { width: 390, height: 440 } }
  mkdirSync(join(page, "img"), { recursive: true })
  for (const [size, viewport] of Object.entries(SIZES)) for (const theme of ["light", "dark"]) {
    const ctx = await browser.newContext({ viewport, deviceScaleFactor: 2, hasTouch: size === "phone" })
    await ctx.addInitScript((t) => localStorage.setItem("gittem.theme", t), theme)
    const p = await ctx.newPage()
    await p.goto(`${hubUrl}/?token=tour`)
    await p.goto(`${hubUrl}/conflicts`)
    const pair = p.locator("main li").filter({ hasText: "src/orders.py" }).first()
    await pair.waitFor({ timeout: 30000 })
    if (size === "phone") await pair.evaluate((e) => e.scrollIntoView({ block: "center" }))
    await sleep(1500)
    await p.mouse.move(0, 0)
    // The scratch folder's path says nothing: show the project's.
    await p.evaluate((dir) => {
      const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
      while (walk.nextNode()) if (walk.currentNode.data.includes(dir)) walk.currentNode.data = walk.currentNode.data.replaceAll(dir, "~/code")
    }, tmp)
    const png = join(tmp, "you.png")
    // On a wide screen, the page without the sidebar: its numbers, its tabs and the pair.
    const box = await p.locator("main").boundingBox()
    const clip = size === "wide" ? { x: box.x, y: box.y, width: 840, height: 400 } : undefined
    await p.screenshot({ path: png, animations: "disabled", clip })
    run("cwebp", ["-quiet", "-q", "84", "-m", "6", png, "-o", join(page, "img", `you-${size}-${theme}.webp`)], { env: process.env })
    await ctx.close()
    console.log(`site/img/you-${size}-${theme}.webp`)
  }
  await browser.close()
} finally {
  for (const child of running) child.kill()
  await sleep(500)
  rmSync(tmp, { recursive: true, force: true, maxRetries: 5 })
}
