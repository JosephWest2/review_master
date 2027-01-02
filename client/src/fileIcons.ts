import { batch, createSignal } from "solid-js";
import table from "./icons/kinds.tsv?raw";

// The drawings of files and folders. Each set is a sheet of symbols that the page holds
// once, for all rows of the tree, and only the chosen one is fetched. The table says
// which files a kind has and what each set calls it. scripts/file-icons.mjs writes the
// sheets.
const sheets = import.meta.glob<string>("./icons/*.svg", {
  query: "?raw",
  import: "default",
});
const [head, ...kinds] = table
  .trim()
  .split("\n")
  .map((line) => line.split("\t"));
const byName = new Map(
  kinds.flatMap((kind) => kind[0].split(" ").map((name) => [name, kind])),
);

// The column of the set that is in the page. Until the first one is here, the names
// already leave room for it.
const [column, setColumn] = createSignal(0);
const [shown, setShown] = createSignal(true);

export { shown as fileIconsShown };
export function fileIcon(name: string, folder: boolean) {
  if (!column()) return;
  const key = name.toLowerCase();
  const dot = key.lastIndexOf(".");
  // Exact names come first, so that package-lock.json has the icon of Cargo.lock.
  const kind = folder
    ? (byName.get(`${key}/`) ?? byName.get("*/"))
    : (byName.get(key) ??
      (dot > 0 ? byName.get(key.slice(dot)) : undefined) ??
      byName.get("*"));
  return `#file-icon-${kind?.[column()].replace(/[#:]+/g, "-")}`;
}

// Where the sheet says a color, and which one.
interface Paint {
  node: Element;
  attribute: string;
  own: string;
}
let sheet: Element | undefined;
let drawings: Paint[][] = [];

function collect(symbol: Element) {
  const paints: Paint[] = [];
  for (const node of [symbol, ...symbol.querySelectorAll("*")]) {
    // The colors in these only say what is cut out.
    if (node.closest("mask, clipPath")) continue;
    for (const attribute of ["fill", "stroke", "stop-color"]) {
      const own = node.getAttribute(attribute);
      // A variable is the scheme's own already.
      if (own && !/^(none|url|var)/.test(own))
        paints.push({ node, attribute, own });
    }
  }
  return paints;
}

// How light a color is, and its hue in OKLCH. A grey has none.
type Shade = { light: number; hue?: number };
function shade(color: string): Shade {
  const hex = /^#(..)(..)(..)/.exec(color);
  // What a person wrote can be any color. The browser reads it, which takes longer.
  if (!hex) {
    const probe = document.createElement("i");
    probe.style.color = `oklch(from ${color} l c h)`;
    document.body.append(probe);
    const [light, chroma, hue] =
      getComputedStyle(probe).color.match(/[\d.]+(e-\d+)?/g) ?? [];
    probe.remove();
    return {
      light: Number(light),
      hue: Number(chroma) > 0.05 ? Number(hue) : undefined,
    };
  }
  const [r, g, b] = hex.slice(1).map((part) => {
    const value = Number.parseInt(part, 16) / 255;
    return value > 0.04045 ? ((value + 0.055) / 1.055) ** 2.4 : value / 12.92;
  });
  const l = Math.cbrt(0.4122 * r + 0.5363 * g + 0.0514 * b);
  const m = Math.cbrt(0.2119 * r + 0.6807 * g + 0.1074 * b);
  const s = Math.cbrt(0.0883 * r + 0.2817 * g + 0.63 * b);
  const x = 1.978 * l - 2.4286 * m + 0.4506 * s;
  const y = 0.0259 * l + 0.7828 * m - 0.8087 * s;
  return {
    light: 0.2105 * l + 0.7936 * m - 0.0041 * s,
    hue:
      Math.hypot(x, y) > 0.05
        ? ((Math.atan2(y, x) * 180) / Math.PI + 360) % 360
        : undefined,
  };
}

