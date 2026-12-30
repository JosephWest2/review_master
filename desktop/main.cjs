const { app, BrowserWindow, Menu, dialog, ipcMain, screen, session, shell } = require("electron");
const { execFileSync } = require("node:child_process");
const { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { connect } = require("node:net");
const { join } = require("node:path");
const { createInterface } = require("node:readline");
const { PassThrough } = require("node:stream");
const { setTimeout: sleep } = require("node:timers/promises");

const mac = process.platform === "darwin";
app.setName("Review Master");
app.enableSandbox();
if (process.platform === "linux") {
  app.setDesktopName("review-master.desktop");
  app.commandLine.appendSwitch("class", "review-master");
}

// Its message is for the person. Other exceptions might include pairing data, so
// `fail` never shows them.
class Reason extends Error {}

let leaving = false;
let log = "the daemon log";
function fail(error) {
  if (leaving) return;
  leaving = true;
  const reason = error instanceof Reason ? error.message : `See ${log} and try again.`;
  const title = "Could not open Review Master";
  console.error(`${title}. ${reason}`);
  // Started from an icon, the person sees no terminal. Nobody could close the box
  // without a display, or when a debugger drives the app.
  const display = mac || process.env.DISPLAY || process.env.WAYLAND_DISPLAY;
  if (!display || app.commandLine.hasSwitch("remote-debugging-port")) return app.exit(1);
  app.whenReady().then(() => {
    dialog.showErrorBox(title, reason);
    app.exit(1);
  });
}

// The page of the first window while the app starts. One that hangs, or whose
// process takes long to end, sends no event, so ask it before blaming the daemon.
let page;
const pageDied = () => new Reason("The page of the window stopped working. Try again.");
const pageAnswers = async () => !page || page.isDestroyed() || !!(await ask(page, "true"));

// What a page says, or nothing when it hangs or its process ended.
async function ask(contents, script) {
  const late = new Promise((done) => setTimeout(done, 2000));
  try {
    return await Promise.race([contents.mainFrame.executeJavaScript(script), late]);
  } catch {}
}

const stopped = () => new Reason(`rvw serve stopped. See ${log} and try again.`);

// The data directory, once the daemon runs. A command that starts the app has a daemon
// already and names its directory.
function start() {
  const given = app.commandLine.getSwitchValue("rvw-data");
  if (given) return given;
  const rvw = join(process.resourcesPath, "rvw");
  try {
    return JSON.parse(execFileSync(rvw, ["desktop"], { encoding: "utf8", stdio: "pipe" }));
  } catch (error) {
    if (error.syscall) throw new Reason(`Cannot run ${rvw}. Install Review Master again.`);
    const reason = error.stderr?.trim().replace(/^rvw: /, "");
    throw reason ? new Reason(reason) : error;
  }
}

function webURL(raw) {
  const url = URL.parse(raw);
  if (!url || url.username || url.password || !["http:", "https:"].includes(url.protocol)) {
    return null;
  }
  return url;
}

// The private control socket is only for this user and data directory. What it
// says is the address of the daemon, or nothing where none answers.
async function greet(data) {
  const socket = connect(join(data, "daemon.sock"));
  // An error of the socket ends the lines, and does not go on to who reads them.
  const input = createInterface({ input: socket.pipe(new PassThrough()) });
  socket.on("error", () => {});
  const closed = new Promise((done) => socket.once("close", done));
  closed.then(() => input.close());
  const lines = input[Symbol.asyncIterator]();
  socket.write("desktop\n");
  const { value: build } = await lines.next();
  const { value, done } = await lines.next();
  if (done) return null;
  const { origin, ticket, asked } = JSON.parse(value);
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(origin)) throw Error();
  return { socket, closed, lines, build, origin, ticket, asked };
}

