// The hub on this machine: telling what answers on its port, and the gm processes the app runs.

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

// ---------- what answers on the port ----------

async function ask(url, token, ms) {
  const res = await fetch(`${url}/api/hub`, {
    headers: token ? { authorization: `Bearer ${token}` } : {},
    redirect: "manual",
    signal: AbortSignal.timeout(ms),
  });
  return { status: res.status, body: await res.json().catch(() => null) };
}

/**
 * What answers at `url`:
 * - `up`, with what the hub says about itself (`info`) and the `token` it took
 * - `auth`: a hub that has another token
 * - `other`: another program
 * - `silent`: something took the connection and didn't answer, as a busy hub or one that is ending
 * - `down`: nothing
 *
 * It asks without the token first: another program on the port has no business with it.
 */
async function probe(url, token, ms = 2000) {
  try {
    const first = await ask(url, null, ms);
    if (first.status !== 401 || !/token/.test(first.body?.error)) return { status: "other" };
    if (!token) return { status: "auth" };
    const { status, body } = await ask(url, token, ms);
    if (status === 200 && body?.version) return { status: "up", info: body, token };
    return { status: status === 401 ? "auth" : "silent" };
  } catch (e) {
    const code = e?.cause?.code;
    if (code === "ECONNREFUSED") return { status: "down" };
    const cut = e?.name === "TimeoutError" || code === "ECONNRESET" || code === "UND_ERR_SOCKET";
    return { status: cut ? "silent" : "other" };
  }
}

/** Probes again while it is `silent`: starting a second hub beside a busy one wouldn't help. */
async function probePatiently(url, env, ms = 15_000) {
  const end = Date.now() + ms;
  for (;;) {
    const p = await probe(url, readToken(env));
    if (p.status !== "silent" || Date.now() > end) return p;
    await sleep(200);
  }
}

/** The id of the project at `folder`, which is added to the hub when it isn't one yet. */
async function addProject({ url, token, info }, folder) {
  const real = fs.realpathSync.native(folder);
  const known = (list) => list?.find((p) => p.path === real)?.id;
  const id = known(info.projects);
  if (id) return id;
  const headers = { authorization: `Bearer ${token}`, "content-type": "application/json" };
  const call = async (options) => {
    const signal = AbortSignal.timeout(15_000);
    const res = await fetch(`${url}/api/projects`, { headers, redirect: "manual", signal, ...options });
    return { res, body: await res.json().catch(() => ({})) };
  };
  const { res, body } = await call({ method: "POST", body: JSON.stringify({ path: real }) });
  if (res.ok) return body.id;
  if (res.status === 409) return known((await call({})).body.projects);
  throw new Error(body.error || `The hub answered ${res.status} for ${folder}.`);
}

// ---------- processes ----------

/**
 * When process `pid` started, or null when there is none. With the id it names one process: an id
 * alone is given to another once its process is gone. It stays when a hub replaces itself.
 */
function startedAt(pid) {
  if (!pid) return null;
  try {
    if (process.platform === "linux") {
      // Ticks since this boot: the 22nd field, the 20th after the name, which can hold spaces.
      const stat = fs.readFileSync(`/proc/${pid}/stat`, "utf8");
      const ticks = stat.slice(stat.lastIndexOf(")") + 2).split(" ")[19];
      return `${fs.readFileSync("/proc/sys/kernel/random/boot_id", "utf8").trim()}:${ticks}`;
    }
    const env = { ...process.env, LC_ALL: "C", TZ: "UTC" };
    return execFileSync("/bin/ps", ["-o", "lstart=", "-p", String(pid)], { encoding: "utf8", env }).trim() || null;
  } catch {
    return null;
  }
}

/** The program and arguments of process `pid`, or "". */
function commandOf(pid) {
  if (!pid) return "";
  try {
    const command =
      process.platform === "linux"
        ? fs.readFileSync(`/proc/${pid}/cmdline`, "utf8").replaceAll("\0", " ")
        : execFileSync("/bin/ps", ["-ww", "-o", "command=", "-p", String(pid)], { encoding: "utf8" });
    return command.trim();
  } catch {
    return "";
  }
}

