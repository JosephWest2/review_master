import type { Side } from "../api";
import { element } from "./paint";
import type { Rows } from "./rows";

export interface Marker {
  side: Side;
  line: number;
  // The part of the line it is about. The end can be on a later line.
  columns?: [number, number?];
  title: string;
  kind: "comment" | "draft" | "resolved" | "annotation";
  unread?: boolean;
  open(row: number, stripLines?: Partial<Record<Side, number>>): void;
}

// Both the gutter and the overview use display offsets for this layout.
// Resolve offscreen positions once per file. Never wait for a lookup to
// display a visible marker, or rebuild a source row to add one.
export function markerLayer(
  root: HTMLElement,
  rows: Rows,
  lines: Map<number, HTMLElement>,
  split: boolean,
  jump: (row: number, side: Side, columns?: Marker["columns"]) => void,
  fail: (error: unknown) => void,
  signal: AbortSignal,
) {
  const preview = element("div", "markPreview");
  preview.dataset.area = "pop-up";
  preview.hidden = true;
  root.parentElement?.append(preview);
  signal.addEventListener("abort", () => preview.remove());
  const layer = element("div", "threadMarks");
  root.append(layer);
  let byLine = new Map<string, Marker[]>();
  let generation = 0;
  const offsets = new Map<string, Promise<number | undefined>>();
  type Located = { mark: Marker; row: number };
  let overview: Located[] = [];
  const cycles = new Map<string, number>();
  function button(items: Located[], top?: number) {
    const group = items.map((item) => item.mark);
    const first = group[0];
    const key = `${top === undefined ? "gutter" : "strip"}:${first.kind === "annotation" ? "notes" : "comments"}:${first.side}:${first.line}`;
    const mark = document.createElement("button");
    mark.type = "button";
    mark.tabIndex = -1;
    mark.className = `marker ${first.kind}${group.some((m) => m.unread) ? " unread" : ""}`;
    const label = group.map((m) => m.title).join("\n");
    mark.ariaLabel = label;
    if (top !== undefined) mark.style.top = `${top}px`;
    else if (group.length > 1) mark.textContent = String(group.length);
    mark.onpointerenter = () => {
      if (document.querySelector(".blurb:not([inert])")) return;
      const box = mark.getBoundingClientRect();
      preview.textContent = label;
      preview.hidden = false;
      preview.style.left = `${Math.max(4, Math.min(innerWidth - preview.offsetWidth - 6, box.left))}px`;
      preview.style.top = `${box.bottom + preview.offsetHeight + 8 < innerHeight ? box.bottom + 4 : box.top - preview.offsetHeight - 4}px`;
    };
    mark.onpointerleave = () => {
      preview.hidden = true;
    };
    mark.onpointerdown = (e) => e.stopPropagation();
    mark.onclick = (e) => {
      e.stopPropagation();
      preview.hidden = true;
      const index = (cycles.get(key) ?? 0) % items.length;
      const item = items[index];
      if (items.length > 1) cycles.set(key, index + 1);
      if (top === undefined) return item.mark.open(item.row);
      // The destination page may still be in flight. We already located
      // both sides of every marked row, including rows sharing this slot.
      const stripLines: Partial<Record<Side, number>> = {};
      for (const { row, mark } of items)
        if (row === item.row) stripLines[mark.side] = mark.line;
      jump(item.row, item.mark.side, item.mark.columns);
      item.mark.open(item.row, stripLines);
    };
    return mark;
  }
  // A thread and an annotation can share a line. Each has a separate
  // control, including in slots representing more than one display row.
  function append(box: Element, items: Located[], top?: number) {
    const comments = items.filter(({ mark }) => mark.kind !== "annotation");
    const notes = items.filter(({ mark }) => mark.kind === "annotation");
    if (comments.length) box.append(button(comments, top));
    if (notes.length) box.append(button(notes, top));
  }
  function layout() {
    // Rows can be much closer than one pixel on the overview. One
    // hit area per slot keeps adjacent buttons from covering each other.
    const height = root.clientHeight;
    const count = Math.max(1, Math.floor(height / 6));
    const slots = new Map<number, Located[]>();
    for (const item of overview) {
      const slot = Math.floor(
        ((item.row + 0.5) * count) / (rows.page?.total ?? 1),
      );
      if (!slots.has(slot)) slots.set(slot, []);
      slots.get(slot)?.push(item);
    }
    layer.replaceChildren();
    for (const [slot, group] of slots)
      append(layer, group, ((slot + 0.5) * height) / count);
  }
  const resize = new ResizeObserver(layout);
  resize.observe(root);
  signal.addEventListener("abort", () => resize.disconnect());
  function decorate(node: HTMLElement, row: number) {
    const data = rows.data.get(row);
    if (!data) return;
    const groups = new Map<Element, Marker[]>();
    for (const side of ["head", "base"] as const) {
      const cell = data[side];
      if (!cell) continue;
      const marks = byLine.get(`${side}:${cell.line}`);
      if (!marks) continue;
      const box = node.children[Number(split && side === "head")];
      groups.set(box, [...(groups.get(box) ?? []), ...marks]);
    }
    for (const [box, group] of groups)
      append(
        box,
        group.map((mark) => ({ mark, row })),
      );
  }
  function update(marks: Marker[]) {
    const id = ++generation;
    preview.hidden = true;
    byLine = new Map();
    layer.replaceChildren();
    for (const mark of marks) {
      const key = `${mark.side}:${mark.line}`;
      if (!byLine.has(key)) byLine.set(key, []);
      byLine.get(key)?.push(mark);
    }
    for (const [i, node] of lines) {
      for (const old of node.querySelectorAll(".marker")) old.remove();
      decorate(node, i);
    }
    overview = [];
    const locations = Array.from(byLine, async ([key, group]) => {
      const { side, line } = group[0];
      try {
        let position = offsets.get(key);
        if (!position) {
          position = rows.locate(side, line);
          offsets.set(key, position);
        }
        const row = await position;
        return row === undefined ? [] : group.map((mark) => ({ mark, row }));
      } catch (error) {
        offsets.delete(key);
        if (!signal.aborted && id === generation) fail(error);
        return [];
      }
    });
    Promise.all(locations).then((groups) => {
      if (signal.aborted || id !== generation) return;
      overview = groups.flat().sort((a, b) => a.row - b.row);
      layout();
    });
  }
  return {
    update,
    decorate,
    hide: () => {
      preview.hidden = true;
    },
  };
}
