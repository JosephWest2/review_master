import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import test from "node:test";

const css = (name) =>
  readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
const rgb = (hex) =>
  hex.match(/\w\w/g).map((part) => Number.parseInt(part, 16) / 255);
const mix = (a, b, share) =>
  a.map((part, i) => part * share + b[i] * (1 - share));
const linear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const curved = (c) =>
  c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055;
const times = (rows, v) =>
  rows.map((row) => row.reduce((sum, part, i) => sum + part * v[i], 0));
// What oklch(from … l c h) gives with another lightness.
function relight(color, limit) {
  const [l, a, b] = times(
    [
      [0.2104542553, 0.793617785, -0.0040720468],
      [1.9779984951, -2.428592205, 0.4505937099],
      [0.0259040371, 0.7827717662, -0.808675766],
    ],
    times(
      [
        [0.4122214708, 0.5363325363, 0.0514459929],
        [0.2119034982, 0.6806995451, 0.1073969566],
        [0.0883024619, 0.2817188376, 0.6299787005],
      ],
      color.map(linear),
    ).map(Math.cbrt),
  );
  const cones = times(
    [
      [1, 0.3963377774, 0.2158037573],
      [1, -0.1055613458, -0.0638541728],
      [1, -0.0894841775, -1.291485548],
    ],
    [limit(l), a, b],
  ).map((part) => part ** 3);
  return times(
    [
      [4.0767416621, -3.3077115913, 0.2309699292],
      [-1.2684380046, 2.6097574011, -0.3413193965],
      [-0.0041960863, -0.7034186147, 1.707614701],
    ],
    cones,
  ).map((part) => Math.sign(part) * curved(Math.abs(part)));
}
function light(color) {
  const [r, g, b] = color.map((c) => linear(Math.min(1, Math.max(0, c))));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05;
}
const contrast = (a, b) =>
  Math.max(light(a), light(b)) / Math.min(light(a), light(b));

