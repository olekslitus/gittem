// Starts the app the way a person does, in folders and on a port of its own, and checks what they
// would see: the first page, the hub, the GUI in the window, and that quitting leaves nothing.
//
//   node scripts/smoke.js --open /Applications/gittem.app         macOS, through Launch Services
//   node scripts/smoke.js --out shots -- gittem-desktop           Linux, with a launcher's environment
//   GITTEM_GM=../target/release/gm node scripts/smoke.js -- $(node -p 'require("electron")') .
//
// --version X also checks that the app's gm is version X, or a later build of it. --sandbox on
// fails when Chromium runs without its sandbox (Linux). --out keeps screenshots and logs there.
// --only <text> runs the steps with that in their name. --gm <path> is where the app's gm must run from.
// No packages: it needs Node.js, git, and on Linux xwininfo.

const assert = require("node:assert/strict");
const { execFileSync, spawn } = require("node:child_process");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { parseArgs } = require("node:util");
const { joinPaths, usualDirs, which } = require("../src/env");
const { Adopted, isGm, isSame, probe, sleep } = require("../src/hub");

const { values: opt, positionals: command } = parseArgs({
  allowPositionals: true,
  options: { open: { type: "string" }, gm: { type: "string" }, only: { type: "string", default: "" }, out: { type: "string" }, sandbox: { type: "string" }, version: { type: "string" } },
});
assert.ok(opt.open || command.length, "say what to start: --open <app>, or -- <command>");

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gittem-smoke-"));
const out = path.resolve(opt.out ?? path.join(dir, "out"));
const home = path.join(dir, "home");
const userData = path.join(dir, "app");
const repo = path.join(fs.realpathSync(dir), "first-repo");
const tools = path.join(dir, "tools");
for (const d of [out, home, userData, repo, tools]) fs.mkdirSync(d, { recursive: true });

// A login shell whose profile adds a folder with an agent, as nvm's or Homebrew's lines do: an app
// that is opened from a launcher only finds the agent by asking the shell.
const exe = (file, text) => fs.writeFileSync(file, text, { mode: 0o755 });
exe(path.join(tools, "goose"), "#!/bin/sh\n");
const shell = path.join(dir, "shell");
const asked = path.join(dir, "shell-was-asked");
exe(shell, `#!/bin/sh\ntouch "${asked}"\necho "a line the profile prints"\nexport PATH="${tools}:$PATH"\nexec /bin/sh "$3" "$4"\n`);
/** Development runs take PATH from the terminal. */
const packaged = !process.env.GITTEM_GM;

async function freePort() {
  const s = net.createServer();
  await new Promise((r) => s.listen(0, "127.0.0.1", r));
  const { port } = s.address();
  await new Promise((r) => s.close(r));
  return port;
}

async function until(what, ms, check) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try {
      const v = await check();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(250);
  }
  throw new Error(`not within ${ms / 1000} s: ${what}${last ? ` (${last.message})` : ""}`);
}

/** One DevTools question to the app's window. */
async function ask(devtools, method, params = {}) {
  const pages = await (await fetch(`http://127.0.0.1:${devtools}/json/list`)).json();
  const page = pages.find((p) => p.type === "page");
  if (!page) throw new Error("no window");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  try {
    return await new Promise((resolve, reject) => {
      ws.onerror = () => reject(new Error("the window's DevTools didn't answer"));
      ws.onclose = () => reject(new Error("closed"));
      ws.onopen = () => ws.send(JSON.stringify({ id: 1, method, params }));
      ws.onmessage = (m) => {
        const r = JSON.parse(m.data);
        if (r.id === 1) (r.error ? reject(new Error(r.error.message)) : resolve(r.result));
      };
      setTimeout(() => reject(new Error(`${method} took too long`)), 10_000).unref();
    });
  } finally {
    ws.close();
  }
}

/** The app's main process, by the port it was given. */
function appPid(devtools) {
  const all = execFileSync("ps", ["-axww", "-o", "pid=,args="], { encoding: "utf8" }).split("\n");
  const ours = all.map((l) => l.trim()).filter((l) => l.includes(`--remote-debugging-port=${devtools}`));
  // Not its helpers, nor what started it: `open`, or the AppImage around it.
  const [main, ...more] = ours.filter((l) => !/--type=|^\d+ (\S*\/)?open |\.AppImage /.test(l));
  assert.ok(main && !more.length, `one main process, in:\n${ours.join("\n")}`);
  return Number.parseInt(main, 10);
}