// The daemon that takes the place of one that ended. `rvw` leaves a mark when it
// starts another build. Without it the daemon was stopped, and there is none. If the
// other build does not start, the next `rvw` command can still bring a daemon.
async function successor(data, missing) {
  const mark = join(data, "replacing");
  const late = Date.now() + 15_000;
  let coming = false;
  for (let told = false; ; await sleep(told ? 200 : 20)) {
    // The mark goes once the new socket is there, so look at it first.
    const marked = existsSync(mark);
    coming ||= marked;
    const daemon = await greet(data);
    if (daemon || !coming) return daemon;
    if (!told && (!marked || Date.now() > late)) {
      told = true;
      missing();
    }
  }
}

// Without a daemon nothing leaves the page: anyone could take its port meanwhile
// and be sent the session. A page that is to be loaded waits for the next daemon,
// because a load that is cancelled leaves an error page in place of the old one.
function restrict(contents, origin, connected, ready) {
  const session = contents.session;
  // Async selection copy can span several pages. Permit plain clipboard
  // writes from the local viewer only. Reads keep the default denial.
  session.setPermissionRequestHandler((source, permission, answer, details) => {
    answer(
      permission === "clipboard-sanitized-write" &&
        source === contents &&
        details.isMainFrame &&
        webURL(details.requestingUrl)?.origin === origin,
    );
  });
  session.setPermissionCheckHandler(() => false);
  session.on("will-download", (event) => event.preventDefault());
  session.webRequest.onBeforeRequest(async ({ url, resourceType }, answer) => {
    if (url === NOWHERE) return answer({});
    const own = webURL(url)?.origin === origin;
    if (own && resourceType === "mainFrame") {
      do await ready();
      while (!connected());
    }
    answer({ cancel: !own || !connected() });
  });
  session.webRequest.onBeforeSendHeaders(({ requestHeaders }, answer) => {
    requestHeaders["X-Rvw-Window"] = "1";
    answer({ requestHeaders });
  });
  const external = (url) => {
    if (url && url.origin !== origin) shell.openExternal(url.href).catch(() => {});
  };
  contents.on("will-frame-navigate", (event) => {
    const url = webURL(event.url);
    if (event.isMainFrame && url?.origin === origin) return;
    if (!event.isMainFrame && url?.href === `${origin}/diagram.html`) return;
    event.preventDefault();
    if (event.isMainFrame) external(url);
  });
  contents.on("will-redirect", (event) => {
    if (!event.isMainFrame || webURL(event.url)?.origin !== origin) event.preventDefault();
  });
  contents.setWindowOpenHandler(({ url: raw }) => {
    const url = webURL(raw);
    // Text from a repository can link to any address of the daemon. One that is not a page
    // of the app would leave the window without it.
    const page = url?.origin === origin && /^\/(r\/.+)?$/.test(url.pathname);
    if (page) contents.loadURL(url.href).catch(() => {});
    else external(url);
    return { action: "deny" };
  });
}

// Neither the URL nor the renderer command line carries the ticket. Nothing is
// exposed to the page.
async function pair(contents, ticket) {
  await new Promise((resolve, reject) => {
    // The limit on the whole start ends a wait for an answer that never comes.
    ipcMain.once("paired", (event, ok, reason) => {
      if (event.sender !== contents || event.senderFrame !== contents.mainFrame) reject();
      else if (ok) resolve();
      else reject(reason && new Reason(reason));
    });
    contents.send("pair", ticket);
  });
}

// A download, and `restrict` refuses those. Loading it takes the place of a load that is
// under way and leaves the page as it is. `contents.stop()` would also cut the page's own
// requests, such as the one that saves a draft.
const NOWHERE = "data:application/octet-stream,";

