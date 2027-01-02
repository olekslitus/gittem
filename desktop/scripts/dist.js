// Packages the app for this platform into desktop/dist/, with a SHA-256 beside each file.
//
//   pnpm dist                                   for this machine, with ../target/release/gm
//   pnpm dist --arch x86_64 --gm path/to/gm     for another architecture, with a gm built for it
//   pnpm dist --dir                             only the unpacked app, which is quicker
//   pnpm dist --sign                            macOS: signed and notarized (release workflow)
//
// The files are gittem-desktop-<version>-<macos|linux>-<arm64|x86_64>.<dmg|AppImage|deb>. A macOS
// app that isn't signed has `-UNSIGNED` in the name: it is for tests and is never released.

const { execFileSync, spawnSync } = require("node:child_process");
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
const SIGNING = ["CSC_LINK", "CSC_KEY_PASSWORD", "APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER"];
if (opt.sign) {
  const missing = SIGNING.filter((k) => !process.env[k]);
  if (missing.length) fail(`--sign needs ${missing.join(", ")}: see CONTRIBUTING.md#sign-the-macos-app`);
}

const desktop = path.join(__dirname, "..");
const { version } = JSON.parse(fs.readFileSync(path.join(desktop, "package.json"), "utf8"));
const gm = path.resolve(opt.gm ?? path.join(desktop, "..", "target", "release", "gm"));
if (!fs.existsSync(gm)) fail(`no gm at ${gm}: build it with \`cargo build --release\`, or name one with --gm`);

const kind = execFileSync("file", ["-b", gm], { encoding: "utf8" });
const arch = opt.arch === "arm64" ? /arm64|aarch64/ : /x86[-_]64/;
if (!arch.test(kind) || !(MAC ? /Mach-O/ : /ELF/).test(kind)) fail(`${gm} isn't for ${process.platform} ${opt.arch}: ${kind}`);

const name = `gittem-desktop-${version}-${MAC ? "macos" : "linux"}-${opt.arch}${MAC && !opt.sign ? "-UNSIGNED" : ""}`;
const dist = path.join(desktop, "dist");
fs.rmSync(dist, { recursive: true, force: true });

const env = { ...process.env, GITTEM_DIST_GM: gm, GITTEM_DIST_NAME: name, GITTEM_DIST_SIGN: opt.sign ? "1" : "" };
// Nothing of a signing setup on this machine has a part in an unsigned build.
if (!opt.sign) for (const k of Object.keys(env)) if (/^(CSC|APPLE)_/.test(k)) delete env[k];

const build = (...more) => {
  const args = [MAC ? "--mac" : "--linux", `--${ARCHS[opt.arch]}`, "--config", "electron-builder.config.js", ...more];
  execFileSync(path.join(desktop, "node_modules", ".bin", "electron-builder"), args, { cwd: desktop, env, stdio: "inherit" });
};
/** Who signed the app: "adhoc" for nobody. */
const signature = (app) => {
  const { stderr } = spawnSync("codesign", ["--display", "--verbose=2", app], { encoding: "utf8" });
  return /^(?:Authority|Signature)=(.*)$/m.exec(stderr)?.[1] ?? "none";
};

if (MAC && !opt.sign) {
  // Apple silicon runs no program without a signature, so the app gets one by nobody (ad hoc)
  // before it goes into the disk image.
  build("--dir");
  const app = path.join(dist, opt.arch === "arm64" ? "mac-arm64" : "mac", "gittem.app");
  execFileSync("codesign", ["--force", "--deep", "--sign", "-", app], { stdio: "inherit" });
  if (signature(app) !== "adhoc") fail(`${app} should be signed by nobody, and is by: ${signature(app)}`);
  if (!opt.dir) build("--prepackaged", app);
} else {
  build(...(opt.dir ? ["--dir"] : []));
  if (opt.sign) {
    const app = path.join(dist, opt.arch === "arm64" ? "mac-arm64" : "mac", "gittem.app");
    const by = signature(app);
    if (!by.startsWith("Developer ID Application: ")) {
      fs.rmSync(dist, { recursive: true, force: true });
      fail(`the app should be signed with a Developer ID, and is by: ${by}`);
    }
  }
}

for (const f of fs.readdirSync(dist).filter((f) => f.startsWith(name) && /\.(dmg|AppImage|deb)$/.test(f))) {
  const bytes = fs.readFileSync(path.join(dist, f));
  fs.writeFileSync(path.join(dist, `${f}.sha256`), `${createHash("sha256").update(bytes).digest("hex")}  ${f}\n`);
  console.log(`dist/${f}  ${(bytes.length / 1e6).toFixed(1)} MB`);
}
