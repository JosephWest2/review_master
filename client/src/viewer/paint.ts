import type { Interval, Side } from "../api";
import { tip } from "../commands";
import type { Place } from "../navigation";
import { type Cell, length, type Page, type Row, type Token } from "./rows";

export function element(name: string, cls: string, text?: string) {
  const node = document.createElement(name);
  node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

// Merge the two ordered decoration layers in scalar space. Only convert
// endpoints to UTF-16 as they are reached, including for very long lines.
export function highlight(
  node: HTMLElement,
  text: string,
  tokens: Token[],
  words: Interval[] = [],
) {
  if (!tokens.length && !words.length) {
    node.textContent = text;
    return;
  }
  let column = 1,
    offset = 0,
    t = 0,
    w = 0;
  while (offset < text.length) {
    const token = tokens[t],
      word = words[w];
    const syntax = token && token[0] <= column,
      emphasis = word && word[0] <= column;
    const next = Math.min(
      token ? (syntax ? token[1] + 1 : token[0]) : Infinity,
      word ? (emphasis ? word[1] + 1 : word[0]) : Infinity,
    );
    const from = offset;
    while (column < next && offset < text.length) {
      offset += (text.codePointAt(offset) ?? 0) > 65535 ? 2 : 1;
      column++;
    }
    const part = text.slice(from, offset);
    if (part)
      node.append(
        syntax || emphasis
          ? element(
              "span",
              `${syntax ? `t-${token[2].split(".")[0]}` : ""}${emphasis ? " word" : ""}`,
              part,
            )
          : part,
      );
    if (token && token[1] < column) t++;
    if (word && word[1] < column) w++;
  }
}
// Paints the text of a row again, for colours that came after it.
export function repaint(line: HTMLElement, row: Row) {
  for (const box of line.querySelectorAll<HTMLElement>(".cell")) {
    const cell = row[box.dataset.side as Side];
    const ink = box.querySelector<HTMLElement>(".ink");
    if (!cell || !ink) continue;
    ink.replaceChildren();
    highlight(ink, cell.text, cell.tokens, cell.words);
  }
}
export function paintRow(
  row: Row,
  index: number,
  total: number,
  layout: "unified" | "split" | "single",
  open = false,
) {
  const line = element("div", "row");
  line.id = `row-${index}`;
  line.role = "option";
  line.ariaPosInSet = String(index + 1);
  line.ariaSetSize = String(total);
  line.dataset.row = String(index);
  if (row.left_out) {
    const text = `${length(row.left_out)} unchanged lines`;
    const mark = element("span", "leftOut", text);
    mark.classList.toggle("open", open);
    line.title = tip(`Click to ${open ? "fold" : "show"}`, "removed_lines");
    line.ariaLabel = `${text}${open ? " shown below" : " left out"}. ${line.title}`;
    line.append(mark);
    return line;
  }
  const labels: string[] = [];
  function cell(side: Side) {
    const c = row[side];
    const changed = row.changed && c;
    const box = element("div", `cell ${changed ? side : ""}`);
    box.dataset.side = side;
    line.append(box);
    if (!c) return;
    const number = (value: Cell | null) =>
      element("span", "number", value ? String(value.line) : "");
    if (layout === "unified") box.append(number(row.base), number(row.head));
    else box.append(number(c));
    const removed = row.removed_before || row.removed_after;
    // On an open removed line the count carries the sign.
    const sign = element(
      "span",
      "sign",
      changed ? (side === "head" ? "+" : removed ? "" : "−") : "",
    );
    if (removed) {
      const count = [row.removed_before, row.removed_after].reduce(
        (sum, lines) => sum + (lines ? length(lines) : 0),
        0,
      );
      const mark = element("span", "removed", "−" + count);
      if (row.removed_before) mark.classList.add("before");
      if (row.removed_after) mark.classList.add("after");
      const where =
        row.removed_before && row.removed_after
          ? "before and after"
          : row.removed_before
            ? "before"
            : "after";
      const label =
        count +
        (count === 1 ? " line" : " lines") +
        " removed " +
        (side === "base"
          ? "here, shown"
          : `${where} this line${open ? ", shown" : ""}`);
      const act = open ? "to fold" : "to show";
      labels.push(tip(label, "removed_lines", ", ", ` ${act}`));
      if (open)
        sign.title = tip("Click to fold the removed lines", "removed_lines");
      sign.append(mark);
    }
    // The pane moves the ink sideways. The box around it stays and clips it.
    const source = element("code", "source");
    const ink = element("span", "ink");
    highlight(ink, c.text, c.tokens, c.words);
    source.append(ink);
    box.append(sign, source);
    labels.push(
      `${side} line ${c.line}${changed ? (side === "head" ? ", added" : ", removed") : ""}, ${c.text || "blank"}`,
    );
  }
  if (layout === "split") {
    cell("base");
    cell("head");
  } else cell(row.head ? "head" : "base");
  line.ariaLabel = labels.join(". ");
  return line;
}

// Marks the cells of a painted row that are in a listed range.
export function paintRanges(
  line: HTMLElement,
  row: Row,
  index: number,
  layout: "unified" | "split" | "single",
  marks: Page["marks"],
  current?: Place["range"],
) {
  const listed = (side: Side) =>
    !!marks?.[side].some(([first, last]) => first <= index && index <= last);
  for (const box of line.querySelectorAll<HTMLElement>(".cell")) {
    const side = box.dataset.side as Side;
    const range = listed(side) || (layout === "unified" && listed("base"));
    box.classList.toggle("range", range);
    const at =
      range && current && (layout !== "split" || side === current.side)
        ? row[current.side]?.line
        : undefined;
    box.classList.toggle(
      "currentRange",
      !!at && !!current && current.first <= at && at <= current.last,
    );
  }
}

// Fenwick tree of extra pixels above the normal line height. Wrapped rows
// are measured only in the rendered window. Unwrapped lookups stay O(1).
export class Heights {
  private tree?: Float64Array;
  constructor(
    readonly count: number,
    readonly line: number,
    wrap: boolean,
  ) {
    if (wrap) this.tree = new Float64Array(count + 1);
  }
  top(n: number) {
    return n * this.line + this.extra(n);
  }
  private extra(n: number) {
    let value = 0;
    if (this.tree) for (let i = n; i > 0; i -= i & -i) value += this.tree[i];
    return value;
  }
  measure(i: number, height: number) {
    if (!this.tree) return;
    // The count of removed lines makes a row slightly taller. Keep the exact
    // pitch for one line.
    const extra = height < 1.1 * this.line ? 0 : height - this.line;
    const delta = extra - (this.extra(i + 1) - this.extra(i));
    if (delta)
      for (let j = i + 1; j <= this.count; j += j & -j) this.tree[j] += delta;
  }
  row(y: number) {
    if (!this.tree)
      return Math.max(0, Math.min(this.count - 1, Math.floor(y / this.line)));
    let low = 0,
      high = this.count;
    while (low + 1 < high) {
      const mid = (low + high) >> 1;
      if (this.top(mid) <= y) low = mid;
      else high = mid;
    }
    return low;
  }
}

// A browser cuts off an element that is too tall, in Chrome at about 33 million pixels
// of the screen. Zoom, text size, wrapping and another screen all move that point, so
// ask how tall the lines became. Calls back when their end is lost or comes back.
export function watchEnd(
  block: HTMLElement,
  tall: () => number,
  cut: (cut: boolean) => void,
  signal: AbortSignal,
) {
  const observer = new ResizeObserver(([{ contentRect }]) => {
    // The code is hidden, and has no height, while a file opens.
    if (contentRect.height) cut(contentRect.height < tall() - 4);
  });
  observer.observe(block);
  signal.addEventListener("abort", () => observer.disconnect());
}

// More rows than a window can show. A person's stylesheet can make the element
// they scroll in as tall as all of them.
export const mostRows = 2000;

// The height rows are counted in. A person's stylesheet can leave none.
export function lineHeight(host: HTMLElement) {
  let height = parseFloat(getComputedStyle(host).lineHeight);
  // The word `normal` leaves the height to the font.
  if (Number.isNaN(height)) {
    const line = element("div", "");
    line.style.cssText = "position: absolute; height: 1lh";
    host.append(line);
    height = line.getBoundingClientRect().height;
    line.remove();
  }
  return Math.max(1, height);
}

export function wheelPixels(e: WheelEvent, host: HTMLElement) {
  return e.deltaMode === WheelEvent.DOM_DELTA_LINE
    ? lineHeight(host)
    : e.deltaMode === WheelEvent.DOM_DELTA_PAGE
      ? host.clientHeight
      : 1;
}

// The width of a column of code. Nothing is counted in columns in a font
// whose letters differ in width: each line is measured instead.
export function column(host: HTMLElement) {
  const pen = document.createElement("canvas").getContext("2d");
  if (!pen) return { width: 0, fixed: false };
  // The font shorthand is empty when ligatures are switched off.
  const { fontSize, fontFamily } = getComputedStyle(host);
  pen.font = `${fontSize} ${fontFamily}`;
  const width = (letter: string) =>
    pen.measureText(letter.repeat(100)).width / 100;
  const zero = width("0");
  const same = (letter: string) => Math.abs(width(letter) - zero) < 0.01;
  return { width: zero, fixed: same("i") && same("W") };
}

// A canvas needs the colour a property comes to, not the property.
export function color(canvas: HTMLElement, property: string) {
  canvas.style.color = `var(--${property})`;
  return getComputedStyle(canvas).color;
}

export function strip(
  root: HTMLElement,
  host: HTMLElement,
  page: Page,
  jump: (row: number, side?: Side) => void,
  signal: AbortSignal,
) {
  const canvas = document.createElement("canvas");
  const vp = element("div", "viewport");
  root.replaceChildren(canvas, vp);
  const { total } = page;
  let { marks } = page;
  const ranges: { row: number; side: Side; top: number; bottom: number }[] = [];
  // Leave the outer four pixels free for Find results.
  const amberLeft = 5;
  const amberWidth = 5;
  function draw(next = marks) {
    marks = next;
    ranges.length = 0;
    canvas.width = root.clientWidth;
    canvas.height = root.clientHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx || !marks) return;
    const ratio = canvas.height / total;
    function bars(
      intervals: Interval[],
      x: number,
      width: number,
      side?: Side,
    ) {
      if (!ctx) return;
      ctx.fillStyle = color(canvas, side ? "range" : "added");
      for (const [start, end] of intervals) {
        const top = Math.min(canvas.height - 3, Math.floor(start * ratio));
        const height = Math.max(
          3,
          side
            ? Math.ceil((end + 1) * ratio) - top
            : Math.min(24, (end - start + 1) * ratio),
        );
        ctx.fillRect(x, top, width, height);
        if (side) ranges.push({ row: start, side, top, bottom: top + height });
      }
    }
    const hidden = (document.documentElement.dataset.hide ?? "").split(" ");
    if (!hidden.includes("overview_changes"))
      bars(marks.changes, canvas.width - 10, 5);
    if (hidden.includes("overview_listed_lines")) return;
    bars(marks.base, amberLeft, amberWidth, "base");
    bars(marks.head, amberLeft, amberWidth, "head");
  }
  // Keep the marks at their file positions. The thumb follows the actual
  // scroll range, including measured wraps.
  function geometry() {
    const height = root.clientHeight;
    const visible = host.clientHeight;
    const full = host.scrollHeight;
    const limit = full - visible;
    const size = Math.min(
      height,
      Math.max(Math.min(24, height / 3), (height * visible) / (full || 1)),
    );
    return { limit, size, travel: height - size };
  }
  function move() {
    const { limit, size, travel } = geometry();
    vp.hidden = limit <= 0;
    if (vp.hidden) return;
    vp.style.height = `${size}px`;
    vp.style.top = `${(travel * host.scrollTop) / limit}px`;
  }

  // A press on any part of the strip can become a drag, including on
  // a discussion marker. Only a stationary press should activate a mark.
  let drag: { id: number; x: number; y: number; grab: number } | undefined;
  let pressed: HTMLButtonElement | null = null;
  let moved = false;
  let bottom = false;
  function atEnd() {
    // Loading the final rows can add wraps or a sideways scroll bar.
    // Follow that edge until the reader actually scrolls away from it.
    if (bottom && host.scrollTop + host.clientHeight < host.scrollHeight - 1)
      bottom = false;
    return bottom;
  }
  const capture = { capture: true, signal };
  root.addEventListener(
    "pointerdown",
    (e) => {
      if (!e.isPrimary || e.button !== 0 || drag) return;
      moved = false;
      pressed = null;
      // A short file still has clickable marks and can become scrollable mid-drag.
      const box = vp.getBoundingClientRect();
      const grab = box.height ? (e.clientY - box.top) / box.height : 0.5;
      drag = {
        id: e.pointerId,
        x: e.clientX,
        y: e.clientY,
        grab: grab >= 0 && grab <= 1 ? grab : 0.5,
      };
      // A live reply or resize can replace a marker mid-drag. Capture on
      // the permanent strip and keep the button only for a stationary click.
      pressed = e.target instanceof Element ? e.target.closest("button") : null;
      root.setPointerCapture(e.pointerId);
      e.preventDefault();
    },
    capture,
  );
  root.addEventListener(
    "pointermove",
    (e) => {
      if (e.pointerId !== drag?.id) return;
      if (!(e.buttons & 1)) {
        moved = true;
        end();
        return;
      }
      if (
        !root.classList.contains("dragging") &&
        Math.abs(e.clientY - drag.y) < 3
      ) {
        if (Math.abs(e.clientX - drag.x) >= 3) moved = true;
        return;
      }
      moved = true;
      root.classList.add("dragging");
      const { limit, size, travel } = geometry();
      if (travel <= 0) return;
      const top =
        e.clientY - root.getBoundingClientRect().top - drag.grab * size;
      bottom = top >= travel;
      host.scrollTop = (limit * Math.max(0, Math.min(top, travel))) / travel;
    },
    capture,
  );
  function end() {
    drag = undefined;
    root.classList.remove("dragging");
  }
  function release(e: PointerEvent) {
    if (e.pointerId !== drag?.id) return;
    if (
      e.type !== "pointerup" ||
      Math.abs(e.clientX - drag.x) >= 3 ||
      Math.abs(e.clientY - drag.y) >= 3
    )
      moved = true;
    end();
  }
  root.addEventListener("pointerup", release, capture);
  root.addEventListener("pointercancel", release, capture);
  root.addEventListener("lostpointercapture", release, capture);
  signal.addEventListener("abort", end);
  root.addEventListener(
    "click",
    (e) => {
      if (!e.detail) return;
      const button = pressed;
      pressed = null;
      if (moved || (button && e.target === root)) {
        e.stopPropagation();
        e.preventDefault();
        if (!moved && button && root.contains(button)) button.click();
      }
    },
    capture,
  );
  root.addEventListener(
    "wheel",
    (e) => {
      if (e.ctrlKey || !e.deltaY) return;
      host.scrollTop += e.deltaY * wheelPixels(e, host);
      e.preventDefault();
    },
    { signal, passive: false },
  );
  root.addEventListener(
    "click",
    (e) => {
      const { left, top, height } = canvas.getBoundingClientRect();
      // A click reports a whole pixel, but the canvas can start between
      // pixels. Test the pixel's intersection with the painted rectangle.
      const x = e.clientX - left;
      const y = e.clientY - top;
      if (x + 1 > amberLeft && x < amberLeft + amberWidth) {
        // The minimum paint height can put several ranges under one pixel.
        // Only jump to an exact cell when the click identifies one range.
        const hits = ranges.filter((r) => y + 1 > r.top && y < r.bottom);
        if (hits.length > 1) return;
        if (hits.length) return jump(hits[0].row, hits[0].side);
      }
      const pos = (y / height) * total;
      const near = (r: Interval) => (Math.abs(pos - r[0]) * height) / total < 3;
      const hit = marks?.changes.find(near);
      jump(hit?.[0] ?? Math.floor(pos));
    },
    { signal },
  );
  const leaveEnd = () => {
    bottom = false;
  };
  return { draw, move, atEnd, leaveEnd };
}