// Resolves once the page is there, or with "offered" when the one before it stays
// because someone began to type in it. `loadURL` also settles on what the page before
// it does: that one can still finish, or be stopped by this one.
function open(contents, { href }) {
  return new Promise((resolve, reject) => {
    let arrived = false;
    let how;
    const listeners = {
      "did-navigate": () => {
        arrived = true;
        how = undefined;
      },
      whole: () => arrived && settle(),
      // If the page still arrives, it goes on to its usual end.
      stay: async () => {
        if (arrived) return;
        how = "offered";
        await contents.loadURL(NOWHERE).catch(() => {});
        if (!arrived) settle();
      },
      // Something else that the person opened took its place.
      "did-fail-load": (_event, code, _description, url, isMainFrame) => {
        if (isMainFrame && url === href && code === -3) settle();
      },
      // A crash also ends the load that was to take the place of the page.
      "open-again": () => contents.loadURL(href).catch(() => {}),
      // The next page that is opened takes the place of this one.
      "crashed-again": () => settle(),
      // A page that came without its script leaves the window as it is.
      "gave-up": () => settle(arrived ? undefined : Error("The page did not load")),
    };
    function settle(error) {
      for (const [event, listener] of Object.entries(listeners)) contents.off(event, listener);
      if (error) reject(error);
      else resolve(how);
    }
    for (const [event, listener] of Object.entries(listeners)) contents.on(event, listener);
    contents.loadURL(href).catch(() => {});
  });
}

// The installed reader has no application menu. Use native page zoom so
// the whole window, including text fields and dialogs, scales together.
const levels = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];
function zoom(contents, way) {
  const current = Math.round(contents.getZoomFactor() * 100);
  const next =
    way === "in"
      ? levels.find((level) => level > current)
      : way === "out"
        ? levels.findLast((level) => level < current)
        : 100;
  if (next !== undefined) contents.setZoomFactor(next / 100);
}
ipcMain.on("zoom", ({ sender }, way) => zoom(sender, way));
ipcMain.on("stay", ({ sender }) => sender.emit("stay"));

// The page says which keys zoom, once it has the settings. They work whatever it
// is doing, and also on a page that failed to load.
let zoomKeys = new Map();
try {
  const { zoom_in, zoom_out, zoom_reset } = require("./shortcuts.json").General;
  zoomKeys = new Map(
    Object.entries({ in: zoom_in, out: zoom_out, reset: zoom_reset }).flatMap(([way, [, , keys]]) =>
      keys.map((key) => [key, way]),
    ),
  );
} catch {
  // The window opens without the file, and the page brings the keys.
}
ipcMain.on("zoom-keys", (_event, keys) => {
  zoomKeys = keys;
});

// The name of a key, as `pressed` in the client writes it.
function pressed({ key, code, alt, control, meta, shift }) {
  if (mac && alt && (key === "Dead" || /^[^ -~]$/u.test(key)))
    key = /^(?:Key|Digit)(.)$/.exec(code)?.[1] ?? key;
  const cased = key === " " || key.toLowerCase() !== key.toUpperCase();
  const name = key === " " ? "Space" : [...key].length === 1 ? key.toLowerCase() : key;
  return `${alt ? "Alt-" : ""}${control || meta ? "Ctrl-" : ""}${shift && cased ? "Shift-" : ""}${name}`;
}

function zoomShortcuts(contents) {
  // A held key goes on with what its first press began.
  let zooming = false;
  contents.on("before-input-event", (event, input) => {
    if (input.type !== "keyDown" || input.isComposing) return;
    const way = zoomKeys.get(pressed(input));
    zooming = !!way && (zooming || !input.isAutoRepeat);
    if (!zooming) return;
    event.preventDefault();
    zoom(contents, way);
  });
}

