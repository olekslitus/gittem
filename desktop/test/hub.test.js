const assert = require("node:assert/strict");
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const hub = require("../src/hub");
const pages = require("../src/pages");

const top = fs.mkdtempSync(path.join(os.tmpdir(), "gittem-hub-"));
const tmp = () => fs.mkdtempSync(path.join(top, "t-"));
after(() => fs.rmSync(top, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }));

/** A server on a free port for one test. */
async function serve(t, answer) {
  const server = http.createServer(answer);
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  t.after(() => {
    server.closeAllConnections();
    server.close();
  });
  return `http://127.0.0.1:${server.address().port}`;
}

const json = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};

test("the token and projects come from GITTEM_HOME when it is set", () => {
  const home = tmp();
  fs.writeFileSync(path.join(home, "hub.token"), "gt_abc\n");
  const projects = [{ path: "/no/such/folder" }, { path: home }];
  fs.writeFileSync(path.join(home, "hub-projects.json"), JSON.stringify({ projects }));
  const env = { GITTEM_HOME: home };
  assert.equal(hub.readToken(env), "gt_abc");
  assert.equal(hub.readToken({ ...env, GITTEM_TOKEN: "other" }), "other");
  assert.equal(hub.knownProject(env), home);
  assert.equal(hub.readToken({ GITTEM_HOME: tmp() }), null);
  assert.equal(hub.knownProject({ GITTEM_HOME: tmp() }), null);
});

test("what answers on the port is told apart", async (t) => {
  const real = await serve(t, (req, res) =>
    req.headers.authorization === "Bearer good"
      ? json(res, 200, { version: "0.2.0", pid: 7 })
      : json(res, 401, { error: "missing or invalid token" }),
  );
  assert.deepEqual(await hub.probe(real, "good"), { status: "up", info: { version: "0.2.0", pid: 7 }, token: "good" });
  assert.equal((await hub.probe(real, "bad")).status, "auth");
  assert.equal((await hub.probe(real, null)).status, "auth");

  const web = await serve(t, (_req, res) => res.end("<h1>hello</h1>"));
  assert.equal((await hub.probe(web, "good")).status, "other");
  const silent = await serve(t, () => {});
  assert.equal((await hub.probe(silent, "good", 200)).status, "silent");
  const gone = http.createServer();
  await new Promise((r) => gone.listen(0, "127.0.0.1", r));
  const { port } = gone.address();
  await new Promise((r) => gone.close(r));
  assert.equal((await hub.probe(`http://127.0.0.1:${port}`, "good")).status, "down");
});

test("a folder is added to the hub, or found when it is there already", async (t) => {
  const dir = fs.realpathSync(tmp());
  let status = 201;
  const url = await serve(t, (req, res) => {
    if (req.method === "GET") return json(res, 200, { projects: [{ id: "mine", path: dir }] });
    json(res, status, status === 201 ? { id: "new" } : { error: "your home folder can't be a project" });
  });
  const add = (projects) => hub.addProject({ url, token: "t", info: { projects } }, dir);
  assert.equal(await add([{ id: "known", path: dir }]), "known");
  assert.equal(await add([]), "new");
  status = 409;
  assert.equal(await add([]), "mine");
  status = 400;
  await assert.rejects(add([]), /home folder/);
});

test("what a hub said is shown without colors and its token, from a log that is private", async () => {
  const home = tmp();
  fs.writeFileSync(path.join(home, "hub.token"), "my-own-token");
  const log = path.join(home, "logs", "hub.log");
  const env = { GITTEM_HOME: home };
  await new hub.Child("/bin/sh", ["-c", "echo an earlier run"], { log, env }).exit;
  const script = "printf '\\033[31maddress in use\\033[0m ?token=my-own-token\\n' >&2; exit 1";
  const child = new hub.Child("/bin/sh", ["-c", script], { log, env });
  assert.equal((await child.exit).code, 1);
  assert.equal(child.lastLines(), "address in use ?token=<token>");
  assert.equal(fs.statSync(log).mode & 0o777, 0o600);
  const missing = new hub.Child("/no/such/gm", [], { log, env });
  await assert.rejects(hub.waitForHub("http://127.0.0.1:1", missing, 5000), /ENOENT/);
});

test("a process is known by its id, when it started, and what it is", async () => {
  const gm = path.join(tmp(), "gm");
  fs.writeFileSync(gm, "#!/bin/sh\nsleep 20 & wait\n", { mode: 0o755 });
  const child = new hub.Child(gm, ["hub", "--listen", "x"], { log: path.join(tmp(), "hub.log"), env: process.env });
  const { noted } = child;
  assert.ok(noted.started);
  await hub.sleep(200);
  assert.ok(hub.isSame(noted, "hub"));
  assert.ok(!hub.isSame(noted, "node"));
  assert.ok(!hub.isSame({ ...noted, started: "another time" }, "hub"));
  assert.ok(!hub.isSame({ pid: child.pid }, "hub"));
  assert.ok(!hub.isSame({ pid: process.pid, started: hub.startedAt(process.pid) }, "hub"));
  const adopted = new hub.Adopted(noted, "hub");
  adopted.signal("SIGTERM");
  await adopted.exit;
  assert.equal((await child.exit).signal, "SIGTERM");
  assert.ok(!hub.isSame(noted, "hub"));
});

test("the app's pages escape what they show and name their actions", () => {
  const html = pages.page({ title: "a < b", text: "x", details: "<script>", actions: [["retry", "Again & again"]] });
  assert.match(html, /a &lt; b/);
  assert.ok(!html.includes("<script>"));
  assert.match(html, /href="gittem-app:retry">Again &amp; again</);
  assert.equal(pages.action("gittem-app:retry"), "retry");
  assert.equal(pages.action("https://x/gittem-app:retry"), null);
});
