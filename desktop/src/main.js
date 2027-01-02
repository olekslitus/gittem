// gittem desktop: a native window for the hub GUI, plus this machine's hub and node.
//
// On launch it connects to a hub already running on this machine. If there is none, it starts
// `gm hub` for a repository you pick and joins this machine as a node. What it started stops when
// the app quits; a hub you started yourself is left alone.

const { app, BrowserWindow, Menu, Notification, Tray, dialog, shell, nativeImage, session } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const environment = require("./env");
const hub = require("./hub");
const pages = require("./pages");
const update = require("./update");

const MAC = process.platform === "darwin";
const LINUX = process.platform === "linux";
const PORT = Number(process.env.GITTEM_PORT) || 7420;
const HUB = `http://127.0.0.1:${PORT}`;
/** One picture for the window, the dock and the Linux tray; `pnpm icons` makes it from brand/icon.svg. */
const ICON = path.join(__dirname, "..", "build", "icon.png");

// Tests run a separate instance with its own folder, so they don't collide with yours.
if (process.env.GITTEM_USER_DATA) {
  app.setPath("userData", process.env.GITTEM_USER_DATA);
  app.setAppLogsPath(path.join(process.env.GITTEM_USER_DATA, "logs"));
} else if (LINUX) {
  // ~/.config/gittem is gm's: it has the person's gittem.toml.
  app.setPath("userData", path.join(app.getPath("appData"), "gittem-desktop"));
}

/** @type {BrowserWindow | null} */
let win = null;
/** @type {Tray | null} */
let tray = null;
/** The hub and the node this app runs: `{ child }`, or `{ pid }` for one an earlier run left. */
const own = { hub: null, node: null };
/** Set once the app starts quitting, so children that exit then aren't reported as failures. */
let quitting = false;
/** What the window shows: the GUI when `url` is set (first at `open`), else one of the app's own pages. */
let state = { url: null, info: null, page: starting() };

// ---------- config & paths ----------

const configFile = () => path.join(app.getPath("userData"), "config.json");
/** Which processes this app runs, for the next start after a crash or while they still end. */
const runningFile = () => path.join(app.getPath("userData"), "running.json");

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return {};
  }
}

function writeJson(file, value) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(value, null, 2));
}

/** The gm binary: bundled in the app, the repo's release build in dev, or GITTEM_GM. */
function gmPath() {
  const candidates = [
    process.env.GITTEM_GM,
    app.isPackaged ? path.join(process.resourcesPath, "bin", "gm") : null,
    path.join(__dirname, "..", "..", "target", "release", "gm"),
  ].filter(Boolean);
  return candidates.find((p) => fs.existsSync(p)) || "gm";
}

/** The environment for the hub and the node; asks the login shell once. */
let childEnv = null;
async function environmentForGm() {
  if (!childEnv) {
    // Started from a terminal (development), PATH is already the person's.
    const fromShell = app.isPackaged ? await environment.shellPath() : null;
    const PATH = environment.joinPaths(fromShell, process.env.PATH, environment.usualDirs());
    childEnv = { ...process.env, PATH };
  }
  return childEnv;
}

// ---------- hub lifecycle ----------

const pidOf = (p) => p?.child?.pid ?? p?.pid ?? null;

function noteRunning(stopping = false) {
  writeJson(runningFile(), { hub: pidOf(own.hub), node: pidOf(own.node), stopping });
}

function stopOwn() {
  if (!own.hub && !own.node) return;
  noteRunning(true);
  for (const what of ["node", "hub"]) {
    if (own[what]?.child) own[what].child.proc.kill("SIGTERM");
    else hub.stop(pidOf(own[what]), what);
    own[what] = null;
  }
}

async function start(what, args, extra = {}) {
  const env = { ...(await environmentForGm()), ...extra };
  const child = new hub.Child(gmPath(), args, { log: path.join(app.getPath("logs"), `${what}.log`), env });
  own[what] = { child };
  noteRunning();
  child.exit.then((end) => {
    if (own[what]?.child !== child) return;
    own[what] = null;
    if (quitting) return;
    noteRunning();
    console.warn(`${what} ended:`, end);
    if (what === "hub" && state.url) hubEnded(child, end);
  });
  return child;
}

