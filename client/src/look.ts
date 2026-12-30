import {
  batch,
  createEffect,
  createMemo,
  createRenderEffect,
  createSignal,
  type JSX,
  mapArray,
  on,
  onCleanup,
} from "solid-js";
import type { Location } from "./locations";
import { holdMotion, show } from "./motion";

// The settings' own values and then a person's stylesheet, which come after
// everything in the app's style sheets. Those are in the layer `app`, and the
// settings in one after it, so any rule of the person's wins. A constructed
// sheet drops @import, and the page's policy refuses whatever else would load.
const settings = new CSSStyleSheet();
settings.replaceSync("@layer look { :root {} }");
const layer = settings.cssRules[0] as CSSLayerBlockRule;
export const settingsStyle = (layer.cssRules[0] as CSSStyleRule).style;
const own = new CSSStyleSheet();
document.adoptedStyleSheets = [settings, own];

// The address or `rvw open --without-stylesheet` asked for this. Later
// addresses do not repeat it.
export const withoutStylesheet =
  new URLSearchParams(location.search).get("stylesheet") === "off";
const savedStylesheet = "rvw.stylesheet";
let applied = "";
// Rules that a person's stylesheet has in use. Letters can then differ in
// width, so columns are measured instead of counted.
export const [ownRules, setOwnRules] = createSignal(0);

export function applyStylesheet(css: string) {
  if (withoutStylesheet || css === applied) return false;
  applied = css;
  own.replaceSync(css);
  setOwnRules(own.cssRules.length);
  try {
    if (css) localStorage.setItem(savedStylesheet, css);
    else localStorage.removeItem(savedStylesheet);
  } catch {
    // Storage can be full or refused. The settings arrive soon after.
  }
  return true;
}

// Whether that stylesheet decides a custom property, so that the setting for it
// changes nothing.
const [styled, setStyled] = createSignal(0);
// Its rules can depend on the system's light or dark and on the size of the window.
const restyle = () => setStyled((n) => n + 1);
const dark = matchMedia("(prefers-color-scheme: dark)");
dark.addEventListener("change", () => {
  if (!look || (!look.light && !ownRules())) return restyle();
  holdMotion();
  applyLook(look, true);
  document.dispatchEvent(new Event("rvw-theme"));
  show();
});
window.addEventListener("resize", restyle);
export function overruled(name: string) {
  styled();
  const page = getComputedStyle(document.documentElement);
  const value = (css: string) =>
    css.replace(/^var\((.+)\)$/, (_, other) => page.getPropertyValue(other));
  const set = settingsStyle.getPropertyValue(name);
  return !!ownRules() && !!set && page.getPropertyValue(name) !== value(set);
}

export function lastStylesheet() {
  try {
    applyStylesheet(localStorage.getItem(savedStylesheet) ?? "");
  } catch {
    // As above.
  }
}

