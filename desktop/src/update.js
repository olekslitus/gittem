// Says when a newer release is out. It only looks and tells: installing one is the person's to do,
// since it ends the hub this app runs, and agents may be using it.

const LATEST = "https://github.com/olekslitus/gittem/releases/latest";
const DAY = 24 * 60 * 60 * 1000;

/** Whether version `a` is newer than `b`. A prerelease is older than its release. */
function isNewer(a, b) {
  const parse = (v) => /^v?(\d+)\.(\d+)\.(\d+)(-.+)?$/.exec(v);
  const [x, y] = [parse(a), parse(b)];
  if (!x || !y) return false;
  for (const i of [1, 2, 3]) if (Number(x[i]) !== Number(y[i])) return Number(x[i]) > Number(y[i]);
  return !x[4] && !!y[4];
}

/** The newest release's version, or null. GitHub answers with a redirect to .../tag/v<version>. */
async function latestVersion(url = LATEST) {
  try {
    const res = await fetch(url, { method: "HEAD", redirect: "manual", signal: AbortSignal.timeout(10_000) });
    return /\/tag\/v(\d+\.\d+\.\d+)$/.exec(res.headers.get("location") ?? "")?.[1] ?? null;
  } catch {
    return null;
  }
}

/** Whether a day has gone by since `last` (ms), also when the clock was set back. */
const isDue = (last, now = Date.now()) => !last || Math.abs(now - last) >= DAY;

/** Looks once a day, and remembers in the app's settings what it found and what it told. */
class Updates {
  /** The newer version there is, or null. */
  newer = null;

  /** `config()` and `configure(change)` are the app's settings; `tell(version)` is called once for each version. */
  constructor({ version, config, configure, tell, latest = latestVersion }) {
    Object.assign(this, { version, config, configure, tell, latest });
  }

  get on() {
    return this.config().updateNotices !== false;
  }

  set on(on) {
    this.configure({ updateNotices: on, updateCheckedAt: 0 });
    if (!on) this.newer = null;
  }

  async look() {
    if (!this.on) return;
    if (isDue(this.config().updateCheckedAt)) {
      const found = await this.latest();
      if (!found || !this.on) return; // offline, or turned off meanwhile
      this.configure({ updateCheckedAt: Date.now(), latest: found });
    }
    const { latest, toldOf } = this.config();
    this.newer = isNewer(latest, this.version) ? latest : null;
    if (!this.newer || toldOf === this.newer) return;
    this.configure({ toldOf: this.newer });
    this.tell(this.newer);
  }
}

module.exports = { LATEST, Updates, isDue, isNewer, latestVersion };