/** The hub this app ran is gone. `gm hub install` replaces it with another one within moments. */
async function hubEnded(child, { code, signal }) {
  for (let i = 0; i < 10 && !quitting; i++) {
    await hub.sleep(500);
    if ((await hub.probe(HUB, hub.readToken())).status === "up") return connect();
  }
  if (quitting) return;
  // As launchd does for an installed hub: again after a crash, not after a clean stop, and not
  // when it ends right away.
  const crashed = code !== 0 && !["SIGTERM", "SIGINT"].includes(signal);
  if (crashed && Date.now() - child.startedAt > 60_000) return connect();
  hub.stop(pidOf(own.node), "node");
  own.node = null;
  noteRunning();
  show({
    page: {
      title: "The hub stopped",
      text: crashed ? "It ended by itself. Its last lines:" : "Something stopped it, such as gm hub stop.",
      details: crashed ? child.lastLines() : "",
      actions: [["retry", "Start it again"], ["logs", "Open logs folder"]],
    },
  });
}

function starting() {
  return { title: "Starting gittem", text: "The hub is starting on this machine." };
}

/** A hub that an earlier run of this app left: taken over after a crash, waited for while it ends. */
async function leftBehind(probed) {
  const left = readJson(runningFile());
  if (!left.hub) return probed;
  if (left.stopping) {
    for (let i = 0; i < 50 && hub.isGm(left.hub, "hub"); i++) await hub.sleep(200);
    return hub.probePatiently(HUB, hub.readToken());
  }
  if (probed.info?.pid === left.hub) {
    own.hub ??= { pid: left.hub };
    if (hub.isGm(left.node, "node")) own.node ??= { pid: left.node };
  }
  return probed;
}

/** Connects to a running hub, or starts one and this machine's node. `repo`: one just picked. */
async function findOrStart(repo) {
  let found = await hub.probePatiently(HUB, hub.readToken());
  if (!own.hub && found.status !== "down") found = await leftBehind(found);
  if (found.status === "auth") {
    throw Object.assign(new Error(`A hub runs on ${HUB}, but it has another token than the one in ${hub.dataDir()}.`), {
      details: "Stop it with `gm hub stop`, or start the app with GITTEM_TOKEN set to its token.",
    });
  }
  if (found.status === "other" || found.status === "silent") {
    throw Object.assign(new Error(`Port ${PORT} is taken by something that isn't a gittem hub.`), {
      details: `To see what it is:\nlsof -nP -iTCP:${PORT} -sTCP:LISTEN`,
    });
  }

  let { info } = found;
  let token = hub.readToken();
  if (found.status === "down") {
    const cfg = readJson(configFile());
    const folder = [repo, cfg.repo, hub.knownProject()].find((r) => r && fs.existsSync(r));
    if (!folder) return null;
    show({ page: starting() });
    const { PATH } = await environmentForGm();
    const fix = environment.missingGit(PATH);
    if (fix) throw Object.assign(new Error("gittem needs git, and there is none on this machine."), { details: fix });
    const child = await start("hub", ["hub", "--listen", `127.0.0.1:${PORT}`, "--repo", folder]);
    ({ token, info } = await hub.waitForHub(HUB, child));
    writeJson(configFile(), { ...readJson(configFile()), repo: folder });
    // In the environment: a command line shows in `ps`.
    await start("node", ["node", "--hub", HUB, "--workdir", folder], { GITTEM_TOKEN: token });
  }
  const project = repo ? await hub.addProject(HUB, token, repo) : null;
  const url = `${HUB}/?${new URLSearchParams({ token })}`;
  return { info, url, open: project ? `${url}&project=${encodeURIComponent(project)}` : url };
}

/** One at a time: a second hub on the port would only fail. */
let connecting = Promise.resolve();
function connect({ repo } = {}) {
  connecting = connecting.then(async () => {
    if (quitting) return;
    try {
      const found = await findOrStart(repo);
      show(
        found ?? {
          page: {
            title: "Choose a repository",
            text: "gittem indexes it and runs jobs in it, on this machine. You can add more later.",
            actions: [["choose", "Choose repository…"]],
          },
        },
      );
    } catch (err) {
      // A hub that runs but couldn't add the folder keeps its window.
      if (repo && state.url) return void dialog.showErrorBox("gittem couldn't add the repository", err.message);
      // One that is still trying would take the port from the next.
      stopOwn();
      show({
        page: {
          title: "gittem has no hub to show",
          text: err?.message || String(err),
          details: err?.details,
          actions: [["retry", "Try again"], ["choose", "Choose repository…"], ["logs", "Open logs folder"]],
        },
      });
    }
  });
  return connecting;
}

