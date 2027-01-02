// The environment the hub and the node start with.
//
// An app opened from Finder, the Dock or a Linux launcher gets the system's PATH only
// (/usr/bin:/bin:/usr/sbin:/sbin on macOS), so the hub would find no Homebrew, nvm or mise tool
// and no coding agent. This asks the login shell for its PATH, as editors do. Only PATH: what else
// a shell exports can be a secret, and `gm hub install` keeps no more than PATH either.

const { execFileSync, spawn } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const MARK = "__gittem_path__";

/** Where package managers put tools, for when the shell doesn't answer. */
function usualDirs(platform = process.platform, home = os.homedir()) {
  const user = [path.join(home, ".local/bin"), path.join(home, ".cargo/bin")];
  return platform === "darwin"
    ? ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin", ...user]
    : ["/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/snap/bin", ...user];
}

/** Joins PATHs: each folder once, in the order given, without empty and relative entries. */
function joinPaths(...paths) {
  const dirs = paths.flatMap((p) => (Array.isArray(p) ? p : (p || "").split(":")));
  return [...new Set(dirs.filter((d) => d.startsWith("/")))].join(":");
}

/** The PATH between two marks, or null: a profile may print anything around it. */
function parseShellPath(out) {
  const parts = out.split(MARK);
  return (parts.length >= 3 && parts[parts.length - 2].trim()) || null;
}

/** The login shell's PATH, or null when it says nothing within `ms`. */
function shellPath({ shell = process.env.SHELL || os.userInfo().shell, env = process.env, ms = 10_000 } = {}) {
  if (!shell) return Promise.resolve(null);
  // printenv, not $PATH: fish has a list there, and prints it with spaces.
  const script = `echo ${MARK}; printenv PATH; echo ${MARK}`;
  return new Promise((resolve) => {
    let out = "";
    let ended = false;
    const child = spawn(shell, ["-i", "-l", "-c", script], { env, stdio: ["ignore", "pipe", "ignore"] });
    const done = () => {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      child.stdout.destroy();
      child.kill("SIGKILL");
      resolve(parseShellPath(out));
    };
    const timer = setTimeout(done, ms);
    child.on("error", done);
    child.on("exit", () => setTimeout(done, 100));
    // Not when the output closes: something the profile started (ssh-agent) can keep it open.
    child.stdout.on("data", (d) => {
      out += d;
      if (parseShellPath(out) !== null || out.length > 1 << 20) done();
    });
  });
}

/**
 * Takes an AppImage's own entries out of `env`. Its start script puts its folders first on PATH and
 * LD_LIBRARY_PATH; git, language tools and the browser would load libraries from there, and from
 * nowhere once the app quits.
 */
function leaveAppImage(env) {
  const dir = env.APPDIR;
  if (!dir) return env;
  for (const k of ["PATH", "LD_LIBRARY_PATH", "XDG_DATA_DIRS", "GSETTINGS_SCHEMA_DIR"]) {
    if (env[k] === undefined) continue;
    const rest = env[k].split(":").filter((d) => d && d !== dir && !d.startsWith(`${dir}/`));
    if (rest.length) env[k] = rest.join(":");
    else delete env[k];
  }
  for (const k of ["APPDIR", "APPIMAGE", "ARGV0", "OWD"]) delete env[k];
  return env;
}

/** The first `bin` on a PATH. */
function which(bin, paths) {
  for (const d of (paths || "").split(":").filter(Boolean)) {
    const p = path.join(d, bin);
    try {
      fs.accessSync(p, fs.constants.X_OK);
      if (fs.statSync(p).isFile()) return p;
    } catch {}
  }
  return null;
}

/**
 * How to install git, when it is missing; else null. macOS always has /usr/bin/git, which without
 * the developer tools only opens a dialog that offers them.
 */
function missingGit(paths, platform = process.platform) {
  const git = which("git", paths);
  if (platform !== "darwin") return git ? null : "Install it with your package manager, such as: sudo apt install git";
  if (git && git !== "/usr/bin/git") return null;
  try {
    execFileSync("/usr/bin/xcode-select", ["-p"], { stdio: "ignore" });
    return null;
  } catch {
    return "Run this in Terminal: xcode-select --install";
  }
}

module.exports = { joinPaths, leaveAppImage, missingGit, parseShellPath, shellPath, usualDirs, which };