// Which window buttons this desktop shows, as GTK writes it: "left:right".
// Desktops that keep this in their own settings are asked. Others, such as KDE,
// may write it to GTK's settings file. Without either, show all three.
function buttonLayout() {
  const { XDG_CURRENT_DESKTOP = "", XDG_CONFIG_HOME } = process.env;
  const schema = /cinnamon/i.test(XDG_CURRENT_DESKTOP)
    ? "org.cinnamon.desktop.wm.preferences"
    : /mate/i.test(XDG_CURRENT_DESKTOP)
      ? "org.mate.Marco.general"
      : /gnome|unity|budgie|pantheon/i.test(XDG_CURRENT_DESKTOP)
        ? "org.gnome.desktop.wm.preferences"
        : null;
  try {
    if (schema) {
      return execFileSync("gsettings", ["get", schema, "button-layout"], {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
        timeout: 500,
      }).replace(/['"\n]/g, "");
    }
  } catch {}
  try {
    const config = XDG_CONFIG_HOME || join(app.getPath("home"), ".config");
    const settings = readFileSync(join(config, "gtk-3.0/settings.ini"), "utf8");
    const layout = settings.match(/^\s*gtk-decoration-layout\s*=(.*)$/m);
    if (layout) return layout[1].trim();
  } catch {}
  return ":minimize,maximize,close";
}

// The preload draws the buttons and is the only sender. The page has no way to ask.
function windowButtons(window) {
  const contents = window.webContents;
  const actions = new Map([
    ["minimize", () => window.minimize()],
    [
      "maximize",
      () => {
        if (window.isFullScreen()) window.setFullScreen(false);
        else if (window.isMaximized()) window.unmaximize();
        else window.maximize();
      },
    ],
    ["close", () => window.close()],
  ]);
  contents.ipc.on("window-action", (_event, action) => actions.get(action)?.());
  const update = () =>
    window.isDestroyed() ||
    contents.send("window-zoomed", window.isMaximized() || window.isFullScreen());
  for (const change of ["maximize", "unmaximize", "enter-full-screen", "leave-full-screen"]) {
    window.on(change, update);
  }
  contents.on("dom-ready", update);
}

// A page that crashed loads again, and one that crashes again soon after does not. That
// one and a page that hangs cannot answer their own close button. macOS draws its own.
function recover(window, connected) {
  let question;
  let last = Number.NEGATIVE_INFINITY;
  const ask = async (message, keep, resume) => {
    if (question || mac) return;
    question = new AbortController();
    const { signal } = question;
    const { response } = await dialog.showMessageBox(window, {
      signal,
      type: "warning",
      message,
      buttons: [keep, "Close window"],
      cancelId: 0,
    });
    question = undefined;
    if (window.isDestroyed() || signal.aborted) return;
    if (response === 1) window.destroy();
    else resume?.();
  };
  const contents = window.webContents;
  // Nothing is left to ask about a page that works again.
  contents.on("whole", () => question?.abort());
  window.on("responsive", () => question?.abort());
  const crashed = () => ask("The page stopped working.", "Reload", () => contents.reload());
  contents.on("render-process-gone", (_event, { reason }) => {
    if (reason === "clean-exit") return;
    const again = performance.now() - last < 60_000;
    last = performance.now();
    if (again && connected()) {
      contents.emit("crashed-again");
      crashed();
      return;
    }
    if (!contents.emit("open-again")) contents.reload();
    // That load waits for a daemon, and there is nothing to see until then.
    if (!connected())
      ask(
        "The page stopped working, and Review Master is not running. The page comes back once you run rvw or open Review Master again.",
        "Wait",
      );
  });
  // The page can crash while the person decides to wait for it.
  window.on("unresponsive", () =>
    ask("The page is not responding.", "Wait", () => contents.isCrashed() && crashed()),
  );
}

// How the window was when it was closed. If an end of its title bar is on no screen, it
// moves into view, and one that is on no screen at all opens as a new one. A page that
// does not open is not tried again.
function remembered(file) {
  try {
    const { path, maximized, bounds } = JSON.parse(readFileSync(file, "utf8"));
    rmSync(file);
    const { x, y, width, height } = bounds;
    const seen = [x, x + width].every((end) =>
      screen
        .getAllDisplays()
        .some(
          ({ bounds: b }) => end >= b.x && end <= b.x + b.width && y >= b.y && y < b.y + b.height,
        ),
    );
    if (seen) return { path, maximized, bounds };
    const { workArea: a } = screen.getDisplayMatching(bounds);
    if (!(x < a.x + a.width && x + width > a.x && y < a.y + a.height && y + height > a.y))
      return { path, maximized };
    bounds.width = Math.min(width, a.width);
    bounds.height = Math.min(height, a.height);
    bounds.x = Math.min(Math.max(x, a.x), a.x + a.width - bounds.width);
    bounds.y = Math.min(Math.max(y, a.y), a.y + a.height - bounds.height);
    return { path, maximized, bounds };
  } catch {
    return {};
  }
}

function raise(window) {
  if (window.isMinimized()) window.restore();
  window.show();
  window.focus();
}

async function run() {
  const data = start();
  log = join(data, "daemon.log");
  const profile = join(data, "desktop");
  try {
    mkdirSync(profile, { recursive: true, mode: 0o700 });
  } catch ({ code }) {
    throw new Reason(
      `Cannot create ${profile} (${code}). Check the permissions of its directory and the free space, and try again.`,
    );
  }
  app.setPath("userData", profile);
  app.setPath("sessionData", profile);
  const link = process.argv.find((arg) => arg.startsWith("http://"));
  if (!app.requestSingleInstanceLock({ link })) {
    app.quit();
    return;
  }

  let last;
  // The page that a command waits for. It opens first.
  let asked;
  // Queue launches even while the first window is still pairing.
  const initialized = Promise.withResolvers();
  let queue = initialized.promise;
  function show({ link, path, first = false } = {}) {
    queue = queue.then(async ({ window, origin }) => {
      const url = webURL(link);
      if (
        url?.origin === origin &&
        /^\/r\/rv_[\da-fA-F]{1,16}(\/[a-zA-Z0-9_-]+)?$/.test(url.pathname)
      ) {
        path = url.pathname;
      }
      if (first) path = asked ?? path ?? last.path ?? "/";
      let how;
      if (path) {
        const page = webURL(origin + path);
        if (!path.startsWith("/") || page?.origin !== origin) throw Error();
        // A page in which someone is typing offers the new one, and stays.
        const event = `new CustomEvent("rvw-open", { cancelable: true, detail: ${JSON.stringify(path)} })`;
        const stays =
          !first && (await ask(window.webContents, `document.dispatchEvent(${event})`)) === false;
        how = stays ? "offered" : await open(window.webContents, page);
        // The hidden pairing page precedes the reader's own jump history.
        if (first) {
          const history = window.webContents.navigationHistory;
          if (history.getEntryAtIndex(0)?.url === `${origin}/health`) history.removeEntryAtIndex(0);
        }
      }
      if (first && last.maximized) window.maximize();
      raise(window);
      return { window, origin, how };
    });
    return queue;
  }
  const opened = show({ link, first: true });
  app.on("second-instance", (_event, _argv, _cwd, data) => show({ link: data.link }).catch(fail));
  app.on("activate", () => show().catch(fail));
  app.on("window-all-closed", () => {
    // Another start that comes now finds no window, and is not told of an error.
    leaving = true;
    app.quit();
  });

  let started = false;
  let connected = false;
  let ready = Promise.withResolvers();
  function follow({ closed }) {
    connected = true;
    ready.resolve();
    closed.then(() => {
      connected = false;
      ready = Promise.withResolvers();
      if (!started) fail(stopped());
    });
  }
  const limit = setTimeout(async () => {
    const answers = await pageAnswers();
    if (started) return;
    if (!answers) return fail(pageDied());
    fail(
      new Reason(
        `rvw serve is running but did not answer in time. See ${log} and try again. If that does not help, end that process.`,
      ),
    );
  }, 30_000);
  const first = await greet(data);
  if (!first) throw stopped();
  follow(first);
  const { origin } = first;
  if (first.asked) asked = (await first.lines.next()).value;

  await app.whenReady();
  Menu.setApplicationMenu(null);
  // Chromium would download a dictionary from Google for each of these, also with the
  // checker off. macOS checks spelling without one.
  if (!mac) session.defaultSession.setSpellCheckerLanguages([]);
  const saved = join(profile, "window.json");
  last = remembered(saved);
  const window = new BrowserWindow({
    width: 1280,
    height: 840,
    ...last.bounds,
    titleBarStyle: "hidden",
    ...(mac && {
      titleBarOverlay: { height: 40 },
      trafficLightPosition: { x: 14, y: 13 },
    }),
    backgroundColor: "#282c34",
    show: false,
    icon: join(__dirname, "review-master.png"),
    webPreferences: {
      preload: join(__dirname, "preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      devTools: false,
      ...(!mac && {
        additionalArguments: [`--window-buttons=${buttonLayout()}`],
      }),
    },
  });
  restrict(
    window.webContents,
    origin,
    () => connected,
    () => ready.promise,
  );
  // The daemon can end when it was already asked for the page or a part of it, a
  // moment before that shows here. The page loads again, and waits for the next one.
  // `open` waits for that too: Electron drops a page that is opened as another one is
  // about to be shown.
  let tries = 0;
  let whole = true;
  const lost = () => {
    whole = false;
  };
  window.webContents.on("did-navigate", () => {
    whole = true;
  });
  window.webContents.on("did-fail-load", (_event, code, _description, _url, isMainFrame) => {
    if (isMainFrame && code !== -3) lost();
  });
  ipcMain.on("cut", lost);
  window.webContents.on("did-finish-load", () => {
    if (whole) {
      tries = 0;
      window.webContents.emit("whole");
    } else if (tries === 5) {
      window.webContents.emit("gave-up");
    } else {
      tries++;
      window.webContents.reload();
    }
  });
  zoomShortcuts(window.webContents);
  // Fill the window with the page's own colour while it is being resized.
  window.webContents.on("did-change-theme-color", (_event, color) => {
    if (color && !window.isDestroyed()) window.setBackgroundColor(color);
  });
  if (!mac) windowButtons(window);
  ipcMain.handle("choose-folder", async () => {
    const { filePaths } = await dialog.showOpenDialog(window, { properties: ["openDirectory"] });
    return filePaths[0];
  });
  // Nobody sees this page yet, so there is nothing to reload or to wait for.
  const died = (_event, { reason }) => {
    if (reason !== "clean-exit") fail(pageDied());
  };
  page = window.webContents;
  page.on("render-process-gone", died);
  // Start on a script-free, same-origin document.
  await page.loadURL(`${origin}/health`);
  if (page.getURL() !== `${origin}/health`) throw Error();
  await pair(page, first.ticket);
  initialized.resolve({ window, origin });
  await opened;
  started = true;
  clearTimeout(limit);
  page.off("render-process-gone", died);
  page = null;
  recover(window, () => connected);
  const remember = (place) => {
    try {
      const { pathname, hash } = new URL(window.webContents.getURL());
      const at = place ? `${hash ? "&" : "#"}place=${encodeURIComponent(place)}` : "";
      const state = {
        path: pathname + hash + at,
        maximized: window.isMaximized(),
        bounds: window.getNormalBounds(),
      };
      writeFileSync(saved, JSON.stringify(state));
    } catch {
      // The next window opens as a new one.
    }
  };
  let closing = false;
  // The page says where it is right after this, if it answers.
  window.on("close", () => {
    closing = true;
    remember();
  });
  ipcMain.on("left", (event, place) => {
    if (closing) remember(place);
    event.returnValue = true;
  });
  // What each page is told: the shell stays the old one until the app is opened again.
  let news;
  const tell = () => news && !window.isDestroyed() && window.webContents.send(...news);
  window.webContents.on("did-finish-load", tell);
  if (asked) first.socket.write("+");
  for (let next = first; next; ) {
    for await (const path of next.lines) {
      // This load can wait for the next daemon, which is looked for below.
      const shown = show({ path });
      shown.catch(fail);
      const { how } = (await Promise.race([shown, next.closed])) || {};
      next.socket.write(how === "offered" ? "-" : "+");
    }
    await next.closed;
    next = await successor(data, () => {
      const text = `The update did not start. See ${log}. This window goes on once you run rvw or open Review Master again.`;
      news = ["stopped", text];
      tell();
    });
    if (!next) break;
    if (next.origin !== origin) {
      // This end closes no window, so the page is told that it is left.
      closing = true;
      remember();
      await ask(window.webContents, 'dispatchEvent(new Event("beforeunload"))');
      throw new Reason("Review Master was updated and has another address now. Open it again.");
    }
    // The page has its session, and goes on by itself once it is let through.
    follow(next);
    news = next.build !== first.build && ["updated"];
    tell();
  }
  leaving = true;
  app.quit();
}

// A load that fails can be the first sign of a dead page.
run().catch(async (error) =>
  fail(error instanceof Reason || (await pageAnswers()) ? error : pageDied()),
);
