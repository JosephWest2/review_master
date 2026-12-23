import { createEffect, createSignal, on } from "solid-js";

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

// The sizes, fonts and hidden parts of the code view: custom properties, and
// data attributes. Rows of code are measured, so a change is announced. It is
// kept like the colours, and apart from them because a font can take a while.
type Text = { css: Record<string, string>; data: Record<string, string> };
const savedText = "rvw.text";
const writtenText: Record<string, RegExp> = {
  "interface-scale": /^[\d.]+$/,
  "code-scale": /^[\d.]+$/,
  "line-spacing": /^[\d.]+$/,
  "tab-width": /^\d+$/,
  "interface-font": /^([\w-]+|"([^"\\]|\\.)+")$/,
  "code-font": /^([\w-]+|"([^"\\]|\\.)+")$/,
};
let shownText = "";
// For what a script has to size itself.
export const [interfaceScale, setInterfaceScale] = createSignal(1);

export function applyText(text: Text, fontArrived = false) {
  const root = document.documentElement;
  const next = JSON.stringify(text);
  if (next === shownText && !fontArrived) return;
  shownText = next;
  for (const [name, value] of Object.entries(text.css))
    root.style.setProperty(`--${name}`, value);
  Object.assign(root.dataset, text.data);
  setInterfaceScale(Number(text.css["interface-scale"] ?? 1));
  document.dispatchEvent(new Event("rvw-font"));
  try {
    localStorage.setItem(savedText, next);
  } catch {
    // As for the colours.
  }
}

export function lastText() {
  try {
    const { css, data } = JSON.parse(localStorage.getItem(savedText) ?? "");
    const known = Object.entries<string>(css).filter(([name, value]) =>
      writtenText[name]?.test(value),
    );
    const { font, ligatures, hide } = data;
    applyText({
      css: Object.fromEntries(known),
      data: {
        font: String(font),
        ligatures: String(ligatures),
        hide: String(hide),
      },
    });
  } catch {
    // As for the colours.
  }
}

// Whether the window takes its compact form, as `@container window` has it in
// the style sheets. Both count in the interface's own size, unlike @media.
export function compactWindow() {
  const root = document.documentElement;
  const rem = Number.parseFloat(getComputedStyle(root).fontSize);
  return root.getBoundingClientRect().width <= 70.16 * rem;
}

// The rows of a list that draws only those in view, from the first one shown.
// They can change height while it is open, and the same row stays first.
export function rowsInView(
  list: () => HTMLElement | undefined,
  height: () => number,
  show: (first: number) => void,
) {
  let at = 0;
  function scroll() {
    at = (list()?.scrollTop ?? 0) / height();
    show(Math.floor(at));
  }
  function place() {
    const el = list();
    // A hidden one goes back there when it is shown.
    if (!el?.clientHeight) return;
    el.scrollTop = at * height();
    scroll();
  }
  createEffect(on(height, place, { defer: true }));
  return scroll;
}
