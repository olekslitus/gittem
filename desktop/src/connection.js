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

  /** Connects again after the window failed to load, unless it shows something else by then. */
  reconnectIfStill(shown) {
    return this.#next(() => (shown === this.#shown ? this.#connect() : undefined));
  }

  get shown() {
    return this.#shown;
  }

  /** Nothing starts after this, and what the app runs is told to stop. */
  close() {
    this.#closed = true;
    const { hub: h, node } = this.own;
    if (h || node) this.#note(true);
    node?.stop();
    h?.stop();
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
      const url = `${this.hubUrl}/?${new URLSearchParams({ token: found.token })}`;
      this.#show({ info: found.info, url, open: found.project && `${url}&project=${encodeURIComponent(found.project)}` });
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
    if (this.own.hub?.ended) this.own.hub = null;
    if (!this.own.hub && found.status !== "down") found = await this.#leftBehind(found);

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
      this.configure({ repo: folder });
      return found;
    } catch (e) {
      await this.#stop("hub");
      const winner = await hub.probe(this.hubUrl, hub.readToken());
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
    this.own[what] = child;
    this.#note();
    child.exit.then((end) => {
      if (this.own[what] !== child || this.#closed) return;
      this.own[what] = null;
      this.#note();
      console.warn(`${what} ended:`, end);
      if (what === "hub" && this.state.url) this.#next(() => this.#hubEnded(child, end));
    });
    return child;
  }

  /** Stops what this app runs, and waits until it is gone, so that nothing of it is in the way. */
  async #stop(what) {
    const p = this.own[what];
    this.own[what] = null;
    if (!p || p.ended) return;
    p.stop();
    await Promise.race([p.exit, hub.sleep(this.patience.ending)]);
    this.#note();
  }

  /** The hub this app ran is gone. `gm hub install` replaces it with another one within moments. */
  async #hubEnded(child, { code, signal }) {
    const end = Date.now() + this.patience.replaced;
    while (Date.now() < end && !this.#closed) {
      if ((await hub.probe(this.hubUrl, hub.readToken())).status === "up") return this.#connect();
      await hub.sleep(250);
    }
    if (this.#closed) return;
    // As launchd does for an installed hub: again after a crash, not after a clean stop, and not
    // when it ends right away.
    const crashed = code !== 0 && !["SIGTERM", "SIGINT"].includes(signal);
    if (crashed && Date.now() - child.since > this.patience.crash) return this.#connect();
    await this.#stop("node");
    this.#show({
      page: {
        title: "The hub stopped",
        text: crashed ? "It ended by itself. Its last lines:" : "Something stopped it, such as gm hub stop.",
        details: crashed ? child.lastLines() : "",
        actions: [["retry", "Start it again"], ["logs", "Open logs folder"]],
      },
    });
  }

  /** A hub that an earlier run of this app left: waited for while it ends, else taken over. */
  async #leftBehind(found) {
    const left = readJson(this.runningFile);
    if (!hub.isSame(left.hub, "hub")) return found;
    if (left.stopping) {
      await Promise.race([new hub.Adopted(left.hub, "hub").exit, hub.sleep(this.patience.ending)]);
      return hub.probePatiently(this.hubUrl, undefined, this.patience.busy);
    }
    if (found.info?.pid === left.hub.pid) {
      this.own.hub = new hub.Adopted(left.hub, "hub");
      if (!this.own.node && hub.isSame(left.node, "node")) this.own.node = new hub.Adopted(left.node, "node");
    }
    return found;
  }
}

module.exports = { Connection, STARTING };
