import { owner } from "/session.js";

try {
  const response = await owner("open_link", { path: location.pathname });
  const { opened, offered } = response.ok ? await response.json() : {};
  if (!opened) throw Error();
  document.body.textContent = offered
    ? "You are typing in the Review Master window, so a notice there offers the page. You can close this tab."
    : "Opened in the Review Master window. You can close this tab.";
} catch {
  // The window may have closed between the navigation and the POST.
  location.replace(`${location.pathname}?browser`);
}
