// What the app shows, and the hub behind it: connects to one that runs, or starts one and this
// machine's node. It has no window in it (main.js does), so the tests run it as it is.
//
// Two rules keep other people's hubs safe. Everything happens one at a time, in `#queue`, so no step
// acts on what an earlier one has replaced. And it stops only processes it started, or ones that an
// earlier run of the app noted, by their id and the moment they started.

const fs = require("node:fs");
const path = require("node:path");
const environment = require("./env");
const hub = require("./hub");

const STARTING = { title: "Starting gittem", text: "The hub is starting on this machine." };
const RETRY = [["retry", "Try again"], ["choose", "Choose repository…"], ["logs", "Open logs folder"]];
const AGAIN = [["retry", "Start it again"], ["logs", "Open logs folder"]];

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, "utf8")) ?? {};
  } catch {
    return {};
  }
}

function writeJson(file, value) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(value, null, 2));
}

const problem = (message, details) => Object.assign(new Error(message), { details });

class Connection {
  /** What the window shows: the GUI at `url` (first at `open`), or a `page` of the app's own. */
  state = { url: null, open: null, info: null, page: STARTING };
  /** The hub and the node this app runs: a `Child` or an `Adopted`, or null. */
  own = { hub: null, node: null };
  #queue = Promise.resolve();
  #shown = 0;
  #closed = false;
  /** Set once what an earlier run left is dealt with. */
  #settled = false;

  /**
   * - `port`, `gm` (the program), `dir` (the app's folder) and `logs`
   * - `env()`: the environment for gm, which may take a while to find out
   * - `onShow(state)`, and `onError(message)` for what doesn't change the window
   * - `patience`: how long to wait, in ms, for a hub that is busy, starting, or being replaced, and
   *   how long a hub must have run to be started again after a crash
   */
  constructor({ port, gm, dir, logs, env, onShow, onError, patience }) {
    Object.assign(this, { port, gm, logs, env, onShow, onError });
    this.hubUrl = `http://127.0.0.1:${port}`;
    this.configFile = path.join(dir, "config.json");
    /** Which processes this app runs, for the next start after a crash or while they still end. */
    this.runningFile = path.join(dir, "running.json");
    this.patience = { busy: 15_000, start: 60_000, replaced: 5000, ending: 10_000, crash: 60_000, ...patience };
  }

  config() {
    return readJson(this.configFile);
  }

  configure(change) {
    writeJson(this.configFile, { ...this.config(), ...change });
  }

  /** `repo`: a folder just picked. */
  connect({ repo } = {}) {
    return this.#next(() => this.#connect(repo));
  }

