import type { Side } from "../api";
import type { Row } from "./rows";
import type { Point } from "./target";

type Boundary = { node: Node; offset: number; column: number; index: number };
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

// Measure shaping only for visible text. Scrolling changes the origin of
// a line's ink but never the measured advances.
function geometry(
  source: Element,
  text: string,
  counted: boolean,
  height: number,
) {
  const range = document.createRange();
  if (counted && /^[ -~]*$/.test(text)) {
    const width = source.getBoundingClientRect().width / text.length;
    return (x: number, _y: number, _box: DOMRect, boundary: boolean) => {
      const { left } = source.getBoundingClientRect();
      return width
        ? 1 +
            Math.max(
              0,
              Math.min(
                text.length,
                (boundary ? Math.round : Math.floor)((x - left) / width),
              ),
            )
        : 1;
    };
  }

  // A grapheme can span several scalar columns and several syntax runs.
  const nodes = document.createTreeWalker(source, NodeFilter.SHOW_TEXT);
  let node = nodes.nextNode(),
    start = 0,
    column = 1;
  const points: Boundary[] = [];
  const starts = new Map<Node, number>();
  for (const { index, segment } of graphemes.segment(text)) {
    while (node && index >= start + (node.textContent?.length ?? 0)) {
      start += node.textContent?.length ?? 0;
      node = nodes.nextNode();
    }
    if (!node) break;
    starts.set(node, start);
    points.push({ node, offset: index - start, column, index });
    column += Array.from(segment).length;
  }
  // Let the shaper locate the nearest caret. Visual x can run backwards
  // within a line. Only the logical offsets are ordered.
  return (
    clientX: number,
    clientY: number,
    box: DOMRect,
    boundary: boolean,
  ) => {
    const caret = document.caretPositionFromPoint(
      Math.max(box.left + 1, Math.min(clientX, box.right - 1)),
      Math.max(box.top + 1, Math.min(clientY, box.bottom - 1)),
    );
    if (!caret) return clientX <= box.left ? 1 : column;
    const start = starts.get(caret.offsetNode);
    if (start === undefined) return clientX <= box.left ? 1 : column;
    const offset = start + caret.offset;
    let lo = 0,
      hi = points.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (points[mid].index < offset) lo = mid + 1;
      else hi = mid;
    }
    // A drag needs the caret. Pointing and double-click need the glyph
    // under the pointer, which may be just before that caret.
    if (!boundary && lo) {
      const a = points[lo - 1],
        b = points[lo];
      range.setStart(a.node, a.offset);
      if (b) range.setEnd(b.node, b.offset);
      else range.setEnd(source, source.childNodes.length);
      for (const rect of range.getClientRects()) {
        if (
          clientX >= rect.left &&
          clientX < rect.right &&
          Math.abs(clientY - rect.top - rect.height / 2) < height / 2
        )
          return a.column;
      }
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
  // Whether a column follows from the distance, unwrapped in a fixed-width font.
  counted: boolean,
  height: number,
) {
  function bind(side: Side) {
    const cell = row[side];
    const box = split ? line.children[Number(side === "head")] : line;
    const source = box?.querySelector("code");
    if (!cell || !source) return;
    // Peek has no box around the text.
    const ink = source.querySelector(".ink") ?? source;
    let measure: ReturnType<typeof geometry> | undefined;
    let end: number | undefined;
    return (x: number, y: number, boundary: boolean) => {
      const box = source.getBoundingClientRect();
      // Dragging into the gutter selects from the first column. Pointing
      // there still targets the line, but must not follow its first name.
      if (!boundary && x < box.left) {
        end ??= Array.from(cell.text).length + 1;
        return end;
      }
      measure ??= geometry(ink, cell.text, counted, height);
      return measure(x, y, box, boundary);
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
