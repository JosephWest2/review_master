import type { Side } from "../api";
import type { Row, Rows } from "./rows";
import {
  ordered,
  type Point,
  type Selection,
  selectedText,
  units,
} from "./target";

// Use the browser's shaped glyph boundaries for tabs, ligatures, wide
// characters, combining marks and soft wraps. Offsets exclude the gutter.
export function hit(
  line: HTMLElement,
  row: Row,
  x: number,
  y: number,
  side?: Side,
): Point | undefined {
  const cells = line.querySelectorAll<HTMLElement>(".cell");
  const cell =
    cells.length === 1
      ? cells[0]
      : cells[
          side
            ? Number(side === "head")
            : Number(x >= cells[1].getBoundingClientRect().left)
        ];
  const source = cell.querySelector("code");
  if (!source) return;
  const which = side ?? (cell.dataset.side as Side);
  const value = row[which];
  if (!value) return;
  const box = source.getBoundingClientRect();
  const pos = document.caretPositionFromPoint(
    Math.max(box.left + 1, Math.min(x, box.right - 1)),
    Math.max(box.top + 1, Math.min(y, box.bottom - 1)),
  );
  let column = 1;
  if (pos && source.contains(pos.offsetNode)) {
    const range = document.createRange();
    range.selectNodeContents(source);
    range.setEnd(pos.offsetNode, pos.offset);
    column += Array.from(range.toString()).length;
  } else if (x > box.left) column += Array.from(value.text).length;
  return { row: Number(line.dataset.row), side: which, column };
}

export function word(point: Point, text: string): Selection {
  const offset = units(text, point.column);
  const part = new Intl.Segmenter(undefined, { granularity: "word" })
    .segment(text)
    .containing(Math.min(offset, text.length - 1));
  const column = part ? Array.from(text.slice(0, part.index)).length + 1 : 1;
  return {
    anchor: { ...point, column },
    focus: {
      ...point,
      column: column + Array.from(part?.segment ?? "").length,
    },
    whole: false,
  };
}

export function shade(
  rows: Rows,
  lines: Map<number, HTMLElement>,
  selection?: Selection,
) {
  const layer = new Highlight();
  CSS.highlights.set("selection", layer);
  if (!selection || selection.pendingSide) return;
  const [a, b] = ordered(selection);
  const side = selection.anchor.side;
  for (const [i, line] of lines) {
    if (i < a.row || i > b.row) continue;
    const c = rows.data.get(i)?.[side];
    const code =
      line.querySelector(`[data-side=${side}] code`) ??
      (line.childElementCount === 1 ? line.querySelector("code") : null);
    if (!c || !code) continue;
    const range = document.createRange();
    range.selectNodeContents(code);
    const boundary = (column: number, start: boolean) => {
      let offset = units(c.text, column);
      const nodes = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
        const size = node.textContent?.length ?? 0;
        if (offset <= size) {
          if (start) range.setStart(node, offset);
          else range.setEnd(node, offset);
          return;
        }
        offset -= size;
      }
    };
    if (!selection.whole) {
      if (i === a.row) boundary(a.column, true);
      if (i === b.row) boundary(b.column, false);
    }
    layer.add(range);
  }
}

export function copy(
  rows: Rows,
  selection: Selection,
  fail: (e: unknown) => void,
) {
  const text = selectedText(rows, selection);
  // Give the browser the promise while the user gesture is still active.
  const clipboard = navigator.clipboard;
  const done =
    typeof ClipboardItem === "undefined"
      ? text.then((value) => clipboard.writeText(value))
      : clipboard.write([
          new ClipboardItem({
            "text/plain": text.then(
              (value) => new Blob([value], { type: "text/plain" }),
            ),
          }),
        ]);
  done.catch(fail);
}
