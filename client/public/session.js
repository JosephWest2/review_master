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

export async function owner(action, input, signal) {
  const session = localStorage.getItem(storageKey);
  if (!session) throw Error(unpaired);
  const inbox = action === "inbox";
  const path = inbox
    ? `inbox/${encodeURIComponent(input.after)}`
    : encodeURIComponent(action);
  const body = inbox ? undefined : JSON.stringify(input);
  // These are for the daemon also when the page goes away. The browser takes 64 KiB of
  // such requests together.
  const outlives =
    /^(viewer_close|check_item|check_range|choices)$/.test(action) ||
    input?.mark;
  const response = await fetch(`/owner/${path}`, {
    signal,
    keepalive: !!outlives && body.length < 20_000,
    method: inbox ? "GET" : "POST",
    mode: "same-origin",
    credentials: "omit",
    redirect: "error",
    headers: { "X-Rvw-Browser": session, "Content-Type": "application/json" },
    body,
  });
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
