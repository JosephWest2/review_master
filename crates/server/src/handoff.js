import { owner } from "/session.js";

const root = document.getElementById("root");
const { reader } = document.querySelector("script[data-reader]").dataset;

// Only a new navigation goes to the window. A reload, Back, and a tab that the browser
// brings back stay here.
async function handedOver() {
  const [{ type }] = performance.getEntriesByType("navigation");
  if (type !== "navigate") return false;
  root.textContent = "Opening review…";
  const response = await owner("open_link", { path: location.pathname });
  return response.ok && (await response.json()).opened;
}

// The window may have closed between the navigation and the POST.
if (await handedOver().catch(() => false)) {
  document.body.style.padding = "1rem";
  document.body.textContent = "Opened in the Review Master window. You can close this tab.";
} else {
  root.textContent = "";
  await import(reader);
}
