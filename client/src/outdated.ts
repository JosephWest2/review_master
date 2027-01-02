// The build names the parts of the page by their content. Those of this page, before
// anything else is loaded.
const parts = [
  ...document.querySelectorAll('script[src],link[rel="stylesheet"]'),
].map((part) => part.getAttribute("src") ?? part.getAttribute("href") ?? "");

/** Whether the daemon has another page than this one. */
export async function outdated() {
  const response = await fetch("/", { cache: "no-store" });
  const page = await response.text();
  return response.ok && !parts.every((part) => page.includes(part));
}