  /**
   * After the window failed to load, unless it shows something else by then. It waits for a hub to
   * come back and never starts one: whoever ran it may be replacing it (`gm hub install`), and the
   * app would take the port from the new one.
   */
  reconnectIfStill(shown) {
    return this.#next(async () => {
      if (shown !== this.#shown || (await this.#back())) return;
      this.#show({ page: { title: "The hub stopped", text: "The hub that was here no longer answers.", actions: AGAIN } });
    });
  }

  get shown() {
    return this.#shown;
  }

  /** Nothing starts after this, and what the app runs is told to stop. */
  close() {
    this.#closed = true;
    const { hub: h, node } = this.own;
    if (h || node) this.#note(true);
    node?.signal("SIGTERM");
    h?.signal("SIGTERM");
  }

  #next(job) {
    this.#queue = this.#queue.then(() => (this.#closed ? undefined : job())).catch((e) => console.error(e));
    return this.#queue;
  }

  #show(next) {
    if (this.#closed) return;
    this.#shown++;
    this.state = { url: null, open: null, info: null, page: null, ...next };
    this.onShow(this.state);
  }

  #showHub({ info, token, project }) {
    const url = `${this.hubUrl}/?${new URLSearchParams({ token })}`;
    this.#show({ info, url, open: project && `${url}&project=${encodeURIComponent(project)}` });
  }

  #note(stopping = false) {
    try {
      writeJson(this.runningFile, { hub: this.own.hub?.noted, node: this.own.node?.noted, stopping });
    } catch (e) {
      // Only the start after a crash needs it.
      console.warn(`couldn't write ${this.runningFile}: ${e.message}`);
    }
  }

  async #connect(repo) {
    try {
      const found = await this.#findOrStart(repo);
      if (this.#closed) return;
      if (!found) {
        return this.#show({
          page: {
            title: "Choose a repository",
            text: "gittem indexes it and runs jobs in it, on this machine. You can add more later.",
            actions: [["choose", "Choose repository…"]],
          },
        });
      }
      this.#showHub(found);
    } catch (err) {
      if (this.#closed) return;
      // A hub that runs but couldn't add the folder keeps its window.
      if (repo && this.state.url) return this.onError(err.message);
      const { message, details } = err;
      this.#show({ page: { title: "gittem has no hub to show", text: message, details, actions: RETRY } });
    }
  }

  /** The hub to show, as `probe` says it, or null when a repository has to be chosen first. */
  async #findOrStart(repo) {
    let found = await hub.probePatiently(this.hubUrl, undefined, this.patience.busy);
    if (!this.#settled) found = await this.#settle(found);

    if (found.status === "down") {
      const folder = [repo, this.config().repo, hub.knownProject()].find((r) => r && fs.existsSync(r));
      if (!folder) return null;
      this.#show({ page: STARTING });
      found = await this.#startHub(folder);
    }
    if (found.status === "auth") {
      throw problem(
        `A hub runs on ${this.hubUrl}, but it has another token than the one in ${hub.dataDir()}.`,
        "Stop it with `gm hub stop`, or start the app with GITTEM_TOKEN set to its token.",
      );
    }
    if (found.status === "silent") {
      throw problem(`Something on ${this.hubUrl} takes connections, but doesn't answer. It may be a hub that is busy.`);
    }
    if (found.status !== "up") {
      throw problem(
        `Port ${this.port} is taken by something that isn't a gittem hub.`,
        `To see what it is:\nlsof -nP -iTCP:${this.port} -sTCP:LISTEN`,
      );
    }
    if (this.own.hub) await this.#ensureNode(found);
    const project = repo && (await hub.addProject({ url: this.hubUrl, ...found }, repo));
    return { ...found, project };
  }

  /** Starts a hub for `folder`, or finds the one that took the port first. */
  async #startHub(folder) {
    const env = await this.env();
    const fix = environment.missingGit(env.PATH);
    if (fix) throw problem("gittem needs git, and there is none on this machine.", fix);
    // One of ours that no longer listens would only be in the way.
    await this.#stop("hub");
    // Asking the shell takes seconds, enough for `gm up` or a second app to start one.
    const meanwhile = await hub.probePatiently(this.hubUrl, undefined, this.patience.busy);
    if (meanwhile.status !== "down") return meanwhile;
    const args = ["hub", "--listen", `127.0.0.1:${this.port}`, "--repo", folder];
    const child = this.#start("hub", args, env);
    try {
      const found = await hub.waitForHub(this.hubUrl, child, this.patience.start);
      // Right after the start its command can still be that of what launches it.
      child.noted = hub.note(child.pid);
      this.#note();
      this.configure({ repo: folder });
      return found;
    } catch (e) {
      await this.#stop("hub");
      const winner = await hub.probePatiently(this.hubUrl, undefined, this.patience.busy);
      if (winner.status === "up") return winner;
      throw e;
    }
  }

  /** This machine as a node of our hub: the one that runs, unless the hub's token has changed. */
  async #ensureNode({ token, info }) {
    const { node } = this.own;
    if (node && !node.ended && (!node.token || node.token === token)) return;
    await this.#stop("node");
    const workdir = [this.config().repo, ...(info.projects ?? []).map((p) => p.path)].find((p) => p && fs.existsSync(p));
    const args = ["node", "--hub", this.hubUrl, ...(workdir ? ["--workdir", workdir] : [])];
    // In the environment: a command line shows in `ps`.
    const child = this.#start("node", args, { ...(await this.env()), GITTEM_TOKEN: token });
    child.token = token;
  }

  #start(what, args, env) {
    if (this.#closed) throw new Error("the app is quitting");
    const child = new hub.Child(this.gm, args, { log: path.join(this.logs, `${what}.log`), env });
    this.#own(what, child);
    return child;
  }

  /** Makes a process the app's to stop, and hears when it ends by itself. */
  #own(what, p) {
    this.own[what] = p;
    this.#note();
    p.exit.then((end) => {
      if (this.own[what] !== p || p.stopping || this.#closed) return;
      this.own[what] = null;
      this.#note();
      console.warn(`${what} ended:`, end);
      if (what === "hub" && this.state.url) this.#next(() => this.#hubEnded(p, end));
    });
  }

  /** Stops what this app runs. Returns once it is gone, so that nothing of it is in the way. */
  async #stop(what) {
    const p = this.own[what];
    if (!p) return;
    p.stopping = true;
    await this.#end(p);
    this.own[what] = null;
    this.#note();
  }

  async #end(p) {
    for (const signal of ["SIGTERM", "SIGKILL"]) {
      p.signal(signal);
      if (await Promise.race([p.exit.then(() => true), hub.sleep(this.patience.ending)])) return;
    }
    throw problem(`An earlier gm of this app (process ${p.pid}) doesn't end.`, `To see it:\nps -fp ${p.pid}`);
  }

  /**
   * Shows the hub that answers within moments, if one does. It may be another than before. It shows
   * the answer it got: looking again through `#connect` could find the port free, and start a hub.
   * `ran`: the hub of ours that ended. One that goes on for it is ours too.
   */
  async #back(ran = null) {
    const end = Date.now() + this.patience.replaced;
    while (Date.now() < end && !this.#closed) {
      const found = await hub.probe(this.hubUrl, hub.readToken());
      if (found.status === "up") {
        const next = ran && hub.isSuccessor(ran.noted, found.info.pid) && new hub.Adopted(hub.note(found.info.pid), "hub");
        if (this.#closed) {
          if (next) next.signal("SIGTERM"); // quit while one went on as the other
          return true;
        }
        if (next) this.#own("hub", next);
        // Our own hub gets its node back. One that can't be replaced is no reason to hide the hub.
        if (this.own.hub && found.info.pid === this.own.hub.pid) await this.#ensureNode(found).catch((e) => console.warn(e));
        this.#showHub(found);
        return true;
      }
      await hub.sleep(250);
    }
    return this.#closed;
  }

  /** The hub this app ran is gone. `gm hub install` replaces it with another one within moments. */
  async #hubEnded(ran, { code, signal }) {
    if (await this.#back(ran)) return;
    // As launchd does for an installed hub: again after a crash, not after a clean stop, and not
    // when it ends right away.
    const told = ran instanceof hub.Child;
    const crashed = told && code !== 0 && !["SIGTERM", "SIGINT"].includes(signal);
    if (crashed && Date.now() - ran.since > this.patience.crash) return this.#connect();
    await this.#stop("node");
    const text = crashed ? "It ended by itself. Its last lines:" : "Something stopped it, such as gm hub stop.";
    this.#show({ page: { title: "The hub stopped", text, details: crashed ? ran.lastLines() : "", actions: AGAIN } });
  }

  /**
   * Once per run: what an earlier run left. Its hub is taken over, with its node, when it is the
   * one that answers; what was told to stop is waited for, and the rest is stopped. Otherwise it
   * would run on, and a node would try to reach a hub for ever.
   */
  async #settle(found) {
    const left = readJson(this.runningFile);
    const [h, node] = ["hub", "node"].map((what) => hub.isSame(left[what], what) && new hub.Adopted(left[what], what));
    const next = !h && !left.stopping && found.info && hub.isSuccessor(left.hub, found.info.pid);
    if (next) {
      this.#own("hub", new hub.Adopted(hub.note(found.info.pid), "hub"));
      if (node) this.#own("node", node);
    } else if (h && !left.stopping && found.info?.pid === h.pid) {
      this.#own("hub", h);
      if (node) this.#own("node", node);
    } else if (h && !left.stopping && found.status === "silent") {
      return found; // busy: the next try sees
    } else if (h || node) {
      for (const p of [node, h]) if (p) await this.#end(p);
      found = await hub.probePatiently(this.hubUrl, undefined, this.patience.busy);
    }
    this.#settled = true;
    return found;
  }
}

module.exports = { Connection, STARTING };
