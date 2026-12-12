import type { Rows } from "./rows";
import {
  type Point,
  type Selection,
  selectedText,
  selectionBounds,
  units,
} from "./target";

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
  name = "selection",
) {
  const layer = new Highlight();
  CSS.highlights.set(name, layer);
  if (!selection || selection.pendingSide) return;
  const { first: a, last: b, end } = selectionBounds(selection);
  const side = selection.anchor.side;
  for (const [i, line] of lines) {
    if (i < a.row || i > end) continue;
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
  return layer;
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