const palette = [
  "red",
  "amber",
  "green",
  "blue",
  "number",
  "type",
  "string",
  "operator",
  "function",
  "property",
  "keyword",
].map((name) => `--${name}`);
// Where red, orange, yellow, green, cyan, blue, purple, pink and red again are on the
// wheel. Counted in these steps, an orange is as far from red as a blue is from cyan.
const families = [20, 45, 105, 145, 195, 250, 300, 350, 380];
function family(hue: number) {
  const turn = hue < 20 ? hue + 360 : hue;
  const i = families.filter((at) => at <= turn).length - 1;
  if (i === families.length - 1) return i;
  return i + (turn - families[i]) / (families[i + 1] - families[i]);
}
// The color of the scheme in the nearest family. Of two that are about as near it is the
// one that is as light.
function match({ light, hue }: Shade, scheme: Shade[]) {
  if (hue === undefined) return "var(--muted)";
  const distance = (other: Shade) => {
    if (other.hue === undefined) return Number.POSITIVE_INFINITY;
    const steps = Math.abs(family(hue) - family(other.hue));
    return Math.min(steps, 8 - steps) + 0.3 * Math.abs(light - other.light);
  };
  const all = scheme.map(distance);
  const least = Math.min(...all);
  // A person can have made all of them grey.
  if (!Number.isFinite(least)) return "var(--muted)";
  return `var(${palette[all.indexOf(least)]})`;
}

let chosen = { set: "", colors: "" };
let painted = "";
function paint() {
  if (!sheet) return;
  const { set, colors } = chosen;
  const page = getComputedStyle(document.documentElement);
  const values =
    colors === "Scheme"
      ? palette.map((name) => page.getPropertyValue(name).trim())
      : [];
  const light = page.colorScheme === "light";
  // The settings mostly bring what the last window had.
  const now = JSON.stringify([set, colors, light, values]);
  if (now === painted) return;
  painted = now;
  const scheme = values.map(shade);
  const bases = new Map<string, string>();
  function base(own: string) {
    if (!scheme.length) return "var(--muted)";
    let found = bases.get(own);
    if (!found) {
      // A set can have one color for light windows and one for dark ones.
      const two = /^light-dark\((.+),(.+)\)$/.exec(own);
      const color = two ? two[light ? 1 : 2] : own;
      found = match(shade(color), scheme);
      bases.set(own, found);
    }
    return found;
  }
  for (const parts of drawings) {
    // Parts of one drawing that get the same color stay apart as tones of it. The first
    // lies below the others.
    const tones = new Map<string, number>();
    const mixed = new Map<string, string>();
    for (const { node, attribute, own } of parts) {
      let color = colors === "Original" ? own : mixed.get(own);
      if (!color) {
        const pure = base(own);
        const tone = tones.get(pure) ?? 0;
        tones.set(pure, tone + 1);
        const share = [100, 45, 70][tone] ?? 30;
        color =
          share === 100
            ? pure
            : `color-mix(in oklab, ${pure} ${share}%, var(--panel))`;
        mixed.set(own, color);
      }
      node.setAttribute(attribute, color);
    }
  }
}
// Another scheme, or other colors of it, can have another color nearest.
document.addEventListener("rvw-look", () => {
  if (chosen.colors === "Scheme") paint();
});

const saved = "rvw.file-icons";
export async function applyFileIcons(set: string, colors: string) {
  const before = chosen;
  if (set === before.set && colors === before.colors) return;
  const now = { set, colors };
  chosen = now;
  try {
    localStorage.setItem(saved, JSON.stringify(now));
  } catch {
    // Storage can be full or refused. The settings arrive soon after.
  }
  if (set === before.set) return paint();
  const name = set.toLowerCase();
  let text = "";
  try {
    text = (await sheets[`./icons/${name}.svg`]?.()) ?? "";
  } catch {
    // The daemon is gone. The tree keeps what it has, and the next change asks again.
    if (chosen === now) chosen = before;
    return;
  }
  if (chosen !== now && chosen.set !== set) return;
  const next = document.createElement("template");
  next.innerHTML = text;
  batch(() => {
    sheet?.remove();
    painted = "";
    sheet = next.content.firstElementChild ?? undefined;
    drawings = [...(sheet?.querySelectorAll("symbol") ?? [])].map(collect);
    paint();
    if (sheet) document.body.prepend(sheet);
    setColumn(sheet ? head.indexOf(name) : 0);
    setShown(set !== "None");
  });
}

// As the last window had them, before the settings arrive.
export function lastFileIcons() {
  let last = { set: "Symbols", colors: "Scheme" };
  try {
    last = { ...last, ...JSON.parse(localStorage.getItem(saved) ?? "{}") };
  } catch {
    // A first start, or storage this window may not read.
  }
  void applyFileIcons(String(last.set), String(last.colors));
}
