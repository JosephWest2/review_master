const storageKey = "rvw.browser";

// What to do when the daemon does not know this page.
export const unpaired = navigator.userAgent.includes("Electron")
  ? "rvw serve did not accept this window. Close it and open it again."
  : "Run rvw open --browser to pair this browser.";

export async function pair() {
  const [ticket, target] = location.hash.slice(1).split("/");
  const [, review, search] = /^(.*?)(\?stylesheet=off)?$/.exec(target);
  history.replaceState(null, "", "/pair");
  const response = await fetch("/pair", {
    method: "POST",
    mode: "same-origin",
    credentials: "omit",
    redirect: "error",
    body: ticket,
  });
  if (!response.ok) throw Error("Pairing failed");
  localStorage.setItem(storageKey, (await response.json()).session);
  if (/^(explore=[a-z0-9%]+|view=vw_[a-f0-9]{32})$/i.test(review)) {
    location.replace(`/#${review}`);
    return;
  }
  const path = /^rv_[0-9a-f]+$/.test(review) ? `/r/${review}` : "/";
  location.replace(path + (search ?? ""));
}

// How much the browser lets outlive a page, all such requests together.
const most = 65_536;
let underWay = 0;
export const bytes = (text) => new TextEncoder().encode(text).length;
/** What still fits. It leaves some for `viewer_close`. */
export const room = () => most - 512 - underWay;

export async function owner(action, input, signal) {
  const session = localStorage.getItem(storageKey);
  if (!session) throw Error(unpaired);
  const inbox = action === "inbox";
  const path = inbox
    ? `inbox/${encodeURIComponent(input.after)}`
    : encodeURIComponent(action);
  const body = inbox ? undefined : JSON.stringify(input);
  // These are for the daemon also when the page goes away.
  const outlives =
    /^(viewer_close|check_item|check_range|choices)$/.test(action) ||
    input?.mark;
  const size = outlives ? bytes(body) : 0;
  const keepalive = !!outlives && underWay + size <= most;
  if (keepalive) underWay += size;
  const sent = fetch(`/owner/${path}`, {
    signal,
    keepalive,
    method: inbox ? "GET" : "POST",
    mode: "same-origin",
    credentials: "omit",
    redirect: "error",
    headers: { "X-Rvw-Browser": session, "Content-Type": "application/json" },
    body,
  });
  // The browser counts it until all of the answer is there.
  if (keepalive)
    sent
      .then((response) => response.clone().arrayBuffer())
      .catch(() => {})
      .finally(() => {
        underWay -= size;
      });
  const response = await sent;
  if (response.status === 401 && localStorage.getItem(storageKey) === session)
    localStorage.removeItem(storageKey);
  return response;
}

// Resume from the last delivered id, including after reconnecting a window.
export async function* settingsEvents(after = 0) {
  while (true) {
    const response = await owner("settings_events", { after });
    if (!response.ok) throw Error("Cannot read settings changes.");
    for (const event of (await response.json()).events) {
      after = event.id;
      yield event;
    }
  }
}
