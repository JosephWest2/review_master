import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const css = (name) =>
  readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
const rgb = (hex) =>
  hex.match(/\w\w/g).map((part) => Number.parseInt(part, 16));
const mix = (a, b, share) =>
  a.map((part, i) => part * share + b[i] * (1 - share));
function light(color) {
  const [r, g, b] = color.map((part) => {
    const c = part / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05;
}
const contrast = (a, b) =>
  Math.max(light(a), light(b)) / Math.min(light(a), light(b));

test("text on the bars can be read in every scheme, over the glow too", () => {
  const style = css("style.css");
  const share = (from) => Number(style.match(from)[1]) / 100;
  const ground = share(/--ground: color-mix\(in srgb, var\(--ink\) (\d+)%/);
  const strong = share(
    /--far-muted: color-mix\(in srgb, var\(--strong\) (\d+)%/,
  );
  // At the top of the first line of text, below the middle of the glow.
  const [, height, y] = style
    .match(/\d+rem (\d+)rem at \d+rem -(\d+)rem/)
    .map(Number);
  const [, tail, end] = style
    .match(/var\(--glow\) (\d+)%, transparent\) (\d+)%/)
    .map(Number);
  const glow = 1 - (1 - tail / 100) * ((y + 1) / height / (end / 100));
  const schemes = css("themes.css").matchAll(/\{\n {2}color-scheme: [^}]+\}/g);
  let read = 0;
  for (const [scheme] of schemes) {
    const color = (name) => rgb(scheme.match(`--${name}: #(\\w{6})`)[1]);
    const plain = mix(color("ink"), color("stock-paper"), ground);
    for (const name of [
      "ink",
      "muted",
      "stock-blue",
      "stock-green",
      "stock-red",
      "amber",
    ])
      for (const behind of [plain, mix(color("glow"), plain, glow)]) {
        const ratio = contrast(
          mix(color("strong"), color(name), strong),
          behind,
        );
        assert.ok(ratio >= 4.5, `${name} at ${ratio.toFixed(2)} in ${scheme}`);
        read++;
      }
  }
  assert.equal(read, 6 * 6 * 2);
});