async function chooseRepo() {
  const options = {
    title: "Choose a repository for gittem",
    message: "gittem indexes this repository and runs jobs in it on this machine.",
    properties: ["openDirectory"],
    buttonLabel: "Use this repository",
  };
  const res = await (win ? dialog.showOpenDialog(win, options) : dialog.showOpenDialog(options));
  const repo = res.canceled ? null : res.filePaths[0];
  if (!repo) return;
  if (!fs.existsSync(path.join(repo, ".git"))) {
    const ask = {
      type: "warning",
      message: `${path.basename(repo)} isn't a git repository`,
      detail: "gittem reads branches, worktrees and history from git. Choose the folder that has the .git folder in it.",
      buttons: ["Choose another", "Use it anyway", "Cancel"],
      cancelId: 2,
    };
    const { response } = await (win ? dialog.showMessageBox(win, ask) : dialog.showMessageBox(ask));
    if (response === 0) return chooseRepo();
    if (response === 2) return;
  }
  showWindow();
  await connect({ repo });
}

const ACTIONS = {
  choose: chooseRepo,
  retry: () => {
    show({ page: starting() });
    return connect();
  },
  logs: () => shell.openPath(app.getPath("logs")),
};

// ---------- window ----------

function createWindow() {
  win = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 960,
    minHeight: 600,
    title: "gittem",
    show: false,
    ...(MAC
      ? {
          titleBarStyle: "hiddenInset",
          trafficLightPosition: { x: 18, y: 26 },
          vibrancy: "under-window",
          visualEffectState: "active",
          backgroundColor: "#00000000",
        }
      : { backgroundColor: "#141414", autoHideMenuBar: true, icon: ICON }),
    webPreferences: {
      preload: path.join(__dirname, "preload.js"),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      spellcheck: false,
    },
  });
  win.once("ready-to-show", () => win?.show());
  win.on("closed", () => (win = null));

  // Only the hub and the app's own pages run inside the window. Everything else opens in the browser.
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:/.test(url)) shell.openExternal(url);
    return { action: "deny" };
  });
  win.webContents.on("will-navigate", (e, url) => {
    if (url.startsWith(`${HUB}/`)) return;
    e.preventDefault();
    const action = pages.action(url);
    if (action) {
      const onOwnPage = !state.url && win?.webContents.getURL().startsWith("data:");
      if (onOwnPage && Object.hasOwn(ACTIONS, action)) ACTIONS[action]();
    } else if (/^https?:/.test(url)) shell.openExternal(url);
  });
  // The hub went away between two pages.
  win.webContents.on("did-fail-load", (_e, code, _what, _url, isMainFrame) => {
    const ABORTED = -3;
    if (isMainFrame && code !== ABORTED) setTimeout(() => connect(), 1000);
  });
}

/** Sets what the window shows, and loads it in the window when there is one. */
function show({ open, ...next }) {
  state = { url: null, info: null, page: null, ...next };
  updateMenus();
  // Rejects when the next load cuts this one short; `did-fail-load` has the real failures.
  win?.loadURL(open ?? state.url ?? pages.url(state.page)).catch(() => {});
}

function showWindow() {
  if (quitting) return;
  if (!win) {
    createWindow();
    show(state);
    return;
  }
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
}

// ---------- newer versions ----------

/** A newer version than this app, once one is known. */
let newer = null;
const openRelease = () => shell.openExternal(update.LATEST);

/** Once a day: is there a newer release? Says so in the menus, and once per version aloud. */
async function lookForUpdate() {
  const cfg = readJson(configFile());
  if (cfg.updateNotices === false) return;
  if (update.isDue(cfg.updateCheckedAt)) {
    const latest = await update.latestVersion();
    if (!latest) return; // offline: the next hour tries again
    writeJson(configFile(), { ...readJson(configFile()), updateCheckedAt: Date.now(), latest });
  }
  const { latest, toldOf } = readJson(configFile());
  newer = latest && update.isNewer(latest, app.getVersion()) ? latest : null;
  updateMenus();
  if (!newer || toldOf === newer || !Notification.isSupported()) return;
  const n = new Notification({ title: `gittem ${newer} is out`, body: `This is ${app.getVersion()}. Click for the download.` });
  n.on("click", openRelease);
  n.show();
  writeJson(configFile(), { ...readJson(configFile()), toldOf: newer });
}

