const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { Connection } = require("../src/connection");
const { probe, readToken, sleep, startedAt } = require("../src/hub");

const GM = path.join(__dirname, "helpers", "gm");
const tmp = () => fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "gittem-connection-")));

async function until(what, check, ms = 15_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await check();
    if (v) return v;
    await sleep(50);
  }
  assert.fail(`not in time: ${what}`);
}

const alive = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

/** A machine for one test: a data folder, a repository and a port, and nothing left at the end. */
async function machine(t) {
  const home = tmp();
  process.env.GITTEM_HOME = home; // one test runs at a time
  const repo = path.join(home, "shop");
  fs.mkdirSync(repo);
  const free = http.createServer();
  await new Promise((r) => free.listen(0, "127.0.0.1", r));
  const { port } = free.address();
  await new Promise((r) => free.close(r));

  const pids = new Set();
  const connections = [];
  t.after(async () => {
    for (const c of connections) c.close();
    for (const pid of pids) if (alive(pid)) process.kill(pid, "SIGKILL");
    delete process.env.GITTEM_HOME;
    await sleep(50);
    fs.rmSync(home, { recursive: true, force: true });
  });
  return {
    port,
    repo,
    url: `http://127.0.0.1:${port}`,
    /** An app, with a folder of its own unless it is another run of the same one. */
    app({ dir = tmp(), mode, patience, env } = {}) {
      const errors = [];
      const c = new Connection({
        port,
        gm: GM,
        dir,
        logs: path.join(dir, "logs"),
        env: env ?? (async () => ({ ...process.env, GITTEM_HOME: home, FAKE_GM: mode })),
        onShow: () => {
          for (const p of [c.own.hub, c.own.node]) if (p?.pid) pids.add(p.pid);
        },
        onError: (m) => errors.push(m),
        patience: { busy: 1000, replaced: 600, ending: 5000, ...patience },
      });
      c.errors = errors;
      c.dir = dir;
      connections.push(c);
      return c;
    },
    /** A hub that somebody else started. */
    async otherHub() {
      const args = ["hub", "--listen", `127.0.0.1:${port}`];
      const p = spawn(GM, args, { stdio: "ignore", env: { ...process.env, GITTEM_HOME: home } });
      pids.add(p.pid);
      await until("the other hub", async () => (await probe(`http://127.0.0.1:${port}`, readToken())).info?.pid === p.pid);
      return p.pid;
    },
  };
}

test("without a repository it asks for one, and starts nothing", async (t) => {
  const c = (await machine(t)).app();
  await c.connect();
  assert.equal(c.state.page.title, "Choose a repository");
  assert.deepEqual(c.own, { hub: null, node: null });
});

test("it starts a hub and a node for a repository, and stops both", async (t) => {
  const m = await machine(t);
  const c = m.app();
  await c.connect({ repo: m.repo });
  assert.equal(c.state.url, `${m.url}/?token=${readToken()}`);
  assert.equal(c.state.open, `${c.state.url}&project=shop`);
  const { hub, node } = c.own;
  assert.ok(alive(hub.pid) && alive(node.pid));
  c.close();
  await until("both end", () => hub.ended && node.ended);

  // The next start knows the repository, and waits for nothing.
  const again = m.app({ dir: c.dir });
  await again.connect();
  assert.ok(again.state.url && again.own.hub.pid !== hub.pid);
});

test("a hub that somebody else started is used and never stopped", async (t) => {
  const m = await machine(t);
  const pid = await m.otherHub();
  const c = m.app();
  await c.connect({ repo: m.repo });
  assert.ok(c.state.open.endsWith("&project=shop"), "the repository is added to it");
  assert.deepEqual(c.own, { hub: null, node: null });
  const { url } = c.state;
  const refused = path.join(m.repo, "refused");
  fs.mkdirSync(refused);
  await c.connect({ repo: refused });
  assert.match(c.errors[0], /home folder/);
  assert.equal(c.state.url, url, "the window stays");
  c.close();
  await sleep(200);
  assert.ok(alive(pid));
});

test("the app's hub stays the app's when it goes on as another process", async (t) => {
  const m = await machine(t);
  const c = m.app({ patience: { replaced: 10_000 } });
  await c.connect({ repo: m.repo });
  const first = c.own.hub.pid;
  const { node } = c.own;
  // Twice: the second time it is one that the app didn't start itself.
  for (let i = 0; i < 2; i++) {
    const { pid } = c.own.hub;
    process.kill(pid, "SIGHUP");
    await until("the next hub is the app's", () => c.own.hub && c.own.hub.pid !== pid && c.state.info?.pid === c.own.hub.pid);
  }
  assert.notEqual(c.own.hub.pid, first);
  assert.equal(c.own.node, node);

  // Also when it happened while the app wasn't there.
  const noted = fs.readFileSync(path.join(c.dir, "running.json"));
  const last = c.own.hub.pid;
  c.own = { hub: null, node: null }; // as after a crash
  process.kill(last, "SIGHUP");
  await until("yet another", async () => ![undefined, last].includes((await probe(m.url, readToken())).info?.pid));
  const again = m.app();
  fs.writeFileSync(path.join(again.dir, "running.json"), noted);
  await again.connect();
  const { hub } = again.own;
  assert.equal(hub.pid, again.state.info.pid);
  again.close();
  await until("it ends with the app", () => !alive(hub.pid));
});

