const storageKey = "rvw.browser";

export async function pair() {
  const [ticket, review] = location.hash.slice(1).split("/");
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
  location.replace(/^rv_[0-9a-f]+$/.test(review) ? `/r/${review}` : "/");
}

export async function owner(action, input) {
  const session = localStorage.getItem(storageKey);
  if (!session) throw Error("Run rvw open to pair this browser.");
  const response = await fetch(`/owner/${encodeURIComponent(action)}`, {
    method: "POST",
    mode: "same-origin",
    credentials: "omit",
    redirect: "error",
    headers: { "X-Rvw-Browser": session, "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (response.status === 401 && localStorage.getItem(storageKey) === session)
    localStorage.removeItem(storageKey);
  return response;
}
