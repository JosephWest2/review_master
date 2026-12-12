import type { Side } from "../api";
import type { Row } from "./rows";
import type { Point } from "./target";

type Boundary = { node: Node; offset: number; column: number };
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

// Measure shaping only for visible text. Cache offsets relative to the
// source, so scrolling changes the origin but never the measured advances.
function geometry(
  source: HTMLElement,
  text: string,
  wrap: boolean,
  height: number,
) {
  const range = document.createRange();
  if (!wrap && /^[ -~]*$/.test(text)) {
    range.selectNodeContents(source);
    const rect = range.getBoundingClientRect();
    const left =
      rect.left - source.getBoundingClientRect().left + source.scrollLeft;
    const width = rect.width / text.length;
    return (x: number, _y: number, _box: DOMRect, boundary: boolean) =>
      width
        ? 1 +
          Math.max(
            0,
            Math.min(
              text.length,
              (boundary ? Math.round : Math.floor)((x - left) / width),
            ),
          )
        : 1;
  }

  // A grapheme can span several scalar columns and several syntax runs.
  const nodes = document.createTreeWalker(source, NodeFilter.SHOW_TEXT);
  let node = nodes.nextNode(),
    start = 0,
    column = 1;
  const points: Boundary[] = [];
  for (const { index, segment } of graphemes.segment(text)) {
    while (node && index >= start + (node.textContent?.length ?? 0)) {
      start += node.textContent?.length ?? 0;
      node = nodes.nextNode();
    }
    if (!node) break;
    points.push({ node, offset: index - start, column });
    column += Array.from(segment).length;
  }
  const bounds = new Map<number, { x: number; y: number; width: number }>();
  return (x: number, y: number, box: DOMRect, boundary: boolean) => {
    let lo = 0,
      hi = points.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      let pos = bounds.get(mid);
      if (!pos) {
        const a = points[mid],
          b = points[mid + 1];
        range.setStart(a.node, a.offset);
        if (b) range.setEnd(b.node, b.offset);
        else range.setEnd(source, source.childNodes.length);
        const r = range.getClientRects()[0];
        if (!r) return column;
        pos = {
          x: r.left - box.left + source.scrollLeft,
          width: r.width,
          y: r.top + r.height / 2 - box.top,
        };
        bounds.set(mid, pos);
      }
      if (
        y >= pos.y + height / 2 ||
        (y >= pos.y - height / 2 &&
          x >= pos.x + (boundary ? 0.5 : 1) * pos.width)
      )
        lo = mid + 1;
      else hi = mid;
    }
    return points[lo]?.column ?? column;
  };
}

// Bind painted runs once, outside the pointer path. Row and side come
// from the height index and the split, never the event's target element.
export function rowHit(
  line: HTMLElement,
  row: Row,
  index: number,
  split: boolean,
  wrap: boolean,
  height: number,
) {
  function bind(side: Side) {
    const cell = row[side];
    const source =
      line.children[Number(split && side === "head")]?.querySelector("code");
    if (!cell || !source) return;
    let measure: ReturnType<typeof geometry> | undefined;
    return (x: number, y: number, boundary: boolean) => {
      const box = source.getBoundingClientRect();
      measure ??= geometry(source, cell.text, wrap, height);
      return measure(
        x - box.left + source.scrollLeft,
        y - box.top,
        box,
        boundary,
      );
    };
  }
  const cells = { head: bind("head"), base: bind("base") };
  return (
    x: number,
    y: number,
    side: Side,
    boundary: boolean,
  ): Point | undefined => {
    const column = cells[side]?.(x, y, boundary);
    if (column !== undefined) return { row: index, side, column };
  };
}