async function evaluate(devtools, expression) {
  const r = await ask(devtools, "Runtime.evaluate", { expression, returnByValue: true });
  if (r.exceptionDetails) throw new Error(`in the page: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
}

/** Signals one process. 0 and below would be whole groups, this script's own among them. */
function signal(pid, name) {
  assert.ok(Number.isSafeInteger(pid) && pid > 1, `a process id, not ${pid}`);
  process.kill(pid, name);
}

async function shot(devtools, name) {
  const { data } = await ask(devtools, "Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(out, `${name}.png`), Buffer.from(data, "base64"));
}

/** Quits what a failed step left open. */
const apps = new Set();

/** Starts the app; returns how to talk to its window and how to quit it. */
async function launch(port) {
  const devtools = await freePort();
  const env = { GITTEM_HOME: home, GITTEM_USER_DATA: userData, GITTEM_PORT: String(port), SHELL: shell };
  if (process.env.GITTEM_GM) env.GITTEM_GM = path.resolve(process.env.GITTEM_GM);
  const args = [`--remote-debugging-port=${devtools}`];
  let ended;
  if (opt.open) {
    const vars = Object.entries(env).flatMap(([k, v]) => ["--env", `${k}=${v}`]);
    // -W: until the app quits.
    const p = spawn("open", ["-n", "-W", ...vars, path.resolve(opt.open), "--args", ...args], { stdio: "inherit" });
    ended = new Promise((r) => p.on("exit", r));
  } else {
    // What a desktop's launcher passes on, and not what this shell has.
    const keep = ["HOME", "USER", "LANG", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];
    for (const k of keep) if (process.env[k]) env[k] = process.env[k];
    env.PATH = "/usr/local/bin:/usr/bin:/bin";
    const p = spawn(command[0], [...command.slice(1), ...args], { stdio: "inherit", env });
    ended = new Promise((r) => p.on("exit", r));
  }
  const app = {
    devtools,
    quit: async () => {
      let over = false;
      ended.then(() => (over = true));
      // A signal is the app's own quit, as ⌘Q and the menu are. DevTools' Browser.close isn't: it
      // doesn't wait for a page that hangs.
      const pid = appPid(devtools);
      const sent = Date.now();
      signal(pid, "SIGTERM");
      await until("the app quits after it was asked", 20_000, () => over);
      apps.delete(app);
      // Far less than Electron waits for a page, and enough for a busy machine.
      assert.ok(Date.now() - sent < 8000, `quitting took ${Date.now() - sent} ms`);
      console.log(`  quit in ${Date.now() - sent} ms`);
    },
  };
  app.ended = ended;
  apps.add(app);
  return app;
}

/** The processes the app says it runs. */
const notes = [];
const running = () => {
  const noted = JSON.parse(fs.readFileSync(path.join(userData, "running.json"), "utf8"));
  notes.push(noted); // to stop them at the end, should a step fail before the app does
  return { hub: noted.hub?.pid, node: noted.node?.pid };
};
const heading = (app) => evaluate(app.devtools, "document.querySelector('h1')?.textContent");
/** Presses a button on one of the app's own pages. */
const press = (app, action) => evaluate(app.devtools, `document.querySelector('a[href="gittem-app:${action}"]').click()`);

const token = () => fs.readFileSync(path.join(home, "hub.token"), "utf8").trim();
const get = async (port, route) =>
  (await fetch(`http://127.0.0.1:${port}${route}`, { headers: { authorization: `Bearer ${token()}` } })).json();

function ps(pid, field) {
  try {
    return execFileSync("ps", ["-o", `${field}=`, "-p", String(pid)], { encoding: "utf8" }).trim();
  } catch {
    return "";
  }
}

/** What the system says of the app's window and processes (Linux). */
function checkLinux() {
  const all = execFileSync("ps", ["-ewwo", "pid=,args="], { encoding: "utf8" }).split("\n").map((l) => l.trim());
  const renderers = all.filter((l) => l.includes("--type=renderer") && l.includes(userData));
  assert.ok(renderers.length, "the window's process is listed");
  // What the system says of the process: its system calls are filtered, and it sees process ids of
  // its own (a second number). The flag alone would only say what Chromium was told.
  const confined = renderers.every((l) => {
    const status = fs.readFileSync(`/proc/${Number.parseInt(l, 10)}/status`, "utf8");
    return /^Seccomp:\s+2$/m.test(status) && /^NSpid:\s+\d+\s+\d+/m.test(status) && !l.includes("--no-sandbox");
  });
  console.log(`  Chromium's sandbox: ${confined ? "on" : "off"}`);
  if (opt.sandbox === "on") assert.ok(confined, `the page's process is confined:\n${renderers.join("\n")}`);
  const windows = execFileSync("xwininfo", ["-root", "-tree"], { encoding: "utf8" });
  // As in the .desktop file, so that the desktop knows whose window it is.
  assert.match(windows, /\("gittem-desktop" "gittem-desktop"\)/, `the window's class, in:\n${windows}`);
}

/**
 * macOS draws the three window buttons over the page (`trafficLightPosition` in main.js). Nothing of
 * the page may be clickable under them, and the window has to be draggable there.
 */
async function checkWindowButtons(app) {
  const found = await evaluate(
    app.devtools,
    `JSON.stringify([24, 44, 64].map((x) => {
      const at = document.elementFromPoint(x, 32);
      const clickable = at.closest("a, button, input, select, textarea, [role=button]");
      let drags = at;
      while (drags && !["drag", "no-drag"].includes(getComputedStyle(drags).webkitAppRegion)) drags = drags.parentElement;
      return { x, clickable: clickable?.outerHTML.slice(0, 120) ?? null, region: drags && getComputedStyle(drags).webkitAppRegion };
    }))`,
  );
  for (const at of JSON.parse(found)) {
    assert.equal(at.clickable, null, `nothing to click under the window buttons: ${found}`);
    assert.equal(at.region, "drag", `the window can be dragged by its buttons' row: ${found}`);
  }
}

/** The GUI is in the window: a heading that the page's own scripts rendered. */
const guiLoaded = (port, app) =>
  until("the GUI in the window", 60_000, async () => {
    const at = await evaluate(app.devtools, "location.origin");
    return at === `http://127.0.0.1:${port}` && evaluate(app.devtools, "document.querySelector('main h1')?.textContent");
  });

/** As if this repository had been chosen before. */
const choose = () => fs.writeFileSync(path.join(userData, "config.json"), JSON.stringify({ repo }));

const STEPS = {
  async "the first start asks for a repository"(port) {
    const app = await launch(port);
    const title = await until("the first page", 60_000, () => heading(app));
    await shot(app.devtools, "1-first-start");
    assert.equal(title, "Choose a repository");
    assert.equal((await probe(`http://127.0.0.1:${port}`, null)).status, "down", "no hub yet");
    await app.quit();
  },

  async "with a repository, the hub runs and its GUI is in the window"(port) {
    choose();
    const app = await launch(port);
    await guiLoaded(port, app);
    await sleep(1000);
    await shot(app.devtools, "2-gui");
    if (process.platform === "darwin") await checkWindowButtons(app);

    const info = await get(port, "/api/hub");
    assert.ok(info.projects.some((p) => p.path === repo), "the repository is a project");
    if (opt.version) assert.equal(info.version.split("-")[0], opt.version.split("-")[0], "the hub's version");
    const program = ps(running().hub, "command");
    const gm = process.env.GITTEM_GM ?? opt.gm;
    if (gm) assert.ok(program.startsWith(`${path.resolve(gm)} hub `), `the hub is ${gm}, not: ${program}`);
    const nodes = await until("this machine as a node", 20_000, async () => {
      const list = await get(port, "/api/nodes");
      return list.some((n) => n.workdir === repo) && list;
    });
    if (packaged) {
      assert.ok(fs.existsSync(asked), "the login shell was asked for its PATH");
      const without = which("goose", joinPaths("/usr/bin:/bin:/usr/sbin:/sbin", usualDirs()));
      assert.ok(!without, `this test needs a machine without ${without}`);
      const { agents } = nodes.find((n) => n.workdir === repo);
      assert.ok(agents.includes("goose"), `the agent on the shell's PATH is found; found: ${agents.join(", ") || "none"}`);
      if (process.platform === "linux") checkLinux();
    }

    const run = running();
    console.log(`  hub ${info.version}: ${ps(run.hub, "command")}`);
    assert.ok(isGm(run.hub, "hub") && isGm(run.node, "node"), "hub and node run");
    assert.ok(fs.existsSync(path.join(userData, "logs", "hub.log")), "the hub's log is in the logs folder");
    await app.quit();
    await until("quitting stops the hub and the node", 15_000, () => !isGm(run.hub, "hub") && !isGm(run.node, "node"));
  },

  async "a hub that runs already is used, and left running"(port) {
    const gm = process.env.SMOKE_GM ?? process.env.GITTEM_GM;
    if (!gm) return "skipped: set SMOKE_GM to a gm that runs without the app";
    const log = fs.openSync(path.join(out, "own-hub.log"), "a");
    const env = { ...process.env, GITTEM_HOME: home };
    const own = spawn(gm, ["hub", "--listen", `127.0.0.1:${port}`], { env, stdio: ["ignore", log, log] });
    try {
      const { started_at } = await until("a hub of our own", 30_000, () => get(port, "/api/hub"));
      const app = await launch(port);
      await guiLoaded(port, app);
      await app.quit();
      await sleep(1000);
      assert.equal((await get(port, "/api/hub")).started_at, started_at, "the same hub still runs");
    } finally {
      own.kill();
    }
  },

  async "another program on the port is named, and a button tries again"(port) {
    choose();
    const server = require("node:http").createServer((_q, r) => r.end("hello"));
    await new Promise((r) => server.listen(port, "127.0.0.1", r));
    const app = await launch(port);
    try {
      const text = await until("the page", 60_000, () => evaluate(app.devtools, "document.querySelector('p')?.textContent"));
      await shot(app.devtools, "3-port-taken");
      assert.match(text, /taken by something that isn't a gittem hub/);
    } finally {
      server.closeAllConnections();
      await new Promise((r) => server.close(r));
    }
    await press(app, "retry");
    await guiLoaded(port, app);

    signal(running().hub, "SIGKILL");
    await until("a hub that dies is reported", 30_000, async () => (await heading(app)) === "The hub stopped");
    await shot(app.devtools, "4-hub-stopped");
    await press(app, "retry");
    await guiLoaded(port, app);
    await app.quit();
  },

  async "a page that hangs doesn't keep the app from quitting"(port) {
    choose();
    const app = await launch(port);
    await guiLoaded(port, app);
    const { hub, node } = running();
    await evaluate(app.devtools, "void setTimeout(() => { for (;;); }, 100)");
    // Only silence counts: an error would say that there is no page, not that it hangs.
    const answers = () => Promise.race([evaluate(app.devtools, "1"), sleep(3000).then(() => 0)]);
    await until("the page hangs", 30_000, async () => !(await answers()));
    await app.quit();
    await until("the hub and the node end", 15_000, () => !isGm(hub, "hub") && !isGm(node, "node"));
  },

  async "a hub that a crash of the app left is taken over"(port) {
    choose();
    const crashed = await launch(port);
    await guiLoaded(port, crashed);
    const { hub } = running();
    signal(appPid(crashed.devtools), "SIGKILL");
    await until("the app is gone", 10_000, () => Promise.race([crashed.ended.then(() => true), sleep(50)]));
    apps.delete(crashed);
    assert.ok(isGm(hub, "hub"), "the hub outlives the app");
    const app = await launch(port);
    await guiLoaded(port, app);
    assert.equal(running().hub, hub, "no second hub");
    await app.quit();
    await until("quitting stops it", 15_000, () => !isGm(hub, "hub"));
  },
};

(async () => {
  const git = (...a) => execFileSync("git", ["-C", repo, "-c", "user.name=Ann", "-c", "user.email=ann@example.com", ...a]);
  fs.writeFileSync(path.join(repo, "greet.py"), "def greet(name):\n    return f'hello {name}'\n");
  git("init", "-q");
  git("add", ".");
  git("commit", "-qm", "feat: greet");

  const steps = Object.entries(STEPS).filter(([n]) => n.includes(opt.only));
  assert.ok(steps.length, `no step has "${opt.only}" in its name`);
  for (const [name, step] of steps) {
    console.log(`- ${name}`);
    const note = await step(await freePort());
    console.log(`  ${note ?? "ok"}`);
  }
  console.log("The app works.");
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(async () => {
    for (const app of apps) await app.quit().catch((e) => console.error(`still to quit: ${e.message}`));
    // What a failed step left, known by its id and when it started.
    try {
      running();
    } catch {} // it never got as far as running anything
    for (const noted of notes) {
      for (const what of ["node", "hub"]) {
        if (!isSame(noted[what], what)) continue;
        const left = new Adopted(noted[what], what);
        left.signal("SIGTERM");
        if (!(await Promise.race([left.exit.then(() => true), sleep(8000)]))) left.signal("SIGKILL");
      }
    }
    const logs = path.join(userData, "logs");
    if (fs.existsSync(logs)) fs.cpSync(logs, path.join(out, "logs"), { recursive: true });
    if (opt.out || !process.exitCode) fs.rmSync(dir, { recursive: true, force: true });
    if (opt.out || process.exitCode) console.log(`Screenshots and logs: ${out}`);
    process.exit();
  });