test("a note with somebody else's process id makes nobody's hub the app's", async (t) => {
  const m = await machine(t);
  const pid = await m.otherHub();
  for (const hub of [{ pid, started: "another time" }, { pid }, pid]) {
    const c = m.app();
    fs.writeFileSync(path.join(c.dir, "running.json"), JSON.stringify({ hub, node: hub, stopping: false }));
    await c.connect();
    assert.ok(c.state.url);
    assert.deepEqual(c.own, { hub: null, node: null });
    c.close();
  }
  await sleep(200);
  assert.ok(alive(pid));
});

test("a hub that a crash of the app left is taken over", async (t) => {
  const m = await machine(t);
  const pid = await m.otherHub();
  const c = m.app();
  fs.writeFileSync(path.join(c.dir, "running.json"), JSON.stringify({ hub: { pid, started: startedAt(pid) } }));
  await c.connect();
  assert.equal(c.own.hub.pid, pid);
  assert.ok(alive(c.own.node.pid), "it gets a node again");
  c.close();
  await until("it ends with the app", () => !alive(pid));
});

test("a hub that is still ending is waited for", async (t) => {
  const m = await machine(t);
  const first = m.app({ mode: "slow" });
  await first.connect({ repo: m.repo });
  const { pid } = first.own.hub;
  first.close();
  const second = m.app({ dir: first.dir });
  await second.connect();
  assert.ok(second.state.url);
  assert.ok(!alive(pid) && second.own.hub.pid !== pid);
});

test("after a crash the hub starts again, with the node that runs", async (t) => {
  const m = await machine(t);
  const c = m.app({ patience: { crash: 0 } });
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  process.kill(hub.pid, "SIGKILL");
  await until("another hub", () => c.own.hub && c.own.hub !== hub && c.state.url);
  assert.equal(c.own.node, node);
  assert.ok(!node.ended);
});

test("a hub that ends soon is reported, and its node stops", async (t) => {
  const m = await machine(t);
  const c = m.app();
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  process.kill(hub.pid, "SIGKILL");
  await until("the page", () => c.state.page?.title === "The hub stopped");
  assert.ok(node.ended);
  await c.connect();
  assert.ok(c.state.url && alive(c.own.hub.pid) && alive(c.own.node.pid));
});

test("a hub that replaces the app's is shown, and stays the other's", async (t) => {
  const m = await machine(t);
  const c = m.app({ patience: { replaced: 5000 } });
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  const before = c.shown;
  process.kill(hub.pid, "SIGTERM");
  await hub.exit;
  // As the window does when a page fails to load meanwhile: it must not start another hub.
  c.reconnectIfStill(before);
  const pid = await m.otherHub();
  await until("the new hub", () => c.shown > before && c.state.url);
  assert.equal(c.state.info.pid, pid);
  assert.equal(c.own.hub, null);
  assert.equal(c.own.node, node);
});

test("when somebody else's hub goes, the app waits for the next and starts none", async (t) => {
  const m = await machine(t);
  const c = m.app({ patience: { replaced: 3000 } });
  for (const between of [500, 0]) {
    const pid = await m.otherHub();
    await c.connect();
    process.kill(pid, "SIGTERM");
    await until("it is gone", () => !alive(pid));
    const waiting = c.reconnectIfStill(c.shown);
    if (between) {
      await sleep(between);
      const next = await m.otherHub();
      await waiting;
      assert.equal(c.state.info.pid, next);
      process.kill(next, "SIGTERM");
      await until("it is gone", () => !alive(next));
    } else {
      await waiting;
      assert.equal(c.state.page.title, "The hub stopped");
    }
    assert.deepEqual(c.own, { hub: null, node: null });
  }
});

test("a hub that answers once more and then ends isn't replaced by the app", async (t) => {
  const m = await machine(t);
  const pid = await m.otherHub();
  const c = m.app();
  c.configure({ repo: m.repo }); // it would know what to start a hub for
  await c.connect();
  const before = c.shown;
  process.kill(pid, "SIGUSR2");
  await sleep(100);
  await c.reconnectIfStill(before);
  await until("the hub is gone", () => !alive(pid));
  assert.ok(c.shown > before);
  assert.deepEqual(c.own, { hub: null, node: null });
  // The page doesn't load, and nobody comes back.
  await c.reconnectIfStill(c.shown);
  assert.equal(c.state.page.title, "The hub stopped");
  assert.deepEqual(c.own, { hub: null, node: null });
  assert.equal((await probe(m.url, null)).status, "down");
});

