// The hub on this machine: finding one that runs, starting one, and stopping what was started.

const { execFileSync, spawn } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MAX_LOG = 5 << 20;

/** gittem's data folder, as gm finds it. */
function dataDir(env = process.env) {
  return env.GITTEM_HOME || path.join(os.homedir(), ".gittem");
}

function readToken(env = process.env) {
  if (env.GITTEM_TOKEN) return env.GITTEM_TOKEN.trim();
  try {
    return fs.readFileSync(path.join(dataDir(env), "hub.token"), "utf8").trim() || null;
  } catch {
    return null;
  }
}

/** The first project a hub here knew that still exists, for an app that wasn't told of any. */
function knownProject(env = process.env) {
  try {
    const { projects } = JSON.parse(fs.readFileSync(path.join(dataDir(env), "hub-projects.json"), "utf8"));
    return projects.map((p) => p.path).find((p) => fs.existsSync(p)) ?? null;
  } catch {
    return null;
  }
}

/**
 * What answers at `url`:
 * - `up`, with what the hub says about itself (`info`)
 * - `auth`: a hub that has another token
 * - `other`: another program
 * - `silent`: something took the connection and didn't answer in time
 * - `down`: nothing
 */
async function probe(url, token, ms = 2000) {
  let res;
  try {
    res = await fetch(`${url}/api/hub`, {
      headers: token ? { authorization: `Bearer ${token}` } : {},
      redirect: "manual",
      signal: AbortSignal.timeout(ms),
    });
  } catch (e) {
    if (e?.name === "TimeoutError") return { status: "silent" };
    const code = e?.cause?.code;
    return { status: code === "ECONNREFUSED" || code === "ECONNRESET" ? "down" : "other" };
  }
  const body = await res.json().catch(() => null);
  if (res.ok && body?.version) return { status: "up", info: body };
  if (res.status === 401 && body?.error) return { status: "auth" };
  return { status: "other" };
}

/** Probes again while a busy machine keeps a hub from answering: starting a second one wouldn't help. */
async function probePatiently(url, token, ms = 15_000) {
  const end = Date.now() + ms;
  for (;;) {
    const p = await probe(url, token);
    if (p.status !== "silent" || Date.now() > end) return p;
  }
}

/** Adds a folder to the hub's projects; returns the project's id. */
async function addProject(url, token, folder) {
  const headers = { authorization: `Bearer ${token}`, "content-type": "application/json" };
  const res = await fetch(`${url}/api/projects`, {
    method: "POST",
    headers,
    body: JSON.stringify({ path: folder }),
    signal: AbortSignal.timeout(15_000),
  });
  const body = await res.json().catch(() => ({}));
  if (res.ok) return body.id;
  if (res.status !== 409) throw new Error(body.error || `The hub answered ${res.status} for ${folder}.`);
  // Already one: find it, by the path the hub has for it (links resolved).
  const real = fs.realpathSync(folder);
  const { projects } = await (await fetch(`${url}/api/projects`, { headers })).json();
  return projects.find((p) => p.path === real)?.id;
}

/** A gm process this app runs, with its output in a log file. */
class Child {
  constructor(gm, args, { log, env }) {
    fs.mkdirSync(path.dirname(log), { recursive: true });
    try {
      if (fs.statSync(log).size > MAX_LOG) fs.renameSync(log, `${log}.old`);
    } catch {}
    const fd = fs.openSync(log, "a", 0o600);
    fs.fchmodSync(fd, 0o600); // one an earlier version made is readable by others
    this.log = log;
    this.from = fs.fstatSync(fd).size;
    this.startedAt = Date.now();
    this.proc = spawn(gm, args, { stdio: ["ignore", fd, fd], env });
    fs.closeSync(fd);
    /** Set once it has ended: `{ code, signal, error }`. */
    this.ended = null;
    this.exit = new Promise((resolve) => {
      const end = (e) => {
        this.ended ??= e;
        resolve(this.ended);
      };
      this.proc.on("error", (error) => end({ error: error.message }));
      this.proc.on("exit", (code, signal) => end({ code, signal }));
    });
  }

  get pid() {
    return this.proc.pid;
  }

  /** What it last said, without the colors, and without the token, which gm 0.1 logged. */
  lastLines(n = 8) {
    try {
      const text = fs.readFileSync(this.log).subarray(this.from).toString("utf8");
      // eslint-disable-next-line no-control-regex
      const plain = text.replace(/\x1b\[[0-9;]*m/g, "").replace(/gt_[0-9a-f]+/g, "gt_…");
      return plain.trimEnd().split("\n").slice(-n).join("\n").trim();
    } catch {
      return "";
    }
  }
}

/** Waits until the hub `child` runs answers itself: one that is still ending may hold the port. */
async function waitForHub(url, child, ms = 60_000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (child.ended) {
      const { error, code, signal } = child.ended;
      const why = error || `it ended with ${signal ?? `code ${code}`}`;
      throw Object.assign(new Error(`The hub didn't start: ${why}.`), { details: child.lastLines() });
    }
    const token = readToken();
    const p = token ? await probe(url, token) : { status: "down" };
    // gm 0.1 doesn't say its process.
    if (p.status === "up" && (p.info.pid ?? child.pid) === child.pid) return { token, info: p.info };
    await sleep(200);
  }
  throw Object.assign(new Error(`The hub didn't answer on ${url} within ${ms / 1000} s.`), {
    details: child.lastLines(),
  });
}

/** Whether process `pid` is a `gm <what>`, so that no other program that got the id is stopped. */
function isGm(pid, what) {
  if (!pid) return false;
  try {
    const c = execFileSync("ps", ["-o", "command=", "-p", String(pid)], { encoding: "utf8" });
    return new RegExp(`(^|/)(gm|gittem) ${what}( |$)`, "m").test(c.trim());
  } catch {
    return false;
  }
}

function stop(pid, what) {
  if (!isGm(pid, what)) return;
  try {
    process.kill(pid, "SIGTERM");
  } catch {}
}

module.exports = {
  Child,
  addProject,
  dataDir,
  isGm,
  knownProject,
  probe,
  probePatiently,
  readToken,
  sleep,
  stop,
  waitForHub,
};
