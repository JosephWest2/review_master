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

// CSS highlight names belong to the document, even with two readers.
export function layerName(rows: Rows, name: string) {
  return rows.input.source_side ? `peek-${name}` : name;
}

// Map scalar columns to a DOM range even before the file's links arrive.
export function sourceRange(
  line: HTMLElement,
  side: Point["side"],
  text: string,
  first?: number,
  end?: number,
) {
  const code =
    line.querySelector(`[data-side=${side}] code`) ??
    (line.childElementCount === 1 ? line.querySelector("code") : null);
  if (!code) return;
  const range = document.createRange();
  range.selectNodeContents(code);
  const boundary = (column: number, start: boolean) => {
    let offset = units(text, column);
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
  if (first !== undefined) boundary(first, true);
  if (end !== undefined) boundary(end, false);
  return range;
}

export function shade(
  rows: Rows,
  lines: Map<number, HTMLElement>,
  selection?: Selection,
  name = "selection",
) {
  const layer = new Highlight();
  CSS.highlights.set(layerName(rows, name), layer);
  if (!selection || selection.pendingSide) return;
  const { first: a, last: b, end } = selectionBounds(selection);
  const side = selection.anchor.side;
  for (const [i, line] of lines) {
    if (i < a.row || i > end) continue;
    const c = rows.data.get(i)?.[side];
    if (!c) continue;
    const range = sourceRange(
      line,
      side,
      c.text,
      !selection.whole && i === a.row ? a.column : undefined,
      !selection.whole && i === b.row ? b.column : undefined,
    );
    if (range) layer.add(range);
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
