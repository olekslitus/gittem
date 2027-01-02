// gittem desktop: a native window for the hub GUI, plus this machine's hub and node.
//
// On launch it connects to a hub already running on this machine. If there is none, it starts
// `gm hub` for a repository you pick and joins this machine as a node. What it started stops when
// the app quits; a hub you started yourself is left alone.

const { app, BrowserWindow, Menu, Notification, Tray, dialog, shell, nativeImage, session } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const { Connection, STARTING } = require("./connection");
const environment = require("./env");
const pages = require("./pages");
const { LATEST, Updates } = require("./update");

const MAC = process.platform === "darwin";
const PORT = Number(process.env.GITTEM_PORT) || 7420;
const HUB = `http://127.0.0.1:${PORT}`;
/** One picture for the window, the dock and the Linux tray; `pnpm icons` makes it from brand/icon.svg. */
const ICON = path.join(__dirname, "..", "build", "icon.png");

// Tests run a separate instance with its own folder, so they don't collide with yours.
if (process.env.GITTEM_USER_DATA) {
  app.setPath("userData", process.env.GITTEM_USER_DATA);
  app.setAppLogsPath(path.join(process.env.GITTEM_USER_DATA, "logs"));
} else if (process.platform === "linux") {
  // ~/.config/gittem is gm's: it has the person's gittem.toml.
  app.setPath("userData", path.join(app.getPath("appData"), "gittem-desktop"));
}

/** @type {BrowserWindow | null} */
let win = null;
/** @type {Tray | null} */
let tray = null;
/** Set once the app starts quitting. */
let quitting = false;

// ---------- the hub ----------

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

const connection = new Connection({
  port: PORT,
  gm: gmPath(),
  dir: app.getPath("userData"),
  logs: app.getPath("logs"),
  env: environmentForGm,
  onShow: () => {
    updateMenus();
    load();
  },
  onError: (message) => dialog.showErrorBox("gittem couldn't add the repository", message),
});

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
  await connection.connect({ repo });
}

const ACTIONS = {
  choose: chooseRepo,
  retry: () => {
    // At once, for a hub that takes its time. The GUI stays until there is something else to show.
    if (connection.state.page) win?.loadURL(pages.url(STARTING)).catch(() => {});
    return connection.connect();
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
    openOutside(url);
    return { action: "deny" };
  });
  const stay = (e, url) => {
    if (URL.canParse(url) && new URL(url).origin === HUB) return;
    e.preventDefault();
    const action = pages.action(url);
    if (!action) return openOutside(url);
    const onOwnPage = connection.state.page && win?.webContents.getURL().startsWith("data:");
    if (onOwnPage && Object.hasOwn(ACTIONS, action)) ACTIONS[action]();
  };
  win.webContents.on("will-navigate", stay);
  win.webContents.on("will-redirect", stay);
  // The hub went away between two pages.
  win.webContents.on("did-fail-load", (_e, code, _what, _url, isMainFrame) => {
    const ABORTED = -3;
    const { shown } = connection;
    if (isMainFrame && code !== ABORTED) setTimeout(() => connection.reconnectIfStill(shown), 1000);
  });
}

function openOutside(url) {
  if (/^https?:/.test(url)) shell.openExternal(url);
}

/** Loads what the connection says to show, when there is a window. */
function load() {
  if (!win) return;
  const { state } = connection;
  const first = state.open ?? state.url ?? pages.url(state.page);
  state.open = null; // picks the project once, not each time the window opens
  // Rejects when the next load cuts this one short; `did-fail-load` has the real failures.
  win.loadURL(first).catch(() => {});
}

function showWindow() {
  if (quitting) return;
  if (!win) {
    createWindow();
    load();
    return;
  }
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
}

// ---------- newer versions ----------

const openRelease = () => shell.openExternal(LATEST);

const updates = new Updates({
  version: app.getVersion(),
  config: () => connection.config(),
  configure: (change) => connection.configure(change),
  tell: (version) => {
    if (!Notification.isSupported()) return;
    const body = `This is ${app.getVersion()}. Click for the download.`;
    const n = new Notification({ title: `gittem ${version} is out`, body });
    n.on("click", openRelease);
    n.show();
  },
});

const lookForUpdate = () =>
  updates
    .look()
    .catch((e) => console.warn(`couldn't look for a newer version: ${e.message}`))
    .then(updateMenus);

// ---------- menus & tray ----------

function hubLabel() {
  const { state, own } = connection;
  if (!state.url) return "Hub: not connected";
  // The hub serves its own GUI, so another version than this app's works; say which one it is.
  const where = own.hub ? "running in this app" : `connected · ${HUB.replace("http://", "")}`;
  return `Hub: ${where} · ${state.info?.version ?? ""}`;
}

function hubMenuItems() {
  return [
    ...(updates.newer ? [{ label: `gittem ${updates.newer} is out: download…`, click: openRelease }] : []),
    { label: hubLabel(), enabled: false },
    { type: "separator" },
    { label: "Open gittem", click: showWindow },
    { label: "Choose repository…", click: chooseRepo },
    { label: "Reconnect", click: ACTIONS.retry },
    { label: "Open logs folder", click: ACTIONS.logs },
  ];
}

function updateMenus() {
  if (tray) {
    const { state, own } = connection;
    tray.setToolTip(`gittem · ${!state.url ? "not connected" : own.node ? "this machine is a node" : "connected"}`);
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
            checked: updates.on,
            click: (item) => {
              updates.on = item.checked;
              lookForUpdate();
            },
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
    connection.connect();
    // Connecting to a hub takes a moment; say so only when it takes longer.
    setTimeout(() => connection.state.page === STARTING && win && !win.isVisible() && load(), 700);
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
  app.on("will-quit", () => connection.close());
}
