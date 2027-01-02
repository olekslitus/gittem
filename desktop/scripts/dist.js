// Packages the app for this platform into desktop/dist/, with a SHA-256 beside each file.
//
//   pnpm dist                                   for this machine, with ../target/release/gm
//   pnpm dist --arch x86_64 --gm path/to/gm     for another architecture, with a gm built for it
//   pnpm dist --dir                             only the unpacked app, which is quicker
//   pnpm dist --sign                            macOS: signed and notarized (release workflow)
//
// The files are gittem-desktop-<version>-<macos|linux>-<arm64|x86_64>.<dmg|AppImage|deb>. A macOS
// app that isn't signed has `-UNSIGNED` in the name: it is for tests and is never released.

const { execFileSync } = require("node:child_process");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { parseArgs } = require("node:util");

const MAC = process.platform === "darwin";
const ARCHS = { arm64: "arm64", x86_64: "x64" };

const { values: opt } = parseArgs({
  options: {
    arch: { type: "string", default: process.arch === "arm64" ? "arm64" : "x86_64" },
    gm: { type: "string" },
    sign: { type: "boolean", default: false },
    dir: { type: "boolean", default: false },
  },
});

const fail = (why) => {
  console.error(`dist: ${why}`);
  process.exit(1);
};
if (!MAC && process.platform !== "linux") fail("installers are made on macOS and Linux");
if (!ARCHS[opt.arch]) fail(`--arch is ${Object.keys(ARCHS).join(" or ")}`);
if (opt.sign && !MAC) fail("--sign is for the macOS app");
if (opt.sign) {
  const need = ["CSC_LINK", "CSC_KEY_PASSWORD", "APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER"];
  const missing = need.filter((k) => !process.env[k]);
  if (missing.length) fail(`--sign needs ${missing.join(", ")}: see CONTRIBUTING.md#sign-the-macos-app`);
}

const desktop = path.join(__dirname, "..");
const { version } = JSON.parse(fs.readFileSync(path.join(desktop, "package.json"), "utf8"));
const gm = path.resolve(opt.gm ?? path.join(desktop, "..", "target", "release", "gm"));
if (!fs.existsSync(gm)) fail(`no gm at ${gm}: build it with \`cargo build --release\`, or name one with --gm`);

const kind = execFileSync("file", ["-b", gm], { encoding: "utf8" });
const wanted = opt.arch === "arm64" ? /arm64|aarch64/ : /x86[-_]64/;
if (!wanted.test(kind) || MAC !== /Mach-O/.test(kind)) fail(`${gm} isn't for ${process.platform} ${opt.arch}: ${kind}`);

const name = `gittem-desktop-${version}-${MAC ? "macos" : "linux"}-${opt.arch}${MAC && !opt.sign ? "-UNSIGNED" : ""}`;
const dist = path.join(desktop, "dist");
fs.rmSync(dist, { recursive: true, force: true });

const env = { ...process.env, GITTEM_DIST_GM: gm, GITTEM_DIST_NAME: name, GITTEM_DIST_SIGN: opt.sign ? "1" : "" };
if (!opt.sign) {
  // Otherwise electron-builder signs with any identity it finds in the keychain.
  env.CSC_IDENTITY_AUTO_DISCOVERY = "false";
  // In a pull request it signs nothing at all, not even ad hoc, which needs no certificate and
  // without which the app doesn't run on Apple silicon.
  env.CSC_FOR_PULL_REQUEST = "true";
}
const args = [MAC ? "--mac" : "--linux", `--${ARCHS[opt.arch]}`, "--config", "electron-builder.config.js"];
if (opt.dir) args.push("--dir");
execFileSync(path.join(desktop, "node_modules", ".bin", "electron-builder"), args, { cwd: desktop, env, stdio: "inherit" });

for (const f of fs.readdirSync(dist).filter((f) => f.startsWith(name) && /\.(dmg|AppImage|deb)$/.test(f))) {
  const bytes = fs.readFileSync(path.join(dist, f));
  fs.writeFileSync(path.join(dist, `${f}.sha256`), `${createHash("sha256").update(bytes).digest("hex")}  ${f}\n`);
  console.log(`dist/${f}  ${(bytes.length / 1e6).toFixed(1)} MB`);
}