test("text on the background can be read over any glow", () => {
  const style = css("style.css");
  // What inherits its colour there has the neutral one too.
  assert.match(
    style,
    /\n\.top,\nfooter \{[^}]*--ink: var\(--strong\);[^}]*\n {2}color: var\(--strong\);/,
  );
  const numbers = (from) => style.match(from).slice(1).map(Number);
  const [ground] = numbers(/--ground: color-mix\(in srgb, var\(--ink\) (\d+)%/);
  const [least] = numbers(/oklch\(from var\(--glow\) max\(l, ([\d.]+)\)/);
  const [most] = numbers(/oklch\(from var\(--glow\) min\(l, ([\d.]+)\)/);
  // At the top of the icons, below the middle of the glow.
  const [height, y] = numbers(/\d+rem (\d+)rem at \d+rem -(\d+)rem/);
  const [tail, end] = numbers(/var\(--shine\) (\d+)%, transparent\) (\d+)%/);
  const glow = 1 - (1 - tail / 100) * ((y + 0.7) / height / (end / 100));
  const [fill] = css("themes.css")
    .match(/--hover: color-mix\(in srgb, var\(--ink\) (\d+)%, transparent/)
    .slice(1)
    .map(Number);
  const schemes = css("themes.css").matchAll(
    /(?:data-theme="[^"]+"\]|:root) \{\n {2}color-scheme: (\w+)[^}]+\}/g,
  );
  const picked =
    "#ffffff #000000 #ff0000 #ffff00 #00ff00 #00ffff #0000ff #ff00ff";
  let read = 0;
  for (const [scheme, kind] of schemes) {
    const value = (name) => scheme.match(`--${name}: #?(\\w[\\w.]*)`)?.[1];
    const color = (name) => rgb(value(name));
    const plain = mix(color("ink"), color("stock-paper"), ground / 100);
    const dark = kind === "dark";
    const amber = dark
      ? color("amber")
      : relight(color("amber"), (l) => Math.min(l, Number(value("lit-most"))));
    const own = `#${value("glow")}`;
    for (const chosen of [own, ...picked.split(" ")]) {
      const shine = relight(rgb(chosen), (l) =>
        dark ? Math.min(l, most) : Math.max(l, least),
      );
      for (const behind of [plain, mix(shine, plain, glow)]) {
        // A way out has a fill there, and only neutral words on it.
        const filled = contrast(
          color("strong"),
          mix(color("ink"), behind, fill / 100),
        );
        assert.ok(
          filled >= 4.5,
          `a way out at ${filled.toFixed(2)} over ${chosen} in ${scheme.slice(0, 40)}`,
        );
        for (const [name, text] of [
          ["text", color("strong")],
          ["a warning", amber],
        ]) {
          const ratio = contrast(text, behind);
          assert.ok(
            ratio >= 4.5,
            `${name} at ${ratio.toFixed(2)} over ${chosen} in ${scheme.slice(0, 40)}`,
          );
          read++;
        }
      }
    }
  }
  assert.equal(read, 21 * 9 * 2 * 2);
});

test("code can be read on the card of every scheme", () => {
  const glows = new Set();
  const names = [];
  for (const [scheme, kind] of css("themes.css").matchAll(
    /(?:data-theme="[^"]+"\]|:root) \{\n {2}color-scheme: (\w+)[^}]+\}/g,
  )) {
    const name = /"(.+)"/.exec(scheme)?.[1] ?? "One Dark";
    const value = (name) => scheme.match(`--${name}: (#\\w+);`)[1];
    const color = (name) => rgb(value(name).slice(0, 7));
    names.push([name, kind]);
    glows.add(value("glow"));
    const reads = (text, on, least) => {
      const ratio = contrast(color(text), color(on));
      assert.ok(
        ratio >= least,
        `${name}: ${text} at ${ratio.toFixed(2)} on ${on}`,
      );
    };
    for (const on of ["stock-paper", "stock-added", "stock-deleted"]) {
      for (const text of "ink keyword operator type function property string number".split(
        " ",
      ))
        reads(text, on, 4.5);
      // A comment can be as faint as its author has it.
      reads("comment", on, 3);
    }
    for (const on of ["stock-paper", "stock-panel", "raised"])
      for (const text of "ink strong muted amber stock-blue stock-green stock-red stock-violet".split(
        " ",
      ))
        reads(text, on, 4.5);
    reads("strong", "selection", 4.5);
  }
  assert.equal(glows.size, names.length, "two schemes have the same glow");
  // The settings have the same schemes, the dark ones first.
  const registry = readFileSync(
    new URL("../../crates/server/src/settings/registry.rs", import.meta.url),
    "utf8",
  );
  const [list] = /const SCHEMES: [^=]+= \[[^\]]+\]/.exec(registry);
  const offered = [...list.matchAll(/"(.+)"/g)].map((name) => name[1]);
  const of = (wanted) =>
    names.filter(([, kind]) => kind === wanted).map(([name]) => name);
  assert.deepEqual(offered, [...of("dark"), ...of("light")]);
});

test("no color is fixed outside the schemes", () => {
  const folder = new URL("../src/", import.meta.url);
  const found = [];
  for (const file of readdirSync(folder, { recursive: true })) {
    if (!/\.(css|tsx?|js)$/.test(file)) continue;
    let text = css(file);
    if (file === "themes.css")
      text = text.slice(text.indexOf("--paper: var(--stock-paper)"));
    for (const [color] of text.matchAll(
      /(?<=[\s"'`(,])#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})(?=[\s"'`;,)])|\b(?:rgba?|hsla?)\(\s*\d[^)]*\)|(?<=: |, )(?:white|black)\b/gi,
    ))
      found.push(`${file}: ${color}`);
  }
  // What a color field shows before it knows one, and the ink of a label in a diagram
  // whose source gives its box a fill of its own.
  assert.deepEqual(found.sort(), [
    "ColorField.tsx: #000000",
    "ColorField.tsx: #000000",
    "diagram-frame.js: #000",
    "diagram-frame.js: #fff",
  ]);
});