/** Whether process `pid` is a `gm <what>`. */
const isGm = (pid, what) => new RegExp(`(^|/)(gm|gittem) ${what}( |$)`, "m").test(commandOf(pid));

/** What names one process for good, and the command it runs: see `isSame` and `isSuccessor`. */
const note = (pid) => ({ pid, started: startedAt(pid), command: commandOf(pid) });

/** Whether the process noted as `{ pid, started }` still runs, and is a `gm <what>`. */
const isSame = (noted, what) => !!noted?.started && startedAt(noted.pid) === noted.started && isGm(noted.pid, what);

/**
 * Whether process `pid` goes on for the one noted. On macOS a hub that starts anew (`gm hub
 * restart`, or after taking too much memory) is a new process with the same command. That names the
 * gm inside the app, the port and the repository, so nobody else's hub has it.
 */
const isSuccessor = (noted, pid) => !!noted?.command && noted.pid !== pid && commandOf(pid) === noted.command;

/** A gm process this app runs: one it started, with its output in a log file. */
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
    this.since = Date.now();
    this.env = env;
    this.proc = spawn(gm, args, { stdio: ["ignore", fd, fd], env });
    fs.closeSync(fd);
    this.pid = this.proc.pid;
    this.noted = note(this.pid);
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

  /** Node.js knows when a child of its own has ended, and then signals nobody. */
  signal(name) {
    this.proc.kill(name);
  }

  /** What it last said, without the colors and the hub's token. */
  lastLines(n = 8) {
    try {
      const token = readToken(this.env);
      const text = fs.readFileSync(this.log).subarray(this.from).toString("utf8");
      const plain = text.replace(/\x1b\[[0-9;]*m/g, "").replaceAll(token || "\0", "<token>");
      return plain.trimEnd().split("\n").slice(-n).join("\n").trim();
    } catch {
      return "";
    }
  }
}

/** One that an earlier run of the app left, by what that noted of it. */
class Adopted {
  #exit = null;

  constructor(noted, what) {
    this.noted = noted;
    this.pid = noted.pid;
    this.what = what;
  }

  /** `{}` once it has ended: how, only its parent would know. */
  get ended() {
    return isSame(this.noted, this.what) ? null : {};
  }

  /** Looks twice a second whether the id is still in use, which costs nothing, until it isn't. */
  get exit() {
    return (this.#exit ??= (async () => {
      for (;;) {
        try {
          process.kill(this.pid, 0);
        } catch {
          return {};
        }
        await new Promise((r) => setTimeout(r, 500).unref());
      }
    })());
  }

  signal(name) {
    if (!this.ended) process.kill(this.pid, name);
  }
}

/** Waits until the hub `child` runs answers itself: another one may hold the port meanwhile. */
async function waitForHub(url, child, ms = 60_000) {
  const end = Date.now() + ms;
  const failed = (why) => Object.assign(new Error(why), { details: child.lastLines() });
  while (Date.now() < end) {
    if (child.ended) {
      const { error, code, signal } = child.ended;
      throw failed(`The hub didn't start: ${error || `it ended with ${signal ?? `code ${code}`}`}.`);
    }
    const token = readToken(child.env);
    const p = token ? await probe(url, token) : { status: "down" };
    if (p.status === "up" && p.info.pid === child.pid) return p;
    await sleep(200);
  }
  throw failed(`The hub didn't answer on ${url} within ${ms / 1000} s.`);
}

module.exports = {
  Adopted,
  Child,
  addProject,
  dataDir,
  isGm,
  isSame,
  isSuccessor,
  knownProject,
  note,
  probe,
  probePatiently,
  readToken,
  sleep,
  startedAt,
  waitForHub,
};
