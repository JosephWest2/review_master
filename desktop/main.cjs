const { app, BrowserWindow, Menu, ipcMain, shell } = require("electron");
const { execFileSync } = require("node:child_process");
const { mkdirSync } = require("node:fs");
const { connect } = require("node:net");
const { join } = require("node:path");
const { createInterface } = require("node:readline");

app.setName("Review Master");
app.enableSandbox();
if (process.platform === "linux") {
  app.setDesktopName("review-master.desktop");
  app.commandLine.appendSwitch("class", "review-master");
}

function fail() {
  // Never print exceptions that might include pairing data.
  console.error("Could not open Review Master. Check the daemon log and try again.");
  app.exit(1);
}

function webURL(raw) {
  const url = URL.parse(raw);
  if (!url || url.username || url.password || !["http:", "https:"].includes(url.protocol)) {
    return null;
  }
  return url;
}

function restrict(contents, origin) {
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
  session.webRequest.onBeforeRequest(({ url }, answer) => {
    answer({ cancel: webURL(url)?.origin !== origin });
  });
  session.webRequest.onBeforeSendHeaders(({ requestHeaders, resourceType }, answer) => {
    if (resourceType === "mainFrame") requestHeaders["X-Rvw-Window"] = "1";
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
    if (url?.origin === origin) contents.loadURL(url.href).catch(() => {});
    else external(url);
    return { action: "deny" };
  });
}

async function pair(contents, origin, ticket) {
  // Start on a script-free, same-origin document. Neither the URL nor the
  // renderer command line carries the ticket. Nothing is exposed to the page.
  const url = `${origin}/health`;
  await contents.loadURL(url);
  if (contents.getURL() !== url) throw Error();
  await new Promise((resolve, reject) => {
    const timer = setTimeout(reject, 10000);
    ipcMain.once("paired", (event, ok) => {
      clearTimeout(timer);
      if (event.sender === contents && event.senderFrame === contents.mainFrame && ok) resolve();
      else reject();
    });
    contents.send("pair", ticket);
  });
}

// The installed reader has no application menu. Use native page zoom so
// the whole window, including text fields and dialogs, scales together.
function zoomShortcuts(contents) {
  const levels = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];
  contents.on("before-input-event", (event, input) => {
    if (input.type !== "keyDown" || input.isComposing || input.alt) return;
    const command = process.platform === "darwin" && input.meta;
    if (!(input.control || command) || (input.meta && input.control)) return;
    const plus = input.key === "+" || input.key === "=" || input.code === "NumpadAdd";
    const minus = input.key === "-" || input.code === "NumpadSubtract";
    if (!plus && !minus && input.key !== "0") return;
    event.preventDefault();
    const current = Math.round(contents.getZoomFactor() * 100);
    const next = plus
      ? levels.find((level) => level > current)
      : minus
        ? levels.findLast((level) => level < current)
        : 100;
    if (next !== undefined) contents.setZoomFactor(next / 100);
  });
}

function raise(window) {
  if (window.isMinimized()) window.restore();
  window.show();
  window.focus();
}

async function run() {
  const rvw = join(process.resourcesPath, "rvw");
  const data = JSON.parse(execFileSync(rvw, ["desktop"], { encoding: "utf8" }));
  const profile = join(data, "desktop");
  mkdirSync(profile, { recursive: true, mode: 0o700 });
  app.setPath("userData", profile);
  app.setPath("sessionData", profile);
  const link = process.argv.find((arg) => arg.startsWith("http://"));
  if (!app.requestSingleInstanceLock({ link })) {
    app.quit();
    return;
  }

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
      if (first) path ??= "/";
      if (path) {
        if (!path.startsWith("/") || webURL(origin + path)?.origin !== origin) throw Error();
        await window.loadURL(origin + path);
        // The hidden pairing page precedes the reader's own jump history.
        if (first) {
          const history = window.webContents.navigationHistory;
          if (history.getEntryAtIndex(0)?.url === `${origin}/health`) history.removeEntryAtIndex(0);
        }
      }
      raise(window);
      return { window, origin };
    });
    return queue;
  }
  const first = show({ link, first: true });
  app.on("second-instance", (_event, _argv, _cwd, data) => show({ link: data.link }).catch(fail));
  app.on("activate", () => show().catch(fail));
  app.on("window-all-closed", () => app.quit());

  const socket = connect(join(data, "daemon.sock"));
  socket.on("error", fail);
  socket.once("close", () => app.quit());
  const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
  socket.write("desktop\n");
  await lines.next(); // the private socket's version greeting
  const { origin, ticket } = JSON.parse((await lines.next()).value);
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(origin)) throw Error();

  await app.whenReady();
  Menu.setApplicationMenu(null);
  const window = new BrowserWindow({
    width: 1280,
    height: 840,
    titleBarStyle: "hidden",
    titleBarOverlay:
      process.platform === "darwin"
        ? { height: 48 }
        : { height: 48, color: "#00000000", symbolColor: "#c3cbda" },
    ...(process.platform === "darwin" && { trafficLightPosition: { x: 14, y: 17 } }),
    backgroundColor: "#14171e",
    show: false,
    icon: join(__dirname, "review-master.png"),
    webPreferences: {
      preload: join(__dirname, "preload.cjs"),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      devTools: false,
    },
  });
  restrict(window.webContents, origin);
  zoomShortcuts(window.webContents);
  await pair(window.webContents, origin, ticket);
  initialized.resolve({ window, origin });
  await first;
  for await (const path of lines) {
    await show({ path });
    socket.write("+");
  }
}

run().catch(fail);
