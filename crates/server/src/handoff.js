import { owner } from "/session.js";

try {
  const response = await owner("open_link", { path: location.pathname });
  if (!response.ok || !(await response.json()).opened) throw Error();
  document.body.textContent = "Opened in the Review Master window. You can close this tab.";
} catch {
  // The window may have closed between the navigation and the POST.
  location.replace(`${location.pathname}?browser`);
}
