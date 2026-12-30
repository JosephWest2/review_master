import type { Side } from "../api";
import type { Kind } from "../comments/model";
import { element } from "./paint";
import type { Found, Rows } from "./rows";

export interface Marker {
  side: Side;
  line: number;
  // The part of the line it is about. The end can be on a later line.
  columns?: [number, number?];
  // Tells apart the threads on one line. An annotation opens its whole line.
  id?: string;
  title: string;
  kind: Kind | "annotation";
  // Whose turn it is with a comment, as `standing` says. A draft has none.
  rank?: number;
  unread?: boolean;
  open(row: number, stripLines?: Partial<Record<Side, number>>): void;
}

// The first one on a line gives the mark its sign, so the one that needs the person
// most. A draft is theirs to finish. Of those that wait for an agent, a push that
// none has yet comes first, and an ordinary comment last. Its sign says the least.
const urgent: Marker["kind"][] = [
  "draft",
  "held",
  "push",
  "received",
  "taken",
  "comment",
];
export const byTurn = (a: Marker, b: Marker) =>
  (a.rank ?? -1) - (b.rank ?? -1) ||
  urgent.indexOf(a.kind) - urgent.indexOf(b.kind);

export function howMany(marks: Marker[]) {
  const n = marks.length;
  const notes = marks.every((mark) => mark.kind === "annotation");
  return `${n} ${notes ? "note" : "comment"}${n === 1 ? "" : "s"}`;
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
  const located = new Map<string, Found | undefined>();
  // Those of lines that are left out. The count of the lines is marked, as no
  // mark is about the line beside it.
  const hidden = new Map<string, Found>();
  type Located = { mark: Marker; row: number };
  let overview: Located[] = [];
  // The button opens the mark it opened longest ago, so marks can come and go
  // without restarting its cycle.
  const opened = new Map<string, number>();
  let clicks = 0;
  // A refresh keeps a button while it still has any of its marks. Replacing
  // it would drop a click between its press and its release.
  const drawn = new WeakMap<Element, Map<string, Located>>();
  let hovered: HTMLElement | undefined;
  function describe(mark: HTMLElement) {
    const box = mark.getBoundingClientRect();
    preview.textContent = mark.ariaLabel;
    preview.hidden = false;
    preview.style.left = `${Math.max(4, Math.min(innerWidth - preview.offsetWidth - 6, box.left))}px`;
    preview.style.top = `${box.bottom + preview.offsetHeight + 8 < innerHeight ? box.bottom + 4 : box.top - preview.offsetHeight - 4}px`;
  }
  function button(strip: boolean) {
    const mark = document.createElement("button");
    mark.type = "button";
    mark.tabIndex = -1;
    mark.onpointerenter = () => {
      if (document.querySelector(".blurb:not([inert])")) return;
      hovered = mark;
      describe(mark);
    };
    let from: PointerEvent | undefined;
    mark.onpointerleave = (e) => {
      hovered = undefined;
      preview.hidden = true;
      // A press that leaves it marks lines, like one beside it.
      if (from && !strip && e.buttons & 1)
        mark.parentElement?.dispatchEvent(
          new PointerEvent("pointerdown", from),
        );
      from = undefined;
    };
    let pressed: Map<string, Located> | undefined;
    mark.onpointerdown = (e) => {
      e.stopPropagation();
      from = e;
      pressed = drawn.get(mark);
    };
    mark.onclick = (e) => {
      e.stopPropagation();
      from = undefined;
      preview.hidden = true;
      const now = drawn.get(mark) ?? new Map<string, Located>();
      // A mark that arrived during the press is not what was clicked.
      const shown = pressed ?? now;
      pressed = undefined;
      const [key] = [...now.keys()]
        .filter((k) => shown.has(k))
        .sort((a, b) => (opened.get(a) ?? 0) - (opened.get(b) ?? 0));
      const item = now.get(key);
      if (!item) return;
      opened.set(key, ++clicks);
      // An agent's note names its lines, which New only can leave out here.
      const { side, line } = item.mark;
      if (!strip && !hidden.has(`${side}:${line}`))
        return item.mark.open(item.row);
      // The destination page may still be in flight. We already located
      // both sides of every marked row, including rows sharing this slot.
      const stripLines: Partial<Record<Side, number>> = {};
      for (const { row, mark } of now.values())
        if (row === item.row) stripLines[mark.side] = mark.line;
      jump(item.row, item.mark.side, item.mark.columns);
      item.mark.open(item.row, stripLines);
    };
    return mark;
  }
  // A thread and an annotation can share a line. Each has a separate
  // control, including in slots representing more than one display row.
  function show(box: Element, slots: { items: Located[]; top?: number }[]) {
    const old = Array.from(box.children).filter((node) => drawn.has(node));
    const wanted = slots.flatMap(({ items, top }) =>
      [false, true].flatMap((notes) => {
        const own = items
          .filter((i) => (i.mark.kind === "annotation") === notes)
          .sort((a, b) => byTurn(a.mark, b.mark));
        return own.length ? [{ items: own, top }] : [];
      }),
    );
    // Moving a button loses its click too, so keep only those in order.
    let from = 0;
    const next = wanted.map(({ items, top }) => {
      const group = items.map((item) => item.mark);
      const first = group[0];
      const place = top === undefined ? "gutter" : "strip";
      const own = new Map(
        items.map((i) => [
          `${place}:${i.mark.side}:${i.mark.line}:${i.mark.id ?? ""}`,
          i,
        ]),
      );
      const at = old.findIndex(
        (n, i) =>
          i >= from && [...own.keys()].some((k) => drawn.get(n)?.has(k)),
      );
      const mark =
        at < 0 ? button(top !== undefined) : (old[at] as HTMLButtonElement);
      if (at >= 0) from = at + 1;
      drawn.set(mark, own);
      mark.className = `marker ${first.kind}${group.some((m) => m.unread) ? " unread" : ""}${group.length > 9 ? " many" : ""}`;
      mark.ariaLabel = group.map((m) => m.title).join("\n");
      if (top !== undefined) mark.style.top = `${top}px`;
      else {
        const sign =
          mark.querySelector("i") ?? mark.appendChild(element("i", "sign-of"));
        sign.dataset.kind = first.kind;
        sign.textContent = group.length > 1 ? String(group.length) : "";
      }
      return mark;
    });
    for (const node of old)
      if (!next.includes(node as HTMLButtonElement)) node.remove();
    let after: Element | null = null;
    for (const mark of next.reverse()) {
      if (mark.parentNode !== box) box.insertBefore(mark, after);
      after = mark;
    }
  }
  function refreshPreview() {
    if (preview.hidden) return;
    if (hovered?.isConnected) describe(hovered);
    else preview.hidden = true;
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
    show(
      layer,
      Array.from(slots, ([slot, items]) => ({
        items,
        top: ((slot + 0.5) * height) / count,
      })),
    );
    refreshPreview();
  }
  const resize = new ResizeObserver(layout);
  resize.observe(root);
  signal.addEventListener("abort", () => resize.disconnect());
  function decorate(node: HTMLElement, row: number, old?: Iterable<Element>) {
    const groups = new Map<Element, Marker[]>();
    for (const { parentElement } of old ?? [])
      if (parentElement) groups.set(parentElement, []);
    const data = rows.data.get(row);
    for (const side of ["head", "base"] as const) {
      const cell = data?.[side];
      if (!cell) continue;
      const marks = byLine.get(`${side}:${cell.line}`);
      if (!marks) continue;
      const box = node.children[Number(split && side === "head")];
      groups.set(box, [...(groups.get(box) ?? []), ...marks]);
    }
    const unseen: Marker[] = [];
    for (const [key, at] of hidden) {
      if (at.row !== row) continue;
      const marks = byLine.get(key) ?? [];
      const box = node.children[0];
      if (at.old !== "replaced") unseen.push(...marks);
      else groups.set(box, [...(groups.get(box) ?? []), ...marks]);
    }
    // Nothing looks for it in the other layouts, or without such a comment.
    const count =
      hidden.size > 0 && node.querySelector<HTMLElement>(".removed, .leftOut");
    if (count) {
      const n = unseen.length;
      const label = howMany(unseen);
      if (n) count.dataset.comments = label;
      else delete count.dataset.comments;
      count.classList.toggle(
        "resolved",
        n > 0 && unseen.every((mark) => mark.kind === "resolved"),
      );
      node.ariaDescription = n
        ? `${label} on the ${count.matches(".removed") ? "removed" : "unchanged"} lines`
        : null;
    }
    for (const [box, group] of groups)
      show(box, [{ items: group.map((mark) => ({ mark, row })) }]);
  }
  // Marks whose rows are known stay on the strip while others are located.
  function place() {
    overview = Array.from(byLine).flatMap(([key, group]) => {
      const row = located.get(key)?.row;
      return row === undefined ? [] : group.map((mark) => ({ mark, row }));
    });
    overview.sort((a, b) => a.row - b.row);
    layout();
  }
  // One request finds them all. One that fails is made again a few times, and
  // then with the next update. Later marks do not wait for its answer.
  const asked = new Set<string>();
  async function locate() {
    const missing = [...byLine].flatMap(([key, [{ side, line }]]) =>
      located.has(key) || asked.has(key) ? [] : [{ key, side, line }],
    );
    if (!missing.length) return;
    for (const { key } of missing) asked.add(key);
    for (let failures = 0; !signal.aborted; ) {
      try {
        const found = await rows.find(missing);
        if (signal.aborted) break;
        missing.forEach(({ key }, i) => {
          located.set(key, found[i]);
          if (found[i]?.old) hidden.set(key, found[i]);
        });
        place();
        if (hidden.size) for (const [i, node] of lines) decorate(node, i);
        break;
      } catch (error) {
        if (signal.aborted) break;
        if (++failures > 3) {
          fail(error);
          break;
        }
        await new Promise((resolve) =>
          setTimeout(resolve, 250 * 2 ** (failures - 1)),
        );
      }
    }
    for (const { key } of missing) asked.delete(key);
  }
  function update(marks: Marker[]) {
    byLine = new Map();
    for (const mark of marks) {
      const key = `${mark.side}:${mark.line}`;
      if (!byLine.has(key)) byLine.set(key, []);
      byLine.get(key)?.push(mark);
    }
    for (const [i, node] of lines)
      decorate(node, i, node.querySelectorAll(".marker"));
    place();
    locate();
  }
  // Old lines whose marks are on this row in New only.
  function oldLines(row: number) {
    return [...hidden].flatMap(([key, at]) => {
      const mark = at.row === row && byLine.get(key)?.[0];
      return mark ? [mark.line] : [];
    });
  }
  return {
    update,
    decorate,
    oldLines,
    hide: () => {
      preview.hidden = true;
    },
  };
}