// The scheme, the colours that replace some of its own, by custom property, and
// how strongly changed lines and words show theirs, as the settings say it. With
// `light`, that scheme and its colours are on while the system is light.
// Kept in the browser as well, so that the next window starts in them.
type Change = { tint?: unknown; highlight?: unknown; syntax?: unknown };
export type Scheme = {
  theme: string;
  colors: Record<string, string | undefined>;
};
type Look = Scheme & {
  light?: Scheme;
  added?: Change;
  deleted?: Change;
};
const saved = "rvw.look";
// What `cssColor` gives. Anything else in the storage is not from this page.
const written = /^(#[0-9a-f]{8}|transparent|var\(--(green|red|blue|amber)\))$/;

let shownLook = "";
let look: Look | undefined;

const litNames = ["ink", "muted", "blue", "green", "red", "amber"];
// Moves each colour of a text away from the ground of a row that is current and under
// the pointer, by as little as a contrast of 4.5 takes, and so keeps what it means.
// A row that is only under the pointer has a ground nearer to the panel. Where that
// is dark and the other light, or the other way round, no one colour suits both.
function litText(page: CSSStyleDeclaration) {
  const clear = litNames.map((name) => [`--lit-${name}`, ""]);
  const pen = new OffscreenCanvas(1, 1).getContext("2d", {
    willReadFrequently: true,
  });
  if (!pen) return clear;
  // The luminance of these colours, over each other and with this much of the last.
  function luminance(colors: string[], share = 1) {
    if (!pen) return 0;
    for (const [i, color] of ["Canvas", "--paper", ...colors].entries()) {
      pen.globalAlpha = i > colors.length ? share : 1;
      pen.fillStyle = color.startsWith("--")
        ? page.getPropertyValue(color)
        : color;
      pen.fillRect(0, 0, 1, 1);
    }
    const [r, g, b] = [...pen.getImageData(0, 0, 1, 1).data].map((v) =>
      v <= 10 ? v / 3294.6 : ((v / 255 + 0.055) / 1.055) ** 2.4,
    );
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  // Black reads better than white on anything lighter than this.
  const isLight = (ground: number) => ground > 0.18;
  const row = (ink: string, share: number) =>
    luminance(["--panel", "--highlight", ink], share);
  const light = isLight(row("--ink", 0.12));
  if (light !== isLight(luminance(["--panel", "--ink"], 0.1))) return clear;
  function away(name: string, ground: number) {
    let color = page.getPropertyValue(`--${name}`);
    const own = color;
    for (let share = 2; share <= 100; share += 2) {
      const text = luminance([color]);
      const [low, high] = [ground, text].sort((a, b) => a - b);
      if (high + 0.05 >= 4.6 * (low + 0.05)) break;
      color = `color-mix(in srgb, ${light ? "black" : "white"} ${share}%, ${own})`;
    }
    return color;
  }
  // The ground is mixed with the text's own colour. In a dark scheme a pressed row is
  // so light that it would leave no colour.
  const ground = (ink: string) => row(ink, light ? 0.24 : 0.12);
  let ink = "--ink";
  for (let i = 0; i < 3; i++) ink = away("ink", ground(ink));
  return litNames.map((name) => [
    `--lit-${name}`,
    name === "ink" ? ink : away(name, ground(ink)),
  ]);
}

export function applyLook(chosen: Look, restyled = false) {
  const root = document.documentElement;
  const next = JSON.stringify(chosen);
  if (next === shownLook && !restyled) return false;
  shownLook = next;
  look = chosen;
  const { theme, colors } = (!dark.matches && look.light) || look;
  root.dataset.theme = theme;
  // A colour that only the other scheme has goes with it.
  for (const name of Object.keys({ ...look.colors, ...look.light?.colors }))
    settingsStyle.setProperty(`--${name}`, colors[name] ?? "");
  for (const side of ["added", "deleted"] as const) {
    const { tint, highlight, syntax } = look[side] ?? {};
    settingsStyle.setProperty(
      `--${side}-tint`,
      tint === "Off" ? "0%" : tint === "Faint" ? "50%" : "100%",
    );
    settingsStyle.setProperty(
      `--${side}-strength`,
      highlight === "Faint" ? "14%" : "20%",
    );
    root.toggleAttribute(`data-${side}-off`, highlight === "Off");
    root.toggleAttribute(`data-${side}-syntax`, syntax === true);
  }
  root.toggleAttribute("data-gutter", !!colors.gutter);
  // Menus and the other parts the browser draws follow the page's own colour.
  const [r, g, b] = (colors.paper?.match(/\w\w/g) ?? []).map((part) =>
    Number.parseInt(part, 16),
  );
  settingsStyle.colorScheme =
    r === undefined ? "" : r * 2 + g * 5 + b > 1020 ? "light" : "dark";
  const page = getComputedStyle(root);
  for (const [name, color] of litText(page))
    settingsStyle.setProperty(name, color);
  // The desktop window fills with this colour while it is being resized.
  let meta = document.querySelector<HTMLMetaElement>("meta[name=theme-color]");
  if (!meta) {
    meta = document.createElement("meta");
    meta.name = "theme-color";
    document.head.append(meta);
  }
  meta.content = page.backgroundColor;
  restyle();
  document.dispatchEvent(new Event("rvw-look"));
  try {
    localStorage.setItem(saved, next);
  } catch {
    // Storage can be full or refused. The settings arrive soon after.
  }
  return true;
}

export function lastLook() {
  try {
    const { light, added, deleted, ...first } = JSON.parse(
      localStorage.getItem(saved) ?? "",
    );
    const page = getComputedStyle(document.documentElement);
    // The stylesheet gives every property with a colour setting a colour.
    const known = ({ theme, colors }: Scheme): Scheme => ({
      theme,
      colors: Object.fromEntries(
        Object.entries(colors).filter(
          ([name, css = ""]) =>
            written.test(css) &&
            CSS.supports("color", page.getPropertyValue(`--${name}`)),
        ),
      ),
    });
    applyLook({
      ...known(first),
      light: light && known(light),
      added,
      deleted,
    });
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
  "list-spacing": /^[\d.]+$/,
  "prose-scale": /^[\d.]+$/,
  "note-height": /^\d+vh$/,
  "document-width": /^(\d+ch|100cqw)$/,
  "card-lines": /^\d+$/,
  "tab-width": /^\d+$/,
  "interface-font": /^([\w-]+|"([^"\\]|\\.)+")$/,
  "code-font": /^([\w-]+|"([^"\\]|\\.)+")$/,
};
let shownText = "";
// For what a script has to size itself.
export const [interfaceScale, setInterfaceScale] = createSignal(1);
export const [listSpacing, setListSpacing] = createSignal(1);
// The rows of the lists that draw only those in view, in pixels. A list gives
// its own to the style sheets as --row-height.
export const listRow = (pixels: number) =>
  pixels * interfaceScale() * listSpacing();
// A row of search results, uses and an agent's places.
export const resultRow = () => listRow(28);

export function applyText(text: Text, force = false) {
  const root = document.documentElement;
  const next = JSON.stringify(text);
  if (next === shownText && !force) return;
  shownText = next;
  for (const [name, value] of Object.entries(text.css))
    settingsStyle.setProperty(`--${name}`, value);
  Object.assign(root.dataset, text.data);
  // A stylesheet can set any number. Rows without height would never fill a list.
  const page = getComputedStyle(root);
  const share = (name: string) =>
    Math.max(0.1, Number(page.getPropertyValue(name)));
  batch(() => {
    setInterfaceScale(share("--interface-scale"));
    setListSpacing(share("--list-spacing"));
  });
  document.dispatchEvent(new Event("rvw-font"));
  restyle();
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

// For the keyboard focus of something in the list that is no longer there.
export function focusList(list: HTMLElement) {
  list.tabIndex = -1;
  list.focus({ preventScroll: true });
  // Later a press on it leaves the focus in the code. Another window can have
  // the focus meanwhile.
  list.onblur = () => {
    if (document.activeElement !== list) list.removeAttribute("tabindex");
  };
}

// What a list draws that has only the rows near its view: those from `first` to
// `end`, and the one with the keyboard focus, which scrolling would otherwise
// take away. The rows beside it let Tab go on from there, also over a heading.
// When other hits arrive while a row has the focus, it stays on the same one, or
// else on the list.
export function drawnRows(
  list: () => HTMLElement | undefined,
  first: () => number,
  end: () => number,
  total: () => number,
  hits: () => Location[],
  rowOf = (index: number) => index,
) {
  const [focused, setFocused] = createSignal(-1);
  let hit = "";
  const place = ({ target, column }: Location) =>
    JSON.stringify([target.path, target.lines, target.base_lines, column]);
  function onFocus(index: number) {
    hit = place(hits()[index]);
    setFocused(index);
  }
  // This runs before the rows are drawn again, and the effect after it.
  let kept = false;
  // The list has the focus for a row that went. A list can be empty before the
  // same hits are there again.
  let lost = false;
  const drawn = createMemo(() => {
    const rows = new Set<number>();
    const row = rowOf(focused());
    kept = !!list()?.contains(document.activeElement);
    for (const [from, to] of [
      [first(), end()],
      kept ? [row - 2, row + 3] : [0, 0],
    ])
      for (let i = Math.max(0, from); i < Math.min(to, total()); i++)
        rows.add(i);
    return Array.from(rows).sort((a, b) => a - b);
  });
  createEffect(
    on(hits, () => {
      const el = list();
      if (!kept || !el) return;
      // Only a row that went leaves the focus on the page.
      if (document.activeElement === document.body) {
        focusList(el);
        lost = true;
        el.addEventListener("blur", () => (lost = false), { once: true });
      }
      if (!lost) return;
      const index = hits().findIndex((other) => place(other) === hit);
      if (index < 0) return;
      setFocused(index);
      queueMicrotask(() =>
        el
          .querySelector<HTMLElement>(`[data-index="${index}"]`)
          ?.focus({ preventScroll: true }),
      );
    }),
  );
  return { drawn, onFocus };
}

// Draws rows at the end of `host`. Unlike For, it never moves a row that stays,
// because an element that is moved loses the focus.
export function steadyRows<T>(
  host: HTMLElement,
  each: () => T[],
  draw: (item: T, index: () => number) => JSX.Element,
) {
  const rows = mapArray(each, draw) as unknown as () => HTMLElement[];
  let before: HTMLElement[] = [];
  createRenderEffect(() => {
    const now = rows();
    for (const row of before) if (!now.includes(row)) row.remove();
    let next: HTMLElement | null = null;
    for (let i = now.length - 1; i >= 0; i--) {
      if (now[i].parentNode !== host) host.insertBefore(now[i], next);
      next = now[i];
    }
    before = [...now];
  });
}

// The rows of a list that draws only those in view, from the first one shown.
// They can change height while it is open, and the same row stays first. The
// chosen row also stays in view, unless the reader had scrolled away from it.
export function rowsInView(
  list: () => HTMLElement | undefined,
  height: () => number,
  show: (first: number) => void,
  chosen = () => -1,
  reveal = () => {},
  // How many rows a heading covers at the top.
  covered = () => 0,
) {
  let at = 0;
  // Where the list was last put. It is anywhere else only after the reader
  // scrolled, and only that lets go of the chosen row.
  let put = 0;
  // How much of the chosen row has to stay in view. The whole is 0.95, for a
  // position that was rounded to whole pixels.
  const whole = 0.95;
  let keep = 0;
  function visible(el: HTMLElement) {
    const row = chosen();
    if (row < 0) return 0;
    const top = el.scrollTop / height();
    const end = top + el.clientHeight / height();
    const part = Math.min(row + 1, end) - Math.max(row, top + covered());
    return Math.max(0, part);
  }
  // Whether the reader did it.
  function scroll() {
    const el = list();
    // Without a box it has no scroll position to read.
    if (!el?.clientHeight) return false;
    if (el !== watched) {
      resized.disconnect();
      resized.observe(el);
      watched = el;
    }
    const moved = Math.abs(el.scrollTop - put) > 1;
    if (moved) {
      // A row that the reader cut off may stay so while half of it shows.
      const part = visible(el);
      keep = part > whole ? whole : part >= 0.5 ? 0.5 : 0;
      put = el.scrollTop;
    }
    at = el.scrollTop / height();
    show(Math.floor(at));
    return moved;
  }
  // The list was put where it is, not scrolled there by the reader.
  function placed() {
    put = list()?.scrollTop ?? 0;
    scroll();
  }
  // The list has its new size, or a row was chosen since the last call.
  function settle(chose = false) {
    const el = list();
    if (!el?.clientHeight) return;
    if (chose) keep = whole;
    if (chosen() >= 0 && visible(el) < keep) reveal();
    placed();
  }
  function place(row = at) {
    at = row;
    const el = list();
    if (!el?.isConnected) return;
    if (!el.clientHeight) return shown.observe(el);
    el.scrollTop = at * height();
    put = el.scrollTop;
    show(Math.floor(at));
    // What holds the list can take its own new size in a microtask that is
    // queued after this. Until then the chosen row can seem out of view.
    queueMicrotask(() => queueMicrotask(settle));
  }
  // A hidden list goes back to its place when it is shown.
  const shown = new ResizeObserver(() => {
    if (!list()?.clientHeight) return;
    shown.disconnect();
    place();
  });
  onCleanup(() => shown.disconnect());
  // A shorter window can leave less room for the list. Observers are told in the
  // order they were made, so a list that is shown again has its place by then.
  let watched: HTMLElement | undefined;
  const resized = new ResizeObserver(() => settle());
  onCleanup(() => resized.disconnect());
  createEffect(on(height, () => place(), { defer: true }));
  // Each list brings a row into view when it is chosen.
  createEffect(
    on(chosen, (row, before) => {
      if (row !== before) keep = whole;
    }),
  );
  // Other rows came or went. The chosen one has another number, but nobody chose
  // it again, so it may be as far out of view as it was.
  // `now` gives the new number of the row at the top, which a hidden list has too.
  function renumbered(change: () => void, now: (row: number) => number) {
    scroll();
    const before = keep;
    const row = Math.floor(at);
    const part = at - row;
    change();
    keep = before;
    place(now(row) + part);
  }
  return { scroll, place, placed, settle, renumbered };
}
