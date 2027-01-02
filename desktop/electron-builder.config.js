// How the app is packaged: a DMG for macOS, an AppImage and a .deb for Linux.
// scripts/dist.js runs it for one platform and architecture at a time and sets these:
//
//   GITTEM_DIST_GM     the gm to bundle, built for that architecture
//   GITTEM_DIST_NAME   how the files are called, without the extension
//   GITTEM_DIST_SIGN   "1" signs and notarizes the macOS app, which only the release workflow does

const sign = process.env.GITTEM_DIST_SIGN === "1";

/** Made by `pnpm icons` from brand/icon.svg, as build/icons/ for Linux is: the .icns, the window, the tray. */
const icon = "build/icon.png";

module.exports = {
  appId: "com.gittem.desktop",
  productName: "gittem",
  copyright: "Copyright © gittem contributors. MIT License.",
  directories: { output: "dist", buildResources: "build" },
  files: ["src/**", "assets/**", icon],
  extraResources: [
    { from: process.env.GITTEM_DIST_GM || "../target/release/gm", to: "bin/gm" },
    { from: "../LICENSE", to: "LICENSE.txt" },
  ],
  artifactName: `${process.env.GITTEM_DIST_NAME || "gittem-desktop-${version}-${os}-${arch}"}.\${ext}`,
  // The GUI is in English; the rest is 40 MB of Chromium's own messages.
  electronLanguages: ["en-US", "en"],
  // No updates from the app itself, so nothing that describes one.
  publish: null,
  // The app's signature vouches for what runs as the app: not for any script passed to it
  // (ELECTRON_RUN_AS_NODE, NODE_OPTIONS, --inspect), nor for code put beside its archive.
  electronFuses: {
    runAsNode: false,
    enableNodeOptionsEnvironmentVariable: false,
    enableNodeCliInspectArguments: false,
    enableEmbeddedAsarIntegrityValidation: true,
    onlyLoadAppFromAsar: true,
    grantFileProtocolExtraPrivileges: false,
  },
  mac: {
    category: "public.app-category.developer-tools",
    icon,
    target: ["dmg"],
    // Without `sign`, null: electron-builder then never looks for an identity. Any other value, "-"
    // too, is searched for in the names in the keychain. scripts/dist.js signs such an app ad hoc.
    ...(sign ? { type: "distribution" } : { identity: null }),
    forceCodeSigning: sign,
    notarize: sign,
    hardenedRuntime: sign,
    gatekeeperAssess: false,
    // The same few for the app, its helpers and the gm in it.
    entitlements: "build/entitlements.mac.plist",
    entitlementsInherit: "build/entitlements.mac.plist",
    // macOS asks in the app's name when the hub or a job reads these.
    extendInfo: Object.fromEntries(
      ["Desktop", "Documents", "Downloads"].map((f) => [
        `NS${f}FolderUsageDescription`,
        "gittem reads the repositories you add, and runs your jobs in them.",
      ]),
    ),
  },
  dmg: { title: "gittem ${version}", writeUpdateInfo: false },
  // The newer AppImage runtime has FUSE in it: the old one asks for libfuse2, which Ubuntu no
  // longer installs. Its start script also keeps Chromium's sandbox wherever the system allows it.
  toolsets: { appimage: "1.0.3" },
  linux: {
    executableName: "gittem-desktop",
    icon: "build/icons",
    category: "Development",
    synopsis: "Agentic Codebase",
    // Debian wants an address here. Questions go to the issue tracker, which the homepage links.
    maintainer: "gittem contributors <noreply@gittem.com>",
    vendor: "gittem",
    // The .desktop file, its window class and package.json's desktopName agree, so that a desktop
    // shows the window under the app's icon.
    syncDesktopName: true,
    desktop: { entry: { Keywords: "git;worktree;agents;code;", StartupNotify: "true" } },
    target: ["AppImage", "deb"],
  },
  deb: {
    // electron-builder's own list, two libraries it leaves out that Electron is linked with, and
    // git, which gm runs.
    depends: [
      "libgtk-3-0",
      "libnotify4",
      "libnss3",
      "libxss1",
      "libxtst6",
      "xdg-utils",
      "libatspi2.0-0",
      "libuuid1",
      "libsecret-1-0",
      "libgbm1",
      "libasound2t64 | libasound2",
      "git",
    ],
    recommends: ["libayatana-appindicator3-1 | libappindicator3-1"],
    packageCategory: "devel",
    fpm: ["../LICENSE=/usr/share/doc/gittem-desktop/copyright"],
  },
};
