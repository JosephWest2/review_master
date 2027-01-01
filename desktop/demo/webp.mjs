// Writes an animated WebP. Chrome compares and encodes the pictures on a page of its own. A
// picture has only the part that changed.
import { readFileSync } from "node:fs";

const inter = readFileSync(new URL("../../client/src/fonts/inter.woff2", import.meta.url));

// `bar` is the height of the line for the label, below the window.
export async function animation(page, { width, height, bar, scale, fps }) {
  const size = { width: width * scale, height: (height + bar) * scale };
  const parts = [];
  await page.evaluate(ready, [size, inter.toString("base64")]);
  return {
    async add(window, label) {
      const part = await page.evaluate(next, [window, label, height, scale]);
      if (part) parts.push({ ...part, frames: 0 });
      parts.at(-1).frames++;
    },
    same: () => parts.at(-1).frames++,
    file: () => file(parts, size, fps),
  };
}

// These two run in the page.
async function ready([{ width, height }, inter]) {
  const bytes = Uint8Array.from(atob(inter), (c) => c.charCodeAt(0));
  document.fonts.add(await new FontFace("Inter", bytes, { weight: "400 750" }).load());
  const canvas = new OffscreenCanvas(width, height);
  window.film = { canvas, draw: canvas.getContext("2d", { willReadFrequently: true }) };
}
async function next([data, [action = "", key = ""], top, scale]) {
  const { canvas, draw, before } = window.film;
  const { width, height } = canvas;
  const png = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  draw.drawImage(await createImageBitmap(new Blob([png])), 0, 0);
  draw.fillStyle = "#15171c";
  draw.fillRect(0, top * scale, width, height - top * scale);
  const middle = (top * scale + height) / 2;
  draw.textBaseline = "middle";
  draw.font = `500 ${15 * scale}px Inter`;
  draw.fillStyle = "#d5d9e0";
  draw.fillText(action, 16 * scale, middle);
  const after = 16 * scale + draw.measureText(action).width + 12 * scale;
  draw.fillStyle = "#8ab8f5";
  draw.fillText(key, after, middle);

  const now = new Uint32Array(draw.getImageData(0, 0, width, height).data.buffer);
  window.film.before = now;
  let [left, right, first, last] = [width, -1, height, -1];
  for (let i = 0; i < now.length; i++) {
    if (before && before[i] === now[i]) continue;
    const x = i % width;
    if (x < left) left = x;
    if (x > right) right = x;
    last = Math.floor(i / width);
    if (first > last) first = last;
  }
  if (last < 0) return;
  // The format wants a corner at even numbers.
  const box = { x: left & ~1, y: first & ~1 };
  Object.assign(box, { width: right + 1 - box.x, height: last + 1 - box.y });
  const part = new OffscreenCanvas(box.width, box.height);
  part.getContext("2d").drawImage(canvas, -box.x, -box.y);
  const blob = await part.convertToBlob({ type: "image/webp", quality: 0.85 });
  const image = Array.from(new Uint8Array(await blob.arrayBuffer()), (c) => String.fromCharCode(c));
  return { ...box, image: btoa(image.join("")) };
}

// The image in a file of its own. Chrome can put a colour profile before it, which has no
// place in an animation.
function imageOf(file) {
  for (let at = 12; at < file.length; ) {
    const end = at + 8 + file.readUInt32LE(at + 4);
    if (/^VP8[ L]$/.test(file.toString("latin1", at, at + 4)))
      return file.subarray(at, end + (end % 2));
    at = end + (end % 2);
  }
  throw Error("Chrome made no WebP image.");
}

function file(parts, { width, height }, fps) {
  const number = (value, bytes) => {
    const data = Buffer.alloc(bytes);
    data.writeUIntLE(value, 0, bytes);
    return data;
  };
  const chunk = (name, ...data) => {
    const body = Buffer.concat(data);
    const fill = Buffer.alloc(body.length % 2);
    return Buffer.concat([Buffer.from(name), number(body.length, 4), body, fill]);
  };
  const pictures = parts.map((part) =>
    chunk(
      "ANMF",
      ...[part.x / 2, part.y / 2, part.width - 1, part.height - 1].map((n) => number(n, 3)),
      number(Math.round((part.frames * 1000) / fps), 3),
      // Replaces what was there.
      number(2, 1),
      imageOf(Buffer.from(part.image, "base64")),
    ),
  );
  const size = [number(2, 4), number(width - 1, 3), number(height - 1, 3)];
  const head = [Buffer.from("WEBP"), chunk("VP8X", ...size), chunk("ANIM", Buffer.alloc(6))];
  return chunk("RIFF", ...head, ...pictures);
}
