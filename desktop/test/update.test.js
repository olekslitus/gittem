const assert = require("node:assert/strict");
const http = require("node:http");
const { test } = require("node:test");
const { isDue, isNewer, latestVersion } = require("../src/update");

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
