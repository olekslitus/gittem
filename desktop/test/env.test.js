const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { after, test } = require("node:test");
const { joinPaths, leaveAppImage, missingGit, parseShellPath, shellPath, which } = require("../src/env");

const top = fs.mkdtempSync(path.join(os.tmpdir(), "gittem-env-"));
after(() => fs.rmSync(top, { recursive: true, force: true }));

const script = (text) => {
  const file = path.join(fs.mkdtempSync(path.join(top, "t-")), "sh");
  fs.writeFileSync(file, `#!/bin/sh\n${text}\n`, { mode: 0o755 });
  return file;
};

test("PATHs are joined once each, in order, without relative entries", () => {
  assert.equal(joinPaths("/a:/b", null, "/b:.::/c", ["/a", "/d"]), "/a:/b:/c:/d");
});

test("the shell's PATH is found in what a profile prints", () => {
  const m = "__gittem_path__";
  assert.equal(parseShellPath(`Welcome!\n${m}\n/opt/x:/usr/bin\n${m}\nbye`), "/opt/x:/usr/bin");
  assert.equal(parseShellPath("no marks"), null);
  assert.equal(parseShellPath(`${m}\n/usr/bin`), null);
  assert.equal(parseShellPath(`${m}\n\n${m}`), null);
});

test("the login shell is asked for its PATH", async () => {
  // Called as a shell is: -i -l -c <script>.
  const shell = script('echo hello from the profile\nPATH="/opt/mine:$PATH"; export PATH\nshift 3\neval "$1"');
  const got = await shellPath({ shell, env: { PATH: "/usr/bin:/bin" } });
  assert.equal(got, "/opt/mine:/usr/bin:/bin");
});

test("something the profile leaves running doesn't hold it up", async () => {
  const shell = script('sleep 20 &\nshift 3\neval "$1"');
  const t = Date.now();
  assert.equal(await shellPath({ shell, env: { PATH: "/usr/bin:/bin" } }), "/usr/bin:/bin");
  assert.ok(Date.now() - t < 5000);
});

test("a shell that hangs, fails or is missing gives no PATH", async () => {
  assert.equal(await shellPath({ shell: script("sleep 20"), ms: 300 }), null);
  assert.equal(await shellPath({ shell: script("exit 3") }), null);
  assert.equal(await shellPath({ shell: "/no/such/shell" }), null);
});

test("an AppImage's folders are taken out, and nothing else", () => {
  const env = leaveAppImage({
    APPDIR: "/tmp/.mount_x",
    APPIMAGE: "/home/ann/gittem.AppImage",
    ARGV0: "gittem.AppImage",
    PATH: "/tmp/.mount_x:/tmp/.mount_x/usr/sbin:/usr/bin",
    LD_LIBRARY_PATH: "/tmp/.mount_x/usr/lib",
    XDG_DATA_DIRS: "/tmp/.mount_x/usr/share/::/usr/share/",
    HOME: "/home/ann",
  });
  assert.deepEqual(env, { PATH: "/usr/bin", XDG_DATA_DIRS: "/usr/share/", HOME: "/home/ann" });
  const same = { PATH: "/usr/bin", LD_LIBRARY_PATH: "/opt/lib" };
  assert.deepEqual(leaveAppImage({ ...same }), same);
});

test("a program is found where it can be run", () => {
  const dir = path.dirname(script("true"));
  fs.writeFileSync(path.join(dir, "notes"), "", { mode: 0o644 });
  assert.equal(which("sh", `/no/such:${dir}`), path.join(dir, "sh"));
  assert.equal(which("notes", dir), null);
  assert.match(missingGit(dir, "linux"), /install git/);
});
