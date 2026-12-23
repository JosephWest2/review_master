// The scheme and the colours that replace some of its own, by custom property.
// Kept in the browser as well, so that the next window starts in them.
type Look = { theme: string; colors: Record<string, string | undefined> };
const saved = "rvw.look";
// What `cssColor` gives. Anything else in the storage is not from this page.
const written = /^(#[0-9a-f]{8}|transparent|var\(--(green|red|blue|amber)\))$/;

export function applyLook(look: Look) {
  const root = document.documentElement;
  let changed = root.dataset.theme !== look.theme;
  root.dataset.theme = look.theme;
  for (const [name, css = ""] of Object.entries(look.colors)) {
    if (root.style.getPropertyValue(`--${name}`) === css) continue;
    root.style.setProperty(`--${name}`, css);
    changed = true;
  }
  root.toggleAttribute("data-gutter", !!look.colors.gutter);
  // Menus and the other parts the browser draws follow the page's own colour.
  const [r, g, b] = (look.colors.paper?.match(/\w\w/g) ?? []).map((part) =>
    Number.parseInt(part, 16),
  );
  root.style.colorScheme =
    r === undefined ? "" : r * 2 + g * 5 + b > 1020 ? "light" : "dark";
  if (!changed) return false;
  // The desktop window fills with this colour while it is being resized.
  let meta = document.querySelector<HTMLMetaElement>("meta[name=theme-color]");
  if (!meta) {
    meta = document.createElement("meta");
    meta.name = "theme-color";
    document.head.append(meta);
  }
  meta.content = getComputedStyle(root).backgroundColor;
  try {
    localStorage.setItem(saved, JSON.stringify(look));
  } catch {
    // Storage can be full or refused. The settings arrive soon after.
  }
  return true;
}

export function lastLook() {
  try {
    const { theme, colors } = JSON.parse(localStorage.getItem(saved) ?? "");
    const page = getComputedStyle(document.documentElement);
    // The stylesheet gives every property with a colour setting a colour.
    const known = Object.entries<string>(colors).filter(
      ([name, css]) =>
        written.test(css) &&
        CSS.supports("color", page.getPropertyValue(`--${name}`)),
    );
    applyLook({ theme, colors: Object.fromEntries(known) });
  } catch {
    // A first start, or storage this window may not read.
  }
}
