const { ipcRenderer, webFrame } = require("electron");

// Runs only in the isolated world. No bridge is exported to the client.
ipcRenderer.once("pair", async (_event, ticket) => {
  let session;
  // Pass on what the daemon says is wrong, such as a locked database, but
  // never a text with a key in it.
  const refused = async (response) => {
    const message =
      response.status === 401
        ? "rvw serve did not accept this window. Try again."
        : (await response.json()).error.message;
    const secret = [ticket, session].some((key) => key && message.includes(key));
    ipcRenderer.send("paired", false, secret ? "" : message);
  };
  try {
    const post = (path, body, headers) =>
      fetch(path, {
        method: "POST",
        credentials: "omit",
        mode: "same-origin",
        redirect: "error",
        body,
        headers,
      });
    session = localStorage.getItem("rvw.browser");
    if (session) {
      const check = await post("/owner/get_setting", '{"setting":"review.default_mode"}', {
        "X-Rvw-Browser": session,
        "Content-Type": "application/json",
      });
      if (check.ok) return ipcRenderer.send("paired", true);
      if (check.status !== 401) return await refused(check);
    }
    const response = await post("/pair", ticket);
    if (!response.ok) return await refused(response);
    localStorage.setItem("rvw.browser", (await response.json()).session);
    ipcRenderer.send("paired", true);
  } catch {
    ipcRenderer.send("paired", false);
  }
});

// A daemon that ends can take a part of the page along, and the next one can have
// it under another name. The window loads the page again.
document.addEventListener(
  "error",
  ({ target }) => {
    if (document.readyState !== "complete" && /^(script|link)$/.test(target.localName))
      ipcRenderer.send("cut");
  },
  true,
);

ipcRenderer.on("updated", () => document.dispatchEvent(new Event("rvw-updated")));
ipcRenderer.on("stopped", (_event, detail) => {
  document.dispatchEvent(new CustomEvent("rvw-stopped", { detail }));
  // The error page of the browser and a page that lost its script have no notices. They
  // show the dark colour of the window behind them. A page that is still loading comes up,
  // and is told then.
  if (document.readyState !== "complete" || document.querySelector("#root > *")) return;
  document.body.textContent = detail;
  document.body.style = "margin: 64px; font: 16px sans-serif; color: #ddd; background: #282c34";
});

// The system asks the person for the folder, and the page opens it.
document.addEventListener("rvw-choose_folder", async () => {
  const detail = await ipcRenderer.invoke("choose-folder");
  if (detail) document.dispatchEvent(new CustomEvent("rvw-folder", { detail }));
});

// The place that the page is left at. The window can be gone right after.
document.addEventListener("rvw-left", ({ detail }) => ipcRenderer.sendSync("left", detail));

// Someone began to type in the page before the next one arrived.
document.addEventListener("rvw-stay", () => ipcRenderer.send("stay"));

// The page asks for zoom from its own shortcuts and commands.
for (const way of ["in", "out", "reset"]) {
  document.addEventListener(`rvw-zoom_${way}`, () => ipcRenderer.send("zoom", way));
}
document.addEventListener("rvw-zoom_keys", (event) =>
  ipcRenderer.send("zoom-keys", new Map(JSON.parse(event.detail))),
);

// Linux and Windows: draw the window buttons here, so that every page the window
// shows has them. window.css gives them their look.
const option = "--window-buttons=";
const layout = process.argv.find((arg) => arg.startsWith(option))?.slice(option.length);
const looks = {
  minimize: ["Minimize", "M6 12h12"],
  maximize: ["Maximize", "M6 6h12v12H6z"],
  restore: ["Restore", "M9 9V6h9v9h-3M6 9h9v9H6z"],
  close: ["Close window", "M6 6l12 12M6 18 18 6"],
};

function windowButton(action) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = action;
  const show = (look) => {
    const [title, path] = looks[look];
    button.title = title;
    button.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none"
      stroke="currentColor" stroke-width="1.7" aria-hidden="true"><path d="${path}"/></svg>`;
  };
  show(action);
  if (action === "maximize") {
    ipcRenderer.on("window-zoomed", (_event, zoomed) => show(zoomed ? "restore" : action));
  }
  // Leave the focus in the draft or the code, as a title bar does.
  button.addEventListener("mousedown", (event) => event.preventDefault());
  button.addEventListener("click", (event) => {
    if (event.isTrusted) ipcRenderer.send("window-action", action);
  });
  return button;
}

function drawWindowButtons() {
  const root = document.documentElement;
  root.classList.add("window-controls");
  const groups = layout.split(":", 2).map((side, index) => {
    const names = side
      .split(",")
      .filter((name) => ["minimize", "maximize", "close"].includes(name));
    const at = index ? "right" : "left";
    root.style.setProperty(`--buttons-${at}`, names.length);
    const group = document.createElement("div");
    group.className = "windowButtons bar";
    // Placed here for a page without the client's styles, such as a load error.
    Object.assign(group.style, {
      position: "fixed",
      top: 0,
      [at]: 0,
      display: "flex",
      zIndex: 9,
    });
    group.append(...names.map(windowButton));
    return group;
  });
  root.append(...groups);
  // Zoomed out, the bar keeps its height on the screen, clear of the resize edge.
  const fit = () =>
    root.style.setProperty("--buttons-height", `${40 / webFrame.getZoomFactor()}px`);
  addEventListener("resize", fit);
  fit();
  // Everything outside an open modal dialog is inert, so move into it.
  document.addEventListener(
    "beforetoggle",
    ({ target, newState }) => {
      if (target.localName !== "dialog") return;
      const open = [...document.querySelectorAll("dialog:modal")].filter((el) => el !== target);
      (newState === "open" ? target : (open.at(-1) ?? root)).append(...groups);
    },
    true,
  );
}

// Keep browser tabs and macOS fullscreen windows on the regular layout.
const controls = navigator.windowControlsOverlay;
document.addEventListener(
  "DOMContentLoaded",
  () => {
    if (layout !== undefined) {
      drawWindowButtons();
      return;
    }
    if (!controls) return;
    const update = () =>
      document.documentElement.classList.toggle("window-controls", controls.visible);
    controls.addEventListener("geometrychange", update);
    update();
  },
  { once: true },
);
