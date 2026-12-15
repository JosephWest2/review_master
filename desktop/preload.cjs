// Runs only in the isolated world. No bridge is exported to the client.
if (location.pathname === "/health") {
  const { ipcRenderer } = require("electron");
  ipcRenderer.once("pair", async (_event, ticket) => {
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
      const session = localStorage.getItem("rvw.browser");
      if (session) {
        const check = await post("/owner/get_setting", '{"setting":"review.default_mode"}', {
          "X-Rvw-Browser": session,
          "Content-Type": "application/json",
        });
        if (check.ok) return ipcRenderer.send("paired", true);
        if (check.status !== 401) throw Error();
      }
      const response = await post("/pair", ticket);
      if (!response.ok) throw Error();
      localStorage.setItem("rvw.browser", (await response.json()).session);
      ipcRenderer.send("paired", true);
    } catch {
      ipcRenderer.send("paired", false);
    }
  });
}

// Keep browser tabs and fullscreen windows on the regular layout.
const controls = navigator.windowControlsOverlay;
if (controls) {
  document.addEventListener(
    "DOMContentLoaded",
    () => {
      const update = () =>
        document.documentElement.classList.toggle("window-controls", controls.visible);
      controls.addEventListener("geometrychange", update);
      update();
    },
    { once: true },
  );
}
