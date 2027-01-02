import type { Hit } from "../searchStream";
import { color } from "./paint";
import type { Rows } from "./rows";

// Keep match coordinates independent of syntax spans and viewport paging.
export function findLayer(
  rail: HTMLElement,
  rows: Rows,
  lines: Map<number, HTMLElement>,
) {
  const canvas = document.createElement("canvas");
  canvas.className = "findMarks";
  canvas.width = 6;
  canvas.height = 1200;
  rail.append(canvas);
  const byLine = new Map<string, Hit[]>();
  let active: Hit | undefined;
  let previous: Hit[] | undefined;
  function paint() {
    if (!byLine.size) return;
    const matches = new Highlight(),
      current = new Highlight();
    CSS.highlights.set("found", matches);
    CSS.highlights.set("current-match", current);
    for (const [i, node] of lines) {
      for (const side of ["head", "base"] as const) {
        const cell = rows.data.get(i)?.[side];
        const hits = cell && byLine.get(side + cell.line);
        if (!hits) continue;
        const code = node.querySelector(`[data-side=${side}] code`);
        if (!code) continue;
        const nodes = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
        let text = nodes.nextNode(),
          column = 0,
          offset = 0;
        function boundary(range: Range, n: number, start: boolean) {
          while (text) {
            const part = text.textContent ?? "";
            while (column < n && offset < part.length) {
              offset += (part.codePointAt(offset) ?? 0) > 65535 ? 2 : 1;
              column++;
            }
            if (column === n) {
              if (start) range.setStart(text, offset);
              else range.setEnd(text, offset);
              return;
            }
            text = nodes.nextNode();
            offset = 0;
          }
        }
        for (const hit of hits) {
          const range = document.createRange();
          boundary(range, hit.start, true);
          boundary(range, hit.end, false);
          (hit === active ? current : matches).add(range);
        }
      }
    }
  }
  function clear() {
    // They can be those of the other pane.
    if (!byLine.size) return;
    CSS.highlights.delete("found");
    CSS.highlights.delete("current-match");
  }
  function show(hits: Hit[], selected?: Hit) {
    clear();
    active = selected;
    if (previous === hits) return paint();
    // The first canvas clear can synchronously start the graphics backend.
    // Keep it off the source paint path until there are marks to draw or erase.
    if (!hits.length && !byLine.size) return;
    previous = hits;
    byLine.clear();
    const ctx = canvas.getContext("2d");
    ctx?.clearRect(0, 0, 6, 1200);
    if (ctx && hits.length) ctx.fillStyle = color(canvas, "match-current");
    for (const hit of hits) {
      const key = hit.side + hit.line;
      let list = byLine.get(key);
      if (!list) {
        list = [];
        byLine.set(key, list);
        ctx?.fillRect(
          0,
          (1196 * (hit.line - 1)) / (rows.page?.[hit.side].lines || 1),
          6,
          4,
        );
      }
      list.push(hit);
    }
    paint();
  }
  function recolor() {
    if (!previous?.length) return;
    const hits = previous;
    previous = undefined;
    show(hits, active);
  }
  return { paint, show, clear, recolor };
}
