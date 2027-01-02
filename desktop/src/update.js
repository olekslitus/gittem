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

module.exports = { LATEST, isDue, isNewer, latestVersion };
