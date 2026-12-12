import type { Side } from "../api";
import type { Position } from "../navigation";
import { element, Heights, paintRow, strip } from "./paint";
import type { Page, Rows } from "./rows";
import { copy, hit, shade, word } from "./selection";
import { ordered, type Point, type Selection, type Viewer } from "./target";

interface Options {
  wrap: boolean;
  start: number;
  position?: Position;
  fail: (e: unknown) => void;
  report: (line: number, side: Side) => void;
}
export function renderCode(
  host: HTMLElement,
  marks: HTMLElement,
  rows: Rows,
  page: Page,
  options: Options,
): Viewer {
  const { total } = page;
  const split = page.comparison && rows.input.layout === "split";
  const { wrap } = options;
  const controller = new AbortController();
  const { signal } = controller;
  const lines = new Map<number, HTMLElement>();
  const block = element("div", "block");
  host.replaceChildren(block);
  host.classList.toggle("wrap", wrap);
  host.classList.toggle("split", split);
  host.style.setProperty(
    "--digits",
    String(
      Math.max(3, String(Math.max(page.base.lines, page.head.lines)).length),
    ),
  );
  host.ariaLabel = page.path;
  let heights = new Heights(
    total,
    parseFloat(getComputedStyle(host).lineHeight),
    wrap,
  );
  let active = options.start,
    side: Side = options.position?.side ?? (page.after ? "head" : "base"),
    column = 1;
  let selection: Selection | undefined, drag: Point | undefined;
  let pointer: { x: number; y: number } | undefined;
  let fetching = false,
    frame = 0;
  const rail = strip(marks, page, jump);
  function focus() {
    host.focus({ preventScroll: true });
  }
  function position() {
    const row = heights.row(host.scrollTop);
    const data = rows.data.get(row);
    const cell = data?.head ?? data?.base;
    if (cell)
      return {
        line: cell.line,
        side: data?.head ? ("head" as const) : ("base" as const),
        offset: host.scrollTop - heights.top(row),
        left: host.scrollLeft,
      };
  }
  function selected() {
    if (!selection || selection.pendingSide) return;
    const [first, last] = ordered(selection);
    if (active >= first.row && active <= last.row && side === first.side)
      return selection;
  }
  function target() {
    const cell = rows.data.get(active)?.[side];
    if (cell)
      return {
        row: active,
        side,
        column,
        cell,
        path: side === "base" ? (page.previous ?? page.path) : page.path,
        selection: selected(),
      };
  }
  function announce() {
    const data = rows.data.get(active);
    // A blank split cell leaves the chosen column intact.
    if (data && !selection && !split) side = data.head ? "head" : "base";
    const node = lines.get(active);
    const spoken = data?.[side] ? side : data?.head ? "head" : "base";
    const cell = data?.[spoken];
    if (node && cell) {
      if (host.getAttribute("aria-activedescendant") !== node.id) {
        const old = host.querySelector<HTMLElement>(".active");
        if (old) {
          old.classList.remove("active");
          old.ariaSelected = "false";
        }
        node.classList.add("active");
        node.ariaSelected = "true";
        host.setAttribute("aria-activedescendant", node.id);
      }
      options.report(cell.line, spoken);
    } else host.removeAttribute("aria-activedescendant");
  }
  function load(first: number, end: number) {
    if (fetching || signal.aborted) return;
    fetching = true;
    rows.ensure(first, end).then(
      () => {
        fetching = false;
        if (!signal.aborted) draw();
      },
      (e) => {
        fetching = false;
        if (!signal.aborted) options.fail(e);
      },
    );
  }
  function draw() {
    const y = host.scrollTop;
    const top = heights.row(y);
    const bottom = heights.row(y + host.clientHeight);
    const first = Math.max(0, top - 10),
      end = Math.min(total, bottom + 12);
    let dirty = false;
    for (const [i, node] of lines) {
      if (i < first || i >= end) {
        node.remove();
        lines.delete(i);
        dirty = true;
      }
    }
    // Keep DOM reading order even when scrolling upward or filling a hole.
    let next: HTMLElement | null = null,
      missing = -1;
    for (let i = end - 1; i >= first; i--) {
      let node = lines.get(i);
      if (!node) {
        const row = rows.data.get(i);
        if (!row) {
          missing = i;
          continue;
        }
        node = paintRow(row, i, page, split);
        block.insertBefore(node, next);
        lines.set(i, node);
        dirty = true;
      }
      next = node;
    }
    if (wrap && dirty) {
      const anchor = pointer
        ? heights.row(y + pointer.y - host.getBoundingClientRect().top)
        : top;
      const before = heights.top(anchor);
      for (const [i, node] of lines) heights.measure(i, node.offsetHeight);
      block.style.height = `${heights.top(total)}px`;
      host.scrollTop = y + heights.top(anchor) - before;
    }
    if (dirty) {
      for (const [i, node] of lines) node.style.top = `${heights.top(i)}px`;
      if (selection) shade(rows, lines, selection);
    }
    rail.move(top, bottom);
    announce();
    if (missing >= 0)
      load(Math.max(0, missing - (missing < top ? 128 : 0)), end);
    else if (end < total && !rows.data.has(Math.min(total - 1, end + 192)))
      load(end, Math.min(total, end + 193));
  }
  function at(x: number, y: number, force?: Side) {
    const box = host.getBoundingClientRect();
    const row = heights.row(
      host.scrollTop +
        Math.max(0, Math.min(host.clientHeight - 1, y - box.top)),
    );
    const line = lines.get(row),
      data = rows.data.get(row);
    if (!line || !data) return;
    return hit(line, data, x, y, force);
  }
  function point(x: number, y: number) {
    const p = at(x, y, drag?.side);
    if (!p) return;
    active = p.row;
    side = p.side;
    column = p.column;
    if (drag) {
      selection = { anchor: drag, focus: p, whole: false };
      shade(rows, lines, selection);
    }
    announce();
  }
  function selectLines(anchor: Point, end: number) {
    // Shift extends from the anchor. Select all starts at row zero but
    // takes its side from the active row, just like a settled jump.
    let pendingSide = selection?.pendingSide;
    if (!split && !selection) {
      const row = active;
      const data = rows.data.get(row);
      if (data) anchor.side = data.head ? "head" : "base";
      else
        pendingSide = rows.ensure(row, row + 1).then(() => {
          const loaded = rows.data.get(row);
          if (!loaded) throw Error("Cannot locate the selection row.");
          return loaded.head ? "head" : "base";
        });
    }
    const next: Selection = {
      anchor,
      focus: { row: end, column: 1, side: anchor.side },
      whole: true,
      pendingSide,
    };
    selection = next;
    pendingSide?.then((resolved) => {
      if (signal.aborted || selection !== next) return;
      side = resolved;
      selection = {
        anchor: { ...anchor, side },
        focus: { ...next.focus, side },
        whole: true,
      };
      shade(rows, lines, selection);
      announce();
    }, options.fail);
  }
  function jump(row: number, which: Side = "head", extend = false) {
    pointer = undefined;
    const to = Math.max(0, Math.min(total - 1, row));
    if (extend) {
      const anchor = selection?.anchor ?? { row: active, column: 1, side };
      selectLines(anchor, to);
    } else selection = undefined;
    active = to;
    side = selection?.anchor.side ?? which;
    column = 1;
    const start = heights.top(active);
    if (
      start < host.scrollTop ||
      start + heights.line > host.scrollTop + host.clientHeight
    )
      host.scrollTop = Math.max(0, start - host.clientHeight * 0.25);
    focus();
    draw();
    shade(rows, lines, selection);
  }
  function change(direction: number) {
    const places = page.marks?.changes.map((r) => r[0]);
    if (!places?.length) return;
    if (direction < 0) places.reverse();
    jump(places.find((n) => (n - active) * direction > 0) ?? places[0]);
  }
  function autoscroll() {
    if (!drag || !pointer) return;
    const box = host.getBoundingClientRect();
    const delta =
      pointer.y - Math.max(box.top, Math.min(pointer.y, box.bottom));
    if (delta) {
      host.scrollTop += Math.sign(delta) * Math.min(Math.abs(delta) + 6, 80);
      draw();
      point(pointer.x, pointer.y);
    }
    frame = requestAnimationFrame(autoscroll);
  }
  host.addEventListener(
    "scroll",
    () => {
      draw();
      if (pointer) point(pointer.x, pointer.y);
    },
    { signal },
  );
  host.addEventListener(
    "pointerleave",
    () => {
      if (!drag) pointer = undefined;
    },
    { signal },
  );
  host.addEventListener(
    "pointerdown",
    (e) => {
      if (e.button !== 0) return;
      const p = at(e.clientX, e.clientY);
      if (!p) return;
      e.preventDefault();
      focus();
      host.setPointerCapture(e.pointerId);
      active = p.row;
      side = p.side;
      column = p.column;
      pointer = { x: e.clientX, y: e.clientY };
      if (e.detail >= 2) {
        selection =
          e.detail === 2
            ? word(p, rows.data.get(active)?.[side]?.text ?? "")
            : { anchor: p, focus: p, whole: true };
      } else {
        drag = e.shiftKey && selection ? selection.anchor : p;
        selection = e.shiftKey
          ? { anchor: drag, focus: p, whole: false }
          : undefined;
        autoscroll();
      }
      shade(rows, lines, selection);
      announce();
    },
    { signal },
  );
  host.addEventListener(
    "dblclick",
    (e) => {
      const p = at(e.clientX, e.clientY);
      if (p) {
        selection = word(p, rows.data.get(p.row)?.[p.side]?.text ?? "");
        shade(rows, lines, selection);
      }
    },
    { signal },
  );
  host.addEventListener(
    "pointermove",
    (e) => {
      pointer = { x: e.clientX, y: e.clientY };
      point(e.clientX, e.clientY);
    },
    { signal },
  );
  host.addEventListener(
    "lostpointercapture",
    () => {
      drag = undefined;
      cancelAnimationFrame(frame);
    },
    { signal },
  );
  host.addEventListener(
    "keydown",
    (e) => {
      if (e.isComposing || e.altKey) return;
      const modifier = e.ctrlKey || e.metaKey;
      const pageSize = Math.max(
        1,
        Math.floor(host.clientHeight / heights.line) - 1,
      );
      const moves: Record<string, number> = {
        ArrowUp: active - 1,
        ArrowDown: active + 1,
        Home: 0,
        End: total - 1,
        PageDown: active + pageSize,
        PageUp: active - pageSize,
      };
      if (Object.hasOwn(moves, e.key)) jump(moves[e.key], side, e.shiftKey);
      else if (modifier && e.key.toLowerCase() === "a") {
        selectLines({ row: 0, side, column: 1 }, total - 1);
        shade(rows, lines, selection);
      } else if (modifier && e.key.toLowerCase() === "c" && selection)
        copy(rows, selection, options.fail);
      else if (e.key === "Escape") {
        selection = undefined;
        shade(rows, lines);
      } else if (split && (e.key === "ArrowLeft" || e.key === "ArrowRight"))
        jump(active, e.key === "ArrowRight" ? "head" : "base");
      else return;
      e.preventDefault();
    },
    { signal },
  );
  host.addEventListener(
    "copy",
    (e) => {
      if (selection) {
        e.preventDefault();
        copy(rows, selection, options.fail);
      }
    },
    { signal },
  );
  function size() {
    block.style.height = `${heights.top(total)}px`;
    rail.draw();
  }
  size();
  host.scrollTop = heights.top(active) + (options.position?.offset ?? 0);
  host.scrollLeft = options.position?.left ?? 0;
  draw();
  let width = host.clientWidth;
  const observer = new ResizeObserver(() => {
    const line = parseFloat(getComputedStyle(host).lineHeight);
    if (width !== host.clientWidth || line !== heights.line) {
      width = host.clientWidth;
      const index = heights.row(host.scrollTop);
      heights = new Heights(total, line, wrap);
      block.replaceChildren();
      lines.clear();
      size();
      host.scrollTop = heights.top(index);
    }
    rail.draw();
    draw();
  });
  observer.observe(host);
  return {
    rows,
    jump,
    focus,
    target,
    position,
    change,
    destroy() {
      controller.abort();
      observer.disconnect();
      cancelAnimationFrame(frame);
      CSS.highlights.delete("selection");
      host.removeAttribute("aria-activedescendant");
      host.replaceChildren();
      marks.onclick = null;
      marks.replaceChildren();
    },
  };
}
