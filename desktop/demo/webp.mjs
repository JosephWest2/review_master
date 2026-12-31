// Writes an animated WebP for the README. Chrome encodes the pictures. A frame has only the
// part that changed, and one that is soon gone is drawn coarser than one that stays.

const all = (box) => box.width * box.height;
const join = (a, b) => {
  if (!a || !b) return a ?? b;
  const [x, y] = [Math.min(a.x, b.x), Math.min(a.y, b.y)];
  const right = Math.max(a.x + a.width, b.x + b.width);
  const bottom = Math.max(a.y + a.height, b.y + b.height);
  return { x, y, width: right - x, height: bottom - y };
};

// The smallest box around what differs between two pictures of 4 bytes per pixel. Its
// corner is at even numbers, as the format wants.
export function changed(before, after, width, height) {
  const row = width * 4;
  const same = (y) => before.compare(after, y * row, (y + 1) * row, y * row, (y + 1) * row) === 0;
  let top = 0;
  while (top < height && same(top)) top++;
  if (top === height) return;
  let bottom = height;
  while (same(bottom - 1)) bottom--;
  let [left, right] = [width, 0];
  for (let y = top; y < bottom; y++) {
    const at = (x) => (y * width + x) * 4;
    for (let x = 0; x < left; x++)
      if (before.readUInt32LE(at(x)) !== after.readUInt32LE(at(x))) left = x;
    for (let x = width - 1; x >= right; x--)
      if (before.readUInt32LE(at(x)) !== after.readUInt32LE(at(x))) right = x + 1;
  }
  const [x, y] = [left & ~1, top & ~1];
  return { x, y, width: right - x, height: bottom - y };
}

// `page` is any page of Chrome. `frames` gives the pictures one by one.
export async function animate(page, frames, { width, height, fps, moving, still }) {
  const parts = [];
  // What the last pictures left coarse, for the next one that stays.
  let coarse;
  let before;
  let held;
  async function put({ picture, count, box }) {
    const stays = count >= fps / 4 || all(box) < (width * height) / 8;
    const area = stays ? join(box, coarse) : box;
    coarse = stays ? undefined : join(coarse, box);
    const data = Buffer.alloc(all(area) * 4);
    for (let y = 0; y < area.height; y++) {
      const from = ((area.y + y) * width + area.x) * 4;
      picture.copy(data, y * area.width * 4, from, from + area.width * 4);
    }
    const image = await encode(page, data, area, stays ? still : moving);
    const head = Buffer.alloc(16);
    head.writeUIntLE(area.x / 2, 0, 3);
    head.writeUIntLE(area.y / 2, 3, 3);
    head.writeUIntLE(area.width - 1, 6, 3);
    head.writeUIntLE(area.height - 1, 9, 3);
    head.writeUIntLE(Math.round((count * 1000) / fps), 12, 3);
    // Replaces what was there.
    head[15] = 2;
    parts.push(chunk("ANMF", Buffer.concat([head, image])));
  }
  for await (const picture of frames) {
    const box = before ? changed(before, picture, width, height) : { x: 0, y: 0, width, height };
    before = picture;
    if (!box) {
      held.count++;
      continue;
    }
    if (held) await put(held);
    held = { picture, count: 1, box };
  }
  await put(held);
  const size = Buffer.alloc(10);
  size[0] = 2;
  size.writeUIntLE(width - 1, 4, 3);
  size.writeUIntLE(height - 1, 7, 3);
  const body = [Buffer.from("WEBP"), chunk("VP8X", size), chunk("ANIM", Buffer.alloc(6)), ...parts];
  return chunk("RIFF", Buffer.concat(body));
}

function chunk(name, data) {
  const head = Buffer.alloc(8);
  head.write(name);
  head.writeUInt32LE(data.length, 4);
  return Buffer.concat([head, data, Buffer.alloc(data.length % 2)]);
}

async function encode(page, pixels, { width, height }, quality) {
  const file = await page.evaluate(
    async ([data, width, height, quality]) => {
      const pixels = Uint8ClampedArray.from(atob(data), (c) => c.charCodeAt(0));
      const canvas = new OffscreenCanvas(width, height);
      canvas.getContext("2d").putImageData(new ImageData(pixels, width, height), 0, 0);
      const blob = await canvas.convertToBlob({ type: "image/webp", quality });
      return new Promise((done) => {
        const reader = new FileReader();
        reader.onload = () => done(reader.result.split(",")[1]);
        reader.readAsDataURL(blob);
      });
    },
    [pixels.toString("base64"), width, height, quality],
  );
  // The picture itself, without the header of a file of its own.
  const webp = Buffer.from(file, "base64");
  for (let at = 12; at < webp.length; ) {
    const size = webp.readUInt32LE(at + 4);
    const end = at + 8 + size + (size % 2);
    if (webp.toString("latin1", at, at + 4) === "VP8 ") return webp.subarray(at, end);
    at = end;
  }
  throw Error("Chrome did not write a WebP picture.");
}
