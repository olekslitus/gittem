const assert = require("node:assert/strict");
const http = require("node:http");
const { test } = require("node:test");
const { Updates, isDue, isNewer, latestVersion } = require("../src/update");

test("versions are compared by number, and a prerelease comes before its release", () => {
  assert.ok(isNewer("0.10.0", "0.9.3"));
  assert.ok(isNewer("v1.0.0", "0.9.3"));
  assert.ok(isNewer("0.3.0", "0.3.0-rc.1"));
  assert.ok(!isNewer("0.3.0", "0.3.0"));
  assert.ok(!isNewer("0.2.9", "0.3.0"));
  assert.ok(!isNewer("0.3.0-rc.1", "0.3.0"));
  assert.ok(!isNewer("nightly", "0.3.0"));
});

test("the newest version is where GitHub's latest release redirects", async (t) => {
  let location = "https://github.com/olekslitus/gittem/releases/tag/v0.4.0";
  const server = http.createServer((_req, res) => res.writeHead(302, { location }).end());
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  t.after(() => server.close());
  const url = `http://127.0.0.1:${server.address().port}/`;
  assert.equal(await latestVersion(url), "0.4.0");
  location = "https://github.com/olekslitus/gittem/releases"; // no release yet
  assert.equal(await latestVersion(url), null);
  assert.equal(await latestVersion("http://127.0.0.1:1/"), null);
});

test("it asks once a day", () => {
  const now = Date.now();
  assert.ok(isDue(undefined));
  assert.ok(!isDue(now - 1000, now));
  assert.ok(isDue(now - 25 * 60 * 60 * 1000, now));
  assert.ok(isDue(now + 25 * 60 * 60 * 1000, now));
});

test("a version is told once, and not at all when notices are off", async () => {
  let settings = { repo: "/src/shop" };
  const told = [];
  let asked = 0;
  let latest = null;
  const start = (version) =>
    new Updates({
      version,
      config: () => settings,
      configure: (change) => (settings = { ...settings, ...change }),
      tell: (v) => told.push(v),
      latest: async () => (asked++, latest),
    });
  const app = start("0.3.0");
  await app.look(); // offline: it asks again the next time
  latest = "0.4.0";
  await app.look();
  await app.look();
  assert.equal(app.newer, "0.4.0");
  assert.deepEqual(told, ["0.4.0"]);
  assert.equal(asked, 2, "once it knows, it asks no more that day");

  await start("0.3.0").look();
  assert.deepEqual(told, ["0.4.0"], "nor after a restart");
  const updated = start("0.4.0");
  await updated.look();
  assert.equal(updated.newer, null);

  app.on = false;
  latest = "0.5.0";
  await app.look();
  assert.equal(asked, 2);
  assert.equal(app.newer, null);
  app.on = true;
  await app.look();
  assert.deepEqual(told, ["0.4.0", "0.5.0"]);
  assert.equal(settings.repo, "/src/shop");
});