test("a node that ended is started again with the next recovery, beside the same hub", async (t) => {
  const m = await machine(t);
  const c = m.app();
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  process.kill(node.pid, "SIGKILL");
  await until("the app hears of it", () => !c.own.node);
  await c.reconnectIfStill(c.shown);
  assert.ok(c.state.url);
  assert.equal(c.own.hub, hub);
  assert.ok(c.own.node.pid !== node.pid && alive(c.own.node.pid));
});

test("a taken-over hub that ends is noticed", async (t) => {
  const m = await machine(t);
  const pid = await m.otherHub();
  const c = m.app();
  fs.writeFileSync(path.join(c.dir, "running.json"), JSON.stringify({ hub: { pid, started: startedAt(pid) } }));
  await c.connect();
  const { node } = c.own;
  process.kill(pid, "SIGKILL");
  await until("the page", () => c.state.page?.title === "The hub stopped");
  assert.ok(node.ended);
  assert.deepEqual(c.own, { hub: null, node: null });
});

test("a node that an earlier run left without its hub is stopped", async (t) => {
  const m = await machine(t);
  const first = m.app();
  await first.connect({ repo: m.repo });
  const { hub, node } = first.own;
  const noted = fs.readFileSync(path.join(first.dir, "running.json"));
  const second = m.app();
  fs.writeFileSync(path.join(second.dir, "running.json"), noted);
  // The first app is gone as after a crash, and its hub too.
  first.close = () => {};
  first.own = { hub: null, node: null };
  process.kill(hub.pid, "SIGKILL");
  await hub.exit;
  await second.connect({ repo: m.repo });
  assert.ok(second.state.url);
  assert.ok(node.ended, "the old node is gone");
  assert.notEqual(second.own.node.pid, node.pid);
});

test("a node that doesn't end is made to, before another starts", async (t) => {
  const m = await machine(t);
  const c = m.app({ patience: { ending: 300, crash: 0 } });
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  process.kill(node.pid, "SIGSTOP");
  fs.writeFileSync(path.join(process.env.GITTEM_HOME, "hub.token"), "gt_another");
  process.kill(hub.pid, "SIGKILL");
  await until("a hub with the new token", () => c.state.url?.endsWith("gt_another"));
  assert.ok(node.ended);
  assert.ok(alive(c.own.node.pid));
});

test("two apps that start at once share one hub", async (t) => {
  const m = await machine(t);
  const [a, b] = [m.app(), m.app()];
  await Promise.all([a.connect({ repo: m.repo }), b.connect({ repo: m.repo })]);
  assert.equal(a.state.info?.pid, b.state.info?.pid);
  assert.equal([a, b].filter((c) => c.own.hub).length, 1);
});

test("a hub that is busy is left alone", async (t) => {
  const m = await machine(t);
  const c = m.app();
  await c.connect({ repo: m.repo });
  const { hub } = c.own;
  process.kill(hub.pid, "SIGSTOP");
  await c.connect();
  assert.match(c.state.page.text, /doesn't answer/);
  process.kill(hub.pid, "SIGCONT");
  await c.connect();
  assert.ok(c.state.url);
  assert.equal(c.own.hub, hub);
});

test("quitting during a start starts nothing", async (t) => {
  const m = await machine(t);
  let shell;
  const c = m.app({ env: () => new Promise((r) => (shell = r)) });
  const connecting = c.connect({ repo: m.repo });
  await until("the shell is asked", () => shell);
  c.close();
  shell({ ...process.env });
  await connecting;
  assert.deepEqual(c.own, { hub: null, node: null });
  assert.equal((await probe(m.url, null)).status, "down");
});

test("a hub that can't start is reported with its last lines", async (t) => {
  const m = await machine(t);
  const c = m.app({ mode: "fail" });
  await c.connect({ repo: m.repo });
  assert.match(c.state.page.text, /didn't start: it ended with code 1/);
  assert.match(c.state.page.details, /something is wrong here/);
  assert.deepEqual(c.own, { hub: null, node: null });
});

test("another program on the port is named, and doesn't get the token", async (t) => {
  const m = await machine(t);
  fs.writeFileSync(path.join(process.env.GITTEM_HOME, "hub.token"), "gt_secret");
  const asked = [];
  const server = http.createServer((req, res) => {
    asked.push(req.headers.authorization);
    res.end("hello");
  });
  await new Promise((r) => server.listen(m.port, "127.0.0.1", r));
  t.after(() => server.close());
  const c = m.app();
  await c.connect({ repo: m.repo });
  assert.match(c.state.page.text, /isn't a gittem hub/);
  assert.ok(asked.length && asked.every((a) => a === undefined));
});

test("it works, and stops what it runs, when it can't note anything", async (t) => {
  const m = await machine(t);
  const c = m.app();
  fs.mkdirSync(path.join(c.dir, "running.json"));
  await c.connect({ repo: m.repo });
  const { hub, node } = c.own;
  assert.ok(c.state.url);
  c.close();
  await until("both end", () => hub.ended && node.ended);
});