function setUpdateNotices(on) {
  writeJson(configFile(), { ...readJson(configFile()), updateNotices: on, updateCheckedAt: 0 });
  newer = null;
  updateMenus();
  if (on) lookForUpdate();
}

// ---------- menus & tray ----------

function hubLabel() {
  if (!state.url) return "Hub: not connected";
  // The hub serves its own GUI, so another version than this app's works; say which one it is.
  const where = own.hub ? "running in this app" : `connected · ${HUB.replace("http://", "")}`;
  return `Hub: ${where} · ${state.info?.version ?? ""}`;
}

function hubMenuItems() {
  return [
    ...(newer ? [{ label: `gittem ${newer} is out: download…`, click: openRelease }] : []),
    { label: hubLabel(), enabled: false },
    { type: "separator" },
    { label: "Open gittem", click: showWindow },
    { label: "Choose repository…", click: chooseRepo },
    { label: "Reconnect", click: () => connect() },
    { label: "Open logs folder", click: ACTIONS.logs },
  ];
}

function updateMenus() {
  if (tray) {
    tray.setToolTip(state.url ? "gittem · this machine is a node" : "gittem · not connected");
    tray.setContextMenu(
      Menu.buildFromTemplate([...hubMenuItems(), { type: "separator" }, { role: "quit", label: "Quit gittem" }]),
    );
  }
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      ...(MAC ? [{ role: "appMenu" }] : []),
      { role: "editMenu" },
      { label: "Hub", submenu: [...hubMenuItems(), ...(MAC ? [] : [{ type: "separator" }, { role: "quit" }])] },
      {
        label: "View",
        submenu: [
          { role: "reload" },
          { role: "toggleDevTools" },
          { type: "separator" },
          { role: "resetZoom" },
          { role: "zoomIn" },
          { role: "zoomOut" },
          { type: "separator" },
          { role: "togglefullscreen" },
        ],
      },
      { role: "windowMenu" },
      {
        role: "help",
        submenu: [
          { label: "gittem.com", click: () => shell.openExternal("https://gittem.com") },
          { label: "Source on GitHub", click: () => shell.openExternal("https://github.com/olekslitus/gittem") },
          { type: "separator" },
          {
            label: "Tell me about new versions",
            type: "checkbox",
            checked: readJson(configFile()).updateNotices !== false,
            click: (item) => setUpdateNotices(item.checked),
          },
        ],
      },
    ]),
  );
}

function createTray() {
  // macOS tints a black template picture to suit the menu bar. Linux panels show it as it is, black
  // on dark, so they get the icon.
  const icon = MAC
    ? nativeImage.createFromPath(path.join(__dirname, "..", "assets", "trayTemplate.png"))
    : nativeImage.createFromPath(ICON).resize({ width: 24, height: 24, quality: "best" });
  if (icon.isEmpty()) return;
  if (MAC) icon.setTemplateImage(true);
  tray = new Tray(icon);
  tray.on("click", () => (MAC ? tray?.popUpContextMenu() : showWindow()));
}

// ---------- app ----------

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  environment.leaveAppImage(process.env);
  app.setName("gittem");
  app.on("second-instance", showWindow);
  app.whenReady().then(() => {
    // The GUI needs no device permissions. It shows notifications once they are on in Settings.
    session.defaultSession.setPermissionRequestHandler((_wc, perm, cb, details) =>
      cb(perm === "notifications" && details.requestingUrl.startsWith(`${HUB}/`)),
    );
    if (MAC && !app.isPackaged) {
      const dock = nativeImage.createFromPath(ICON);
      if (!dock.isEmpty()) app.dock?.setIcon(dock);
    }
    createTray();
    createWindow();
    updateMenus();
    connect();
    // Connecting to a hub takes a moment; say so only when it takes longer.
    setTimeout(() => win && !win.isVisible() && state.page && show(state), 700);
    app.on("activate", showWindow);
    if (app.isPackaged) {
      setTimeout(lookForUpdate, 10_000);
      setInterval(lookForUpdate, 60 * 60 * 1000);
    }
  });
  // On macOS it stays in the menu bar, so this machine stays a node. Many Linux desktops show no
  // tray, where an app without a window couldn't be found again: there, closing quits.
  app.on("window-all-closed", () => {
    if (!MAC) app.quit();
  });
  app.on("before-quit", () => (quitting = true));
  app.on("will-quit", stopOwn);
}
