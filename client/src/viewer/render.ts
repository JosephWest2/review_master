import type { Interval, Side } from "../api";
import type { Position } from "../navigation";
import { findLayer } from "./find";
import { rowHit } from "./geometry";
import { hover } from "./hover";
import { markerLayer } from "./markers";
import { element, Heights, paintRow, strip } from "./paint";
import { type Page, Rows } from "./rows";
import { copy, layerName, shade, sourceRange, word } from "./selection";

import {
  type Point,
  type Selection,
  selectionBounds,
  selectionContext,
  type Viewer,
} from "./target";

// The pointer stays in the same physical spot when the page zoom changes.
// Read its current CSS coordinates even if there was no new pointer event.
function pointerAt(e: PointerEvent) {
  const x = e.clientX * devicePixelRatio;
  const y = e.clientY * devicePixelRatio;
  return {
    get x() {
      return x / devicePixelRatio;
    },
    get y() {
      return y / devicePixelRatio;
    },
  };
}

// A sidebar click can replace the viewer without another mouse event.
// Only the physical position outlives a renderer, never its code target.
let mouse: ReturnType<typeof pointerAt> | undefined;
function trackMouse(e: PointerEvent) {
  if (e.pointerType === "mouse") mouse = pointerAt(e);
}
document.addEventListener("pointermove", trackMouse, true);
document.addEventListener("pointerdown", trackMouse, true);
document.addEventListener("pointerleave", () => {
  mouse = undefined;
});

interface Options {
  openingScale: number;
  wrap: boolean;
  start: number;
  itemJump?: boolean;
  position?: Position;
  active?: number;
  column?: number;
  lastColumn?: number;
  snippet?: { side: Side; last: number };
  checkedSide?: Side;
  follow?: () => void;
  moved?: () => void;
  beginJump?: () => () => void;
  fail: (e: unknown) => void;
  report?: (line: number, side: Side) => void;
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
  const hits = new Map<number, ReturnType<typeof rowHit>>();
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
  const restored =
    options.active !== undefined ? options.position?.active : undefined;
  let active = options.active ?? options.start,
    side: Side =
      restored?.side ??
      options.position?.side ??
      options.checkedSide ??
      options.snippet?.side ??
      (page.after ? "head" : "base"),
    column = restored?.column ?? options.column ?? 1;
  let selection: Selection | undefined, drag: Point | undefined;
  let pointer: ReturnType<typeof pointerAt> | undefined;
  let fontDialog: HTMLDialogElement | undefined;
  let scale = options.openingScale;
  let fetching: Promise<void> | undefined,
    frame = 0;
  let previousTop: number | undefined;
  let openingScroll: number | undefined;
  let travel = 0,
    lastMove = 0;
  // An opening row supplies a keyboard starting point. Only an explicit
  // destination has priority when a zoom uncovers the mouse over code.
  let pinned: "opening" | "jump" | "marker" | "change" | false =
    restored?.marker
      ? "marker"
      : rows.input.source_side ||
          options.itemJump ||
          (options.position && !options.position.passive) ||
          options.checkedSide
        ? "jump"
        : "opening";
  let blank = false;
  let nameTarget = false;
  let afterJump: (() => void) | undefined;
  let origin: typeof pointer;
  let dismissed = false;
  let hintScroller = host;
  let hintTop = 0,
    hintLeft = 0;
  const hint = hover(rows, lines);
  let previous: Point | undefined;
  function stripJump(row: number, side?: Side) {
    jump(row, side, 1, side ? "marker" : undefined);
  }
  const rail = strip(marks, host, page, stripJump, signal);
  const find = findLayer(marks, rows, lines);
  const markers = markerLayer(
    marks,
    rows,
    lines,
    split,
    stripJump,
    options.fail,
    signal,
  );
  // The result supplies its full span. The file's links can arrive after
  // the first paint, so place the panel using the text already on screen.
  let destination = {
    row: active,
    side,
    column,
    lastColumn: options.position ? restored?.lastColumn : options.lastColumn,
    whole: false,
  };
  function destinationBounds(columns?: Interval) {
    const line = lines.get(active);
    const cell = rows.data.get(active)?.[side];
    if (!line || !cell) return;
    const bounds = (first: number, end?: number) => {
      const ink = sourceRange(
        line,
        side,
        cell.text,
        first,
        end,
      )?.getBoundingClientRect();
      // A match, name or entire line can fill the viewport. Keep its
      // beginning visible and leave room to use the list.
      if (!ink || ink.height <= host.clientHeight / 2) return ink;
      return sourceRange(
        line,
        side,
        cell.text,
        first,
        first + 1,
      )?.getBoundingClientRect();
    };
    // A selected name wins even if the pointer has moved to a different
    // visual line of this row. Use the same choice as the lookup.
    const point = selection && target();
    let span = columns ?? (point && rows.links.name(point).selected);
    if (
      !span &&
      pinned &&
      destination?.side === side &&
      destination.row === active &&
      destination.column === column
    ) {
      if (destination.whole) {
        // Go to Line has no name or match. Measure the addressed side's
        // text, skipping indentation that can wrap onto lines of its own.
        const first = cell.text.search(/\S/) + 1;
        return first ? bounds(first) : undefined;
      } else if (destination.lastColumn !== undefined)
        span = [column, destination.lastColumn];
    }
    // Unresolved names still have a span. Before links arrive, measure
    // the word under the pointer or keyboard cursor directly.
    span ??= rows.links.at(side, cell.line, column)?.columns;
    if (!span) {
      const { anchor, focus } = word({ row: active, side, column }, cell.text);
      span = [anchor.column, focus.column - 1];
    }
    return bounds(span[0], span[1] + 1);
  }
  function rect(row: number, columns?: Interval) {
    // A followed name can be several visual lines into a wrapped row.
    if (row === active && wrap) {
      const ink = destinationBounds(columns);
      if (ink?.height) return ink;
    }
    const box = host.getBoundingClientRect();
    const top = box.top + heights.top(row) - host.scrollTop;
    const y =
      wrap && pointer && !pinned && row === active
        ? pointer.y
        : Math.max(box.top, top);
    return new DOMRect(pointer?.x ?? box.left + 80, y, 0, heights.line);
  }
  function visible(row: number) {
    return (
      heights.top(row + 1) > host.scrollTop &&
      heights.top(row) < host.scrollTop + host.clientHeight
    );
  }
  function focus() {
    host.focus({ preventScroll: true });
  }
  function position(): Position | undefined {
    // Peek shows a single saved side. Each row maps directly to a line,
    // even if the page requested by End is still in flight during reflow.
    const source = rows.input.source_side;
    if (source && total) {
      const row = heights.row(host.scrollTop);
      return {
        side: source,
        line: row + 1,
        offset: host.scrollTop - heights.top(row),
        left: host.scrollLeft,
        active: visible(active)
          ? {
              side: source,
              line: active + 1,
              column,
              offset: host.scrollTop - heights.top(active),
            }
          : undefined,
      };
    }
    const current = visible(active) ? rows.data.get(active) : undefined;
    const selected = current?.[side];
    const top = host.scrollTop;
    const bottom = top + host.clientHeight;
    // A page above the visible rows may still be in flight.
    let row = heights.row(top);
    while (row < total && heights.top(row) < bottom && !rows.data.has(row))
      row++;
    if (row >= total || heights.top(row) >= bottom) return;
    const data = rows.data.get(row);
    const cell = data?.head ?? data?.base;
    // A deletion may disappear with the base. Keep the first visible head
    // line at its measured offset, even when nothing is targeted.
    let headAnchor = data?.head_anchor;
    let headOffset: number | undefined;
    if (headAnchor !== undefined) {
      for (let i = row + 1; i < total && heights.top(i) < bottom; i++) {
        const head = rows.data.get(i)?.head;
        if (head) {
          headAnchor = head.line;
          headOffset = top - heights.top(i);
          break;
        }
      }
    }
    if (cell)
      return {
        line: cell.line,
        side: data?.head ? ("head" as const) : ("base" as const),
        // Carry the viewport through layout changes without turning a
        // default row or a hover into a deliberate keyboard destination.
        passive: followsMouse(),
        baseId: page.before?.id,
        headAnchor,
        headOffset,
        offset: top - heights.top(row),
        left: host.scrollLeft,
        active: selected
          ? {
              side,
              line: selected.line,
              column,
              offset: top - heights.top(active),
              headLine: current?.head?.line,
              marker: pinned === "marker",
            }
          : undefined,
      };
  }
  function context(refresh: () => void) {
    const visibleLines: Partial<Record<Side, [number, number]>> = {};
    const bottom = heights.row(host.scrollTop + host.clientHeight - 1);
    let incomplete = false;
    for (let i = heights.row(host.scrollTop); i <= bottom; i++) {
      if (!lines.has(i)) incomplete = true;
      const row = rows.data.get(i);
      for (const which of ["head", "base"] as const) {
        const line = row?.[which]?.line;
        if (line)
          visibleLines[which] = [visibleLines[which]?.[0] ?? line, line];
      }
    }
    const t = visible(active) ? target() : undefined;
    // A keyboard extension can have scrolled to an unloaded endpoint.
    // Let the viewport request supply it and paint the new target first.
    const loading = fetching && visible(active) && !lines.has(active);
    const range = selection
      ? loading && selection.focus.row === active
        ? fetching
        : selectionContext(rows, page, selection)
      : null;
    // The viewport can be incomplete even without a selection. load()
    // draws first, then we schedule a fresh sample of the live viewer.
    function refreshAfter(pending: Promise<unknown>) {
      pending
        .then(() => {
          if (!signal.aborted) refresh();
        })
        .catch(() => {}); // A later report can retry a missing page.
    }
    if (incomplete && fetching && range !== fetching) refreshAfter(fetching);
    if (range instanceof Promise) refreshAfter(range);
    return {
      visible: visibleLines,
      target: t
        ? {
            path: t.path,
            side: t.side,
            line: t.cell.line,
            column: t.column,
            text: t.cell.text,
          }
        : null,
      selection: range instanceof Promise ? null : range,
    };
  }
  function selectionAt(row: number) {
    if (!selection || selection.pendingSide) return;
    const { first, last, end } = selectionBounds(selection);
    if (
      row >= first.row &&
      row <= end &&
      (selection.whole ||
        first.row !== last.row ||
        first.column !== last.column)
    )
      return selection;
  }
  function selected() {
    if ((pinned || pointer) && lines.has(active) && visible(active)) {
      const current = selectionAt(active);
      if (current?.anchor.side === side) return current;
    }
  }
  function target() {
    // A row can be cached before the new page has actually been drawn.
    // Don't act on it until the active side has been chosen and painted.
    if (selection?.pendingSide || !lines.has(active) || (!pinned && blank))
      return;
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
  function markName() {
    if (
      !previous ||
      previous.row !== active ||
      previous.side !== side ||
      previous.column !== column
    ) {
      previous = { row: active, side, column };
      options.moved?.();
    }
    hint.show(
      !drag && (pinned || pointer) && visible(active) ? target() : undefined,
      !dismissed && (!pinned || nameTarget) && !selected(),
    );
  }
  function inferSide() {
    if (pinned === "change") return true;
    // A marker or jump can pin the base copy of a shared line. Keep
    // that choice when selecting text and when the row is repainted.
    return !split && (!pinned || !rows.data.get(active)?.[side]);
  }
  function announce() {
    const data = rows.data.get(active);
    // A shared line can represent either side. Apply the same rule on
    // pointer moves, Shift-clicks and the last update of a drag.
    if (data && !split && !pinned && selection) {
      const selectedSide = selectionAt(active)?.anchor.side;
      side =
        selectedSide && data[selectedSide]
          ? selectedSide
          : data.head
            ? "head"
            : "base";
    }
    // A change jump has no explicit side and may land on a pure deletion.
    // Wait for its row, preserving explicit split choices and Shift anchors.
    if (data && !selection && inferSide()) {
      side = data.head ? "head" : "base";
      if (pinned === "change") {
        pinned = "jump";
        if (destination) destination.side = side;
      }
    }
    const node = lines.get(active);
    const spoken = data?.[side] ? side : data?.head ? "head" : "base";
    const cell = data?.[spoken];
    if (node && cell) {
      if (!node.classList.contains("active")) {
        const old = host.querySelector<HTMLElement>(".active");
        if (old) {
          old.classList.remove("active");
          old.ariaSelected = "false";
        }
        node.classList.add("active");
        node.ariaSelected = "true";
        host.setAttribute("aria-activedescendant", node.id);
      }
      if (node.dataset.active !== side) node.dataset.active = side;
      options.report?.(cell.line, spoken);
      // A distant row can take a second draw to arrive. Only the jump
      // that still owns the active row should reposition an open list.
      if (afterJump && pinned && !selection?.pendingSide) {
        const landed = afterJump;
        afterJump = undefined;
        landed();
      }
    } else host.removeAttribute("aria-activedescendant");
    markName();
  }
  function load(first: number, end: number) {
    fetching = rows.ensure(first, end);
    fetching.then(
      () => {
        fetching = undefined;
        if (!signal.aborted) draw();
      },
      (e) => {
        fetching = undefined;
        if (!signal.aborted) options.fail(e);
      },
    );
  }
  function readAhead(edge: number, step: 1 | -1, lead: number) {
    // A jump can leave holes between cached pages. Find the nearest one.
    for (let distance = 0; distance < lead; distance++) {
      const row = edge + step * distance;
      if (row < 0 || row >= total) return;
      if (rows.data.has(row)) continue;
      // The API always reads forward. When moving up, end the page at
      // the gap and stop backing up if we hit another cached page.
      let start = row;
      if (step < 0) {
        const limit = Math.max(0, row + 1 - Rows.pageSize);
        while (start > limit && !rows.data.has(start - 1)) start--;
      }
      // Request just one page even if the byte limit cuts it short.
      load(start, start + 1);
      return;
    }
  }
  let height = host.clientHeight;
  function draw(readingRow?: number, pinnedOffset = 0) {
    // A zoom can redraw the source before the sidebar takes its new
    // position. Keep the last target until we can hit-test that layout.
    if (scale !== devicePixelRatio && !drag) pointer = undefined;
    const viewport = host.clientHeight;
    if (height !== viewport) {
      hint.clear();
      // Zoom can shrink the pane before the resize observer runs. Keep
      // an explicit destination visible without fighting ordinary scrolling.
      if (viewport && viewport < height && pinned && !followsMouse()) {
        const bottom = heights.top(active) + heights.line;
        if (bottom > host.scrollTop + viewport)
          host.scrollTop = Math.ceil(bottom - viewport);
      }
      if (viewport) height = viewport;
    }
    const atEnd = rail.atEnd();
    const y = host.scrollTop;
    if (y !== openingScroll || !pinned) openingScroll = undefined;
    const top = heights.row(y);
    const bottom = heights.row(y + host.clientHeight);
    const movement = top - (previousTop ?? top);
    const scrolling = movement && Math.abs(movement) <= bottom - top;
    // Count travel even during a fetch. A redraw without movement neither
    // extends the run nor triggers the longer lookahead.
    if (movement) {
      const now = performance.now();
      if (now - lastMove > 100 || travel * movement < 0) travel = 0;
      travel = scrolling ? travel + movement : 0;
      lastMove = now;
    }
    const first = Math.max(0, top - 10),
      end = Math.min(total, bottom + 12);
    // A font change can rewrap rows already mounted without changing
    // the scroll container's size or the set of visible row indices.
    let dirty = readingRow !== undefined;
    for (const [i, node] of lines) {
      if (i < first || i >= end) {
        node.remove();
        lines.delete(i);
        hits.delete(i);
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
        node = paintRow(row, i, page, split, `${layerName(rows, "row")}-${i}`);
        block.insertBefore(node, next);
        lines.set(i, node);
        hits.set(i, rowHit(node, row, i, split, wrap, heights.line));
        markers.decorate(node, i);
        dirty = true;
      }
      next = node;
    }
    if (wrap && dirty) {
      const anchor =
        // There is no visible row when zoom temporarily hides all code.
        // Keep the keyboard destination as the anchor until the pane returns.
        readingRow ??
        (pinned && (!viewport || visible(active))
          ? active
          : pointer
            ? heights.row(y + pointer.y - host.getBoundingClientRect().top)
            : top);
      const before = heights.top(anchor);
      for (const [i, node] of lines) heights.measure(i, node.offsetHeight);
      block.style.height = `${heights.top(total)}px`;
      // The opening page can start at the snippet. Its estimated context
      // may clamp at a file edge until the missing rows have wrapped.
      if (openingScroll !== undefined) {
        host.scrollTop = openingTop();
        openingScroll = missing < 0 ? undefined : host.scrollTop;
      } else {
        const start = heights.top(anchor);
        host.scrollTop =
          pinnedOffset && anchor === active
            ? start +
              Math.min(
                pinnedOffset,
                Math.max(0, heights.top(anchor + 1) - start - heights.line),
              )
            : y + start - before;
      }
      // Follow the same anchor unless the reader has already scrolled away.
      if (hintTop === y) hintTop = host.scrollTop;
      // Remeasuring wrapped rows can change the top row without scrolling.
      previousTop = heights.row(host.scrollTop);
    } else previousTop = top;
    if (dirty) {
      for (const [i, node] of lines) node.style.top = `${heights.top(i)}px`;
      if (atEnd) host.scrollTop = host.scrollHeight;
      if (selection) shade(rows, lines, selection);
      find.paint();
      hint.layoutChanged();
    }
    rail.move();
    if (pinned && viewport && !visible(active)) pinned = false;
    if (!pinned) afterJump = undefined;
    if (pointer && !pinned && !fontDialog) point(pointer.x, pointer.y);
    else announce();
    if (fetching || signal.aborted) return;
    if (rows.input.source_side) rows.trim([first, end]);
    if (missing >= 0) {
      load(Math.max(0, missing - (missing < top ? 128 : 0)), end);
    } else if (scrolling) {
      const lead =
        Rows.pageSize * (Math.abs(travel) > 2 * (bottom - top) ? 2 : 1);
      if (movement > 0) readAhead(end, 1, lead);
      else readAhead(first - 1, -1, lead);
    } else if (end < total && !rows.data.has(Math.min(total - 1, end + 192))) {
      load(end, Math.min(total, end + 193));
    }
  }
  function at(x: number, y: number, force?: Side, boundary = false) {
    const box = host.getBoundingClientRect();
    const row = heights.row(
      host.scrollTop +
        Math.max(0, Math.min(host.clientHeight - 1, y - box.top)),
    );
    const data = rows.data.get(row);
    if (
      !data ||
      (!boundary && y - box.top + host.scrollTop >= heights.top(total))
    )
      return;
    // In unified view the only visible cell can be on the other side.
    // It still gives the selection a display boundary. The anchor chooses
    // the source and selectedRange skips cells missing from that source.
    const side =
      force && (split || data[force])
        ? force
        : (split ? x - box.left >= host.clientWidth / 2 : data.head)
          ? "head"
          : "base";
    return hits.get(row)?.(x, y, side, boundary);
  }
  function point(x: number, y: number, moved = false) {
    if (nameTarget) {
      nameTarget = false;
      shade(rows, lines, selection);
    }
    const p = at(x, y, drag?.side, !!drag);
    if (moved) allowHint(p);
    blank = !p;
    if (!p) {
      if (!drag) {
        active = heights.row(
          host.scrollTop + y - host.getBoundingClientRect().top,
        );
        side =
          split && x - host.getBoundingClientRect().left < host.clientWidth / 2
            ? "base"
            : "head";
        column = 1;
        host.querySelector(".active")?.classList.remove("active");
        host.removeAttribute("aria-activedescendant");
        markName();
      }
      return;
    }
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
    openingScroll = undefined;
    // Shift extends from the anchor. Select all starts at row zero but
    // takes its side from the active row, just like a settled jump.
    let pendingSide = selection?.pendingSide;
    if (!selection && inferSide()) {
      const row = active;
      const data = rows.data.get(row);
      if (data) {
        anchor.side = data.head ? "head" : "base";
        side = anchor.side;
      } else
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
  function jump(
    row: number,
    which?: Side,
    col = 1,
    mode?: "marker" | "extend" | "line",
    lastColumn?: number,
  ) {
    openingScroll = undefined;
    afterJump = options.beginJump?.();
    origin = pointer;
    const to = Math.max(0, Math.min(total - 1, row));
    if (mode === "extend") {
      const anchor = selection?.anchor ?? { row: active, column: 1, side };
      selectLines(anchor, to);
    } else selection = undefined;
    active = to;
    // Shift takes its anchor from the previous target. Ordinary movement
    // carries a side as a hint, whereas a marker identifies an exact cell.
    pinned = mode === "marker" ? "marker" : which ? "jump" : "change";
    side = selection?.anchor.side ?? which ?? "head";
    column = col;
    destination = {
      row: active,
      side,
      column,
      lastColumn,
      whole: mode === "line" || mode === "extend",
    };
    nameTarget = false;
    const start = heights.top(active);
    if (
      start < host.scrollTop ||
      start + heights.line > host.scrollTop + host.clientHeight
    )
      host.scrollTop = Math.max(0, start - host.clientHeight * 0.25);
    focus();
    draw();
    if (mode === "line" || (which && !mode)) revealDestination();
    shade(rows, lines, selection);
  }
  function revealDestination() {
    if (!wrap && !rows.input.source_side) return;
    const ink = destinationBounds();
    if (!ink) return;
    const box = host.getBoundingClientRect();
    // A declaration can start far to the right of a narrow Peek.
    if (
      !wrap &&
      (ink.left < box.left || ink.right > box.left + host.clientWidth)
    ) {
      host.scrollLeft +=
        ink.left - box.left - Math.max(0, (host.clientWidth - ink.width) / 2);
    }
    // The logical row can start in view but wrap past the bottom.
    if (ink.top < box.top || ink.bottom > box.top + host.clientHeight) {
      const margin = Math.min(
        host.clientHeight / 4,
        Math.max(0, (host.clientHeight - ink.height) / 2),
      );
      host.scrollTop += ink.top - box.top - margin;
      draw();
    }
  }
  function change(direction: number) {
    const places = page.marks?.changes.map((r) => r[0]);
    if (!places?.length) return;
    if (direction < 0) places.reverse();
    jump(
      places.find((n) => (n - active) * direction > 0) ?? places[0],
      undefined,
      1,
      "line",
    );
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
  function allowHint(at: Point | undefined) {
    dismissed = false;
    // Track the hit cell, even while the viewer captures pointer events.
    // Each unwrapped split line scrolls horizontally on its own.
    hintScroller = host;
    if (split && !wrap && at) {
      const source = lines
        .get(at.row)
        ?.querySelector<HTMLElement>(`[data-side=${at.side}] .source`);
      if (source) hintScroller = source;
    }
    // The pointer can follow the same name before the scroll event arrives.
    // Even a small scroll can reveal a longer line without mounting new rows.
    const top = host.scrollTop;
    const left = hintScroller.scrollLeft;
    if (top !== hintTop || left !== hintLeft) hint.layoutChanged();
    hintTop = top;
    hintLeft = left;
  }
  function dismiss(keepMark = false) {
    dismissed = true;
    if (keepMark) hint.hide();
    else hint.clear();
  }
  // A redraw or a late link must not reopen a dismissed card.
  document.addEventListener(
    "keydown",
    () => {
      dismissed = true;
      hint.hide();
      // A command can arrive before the first frame at the new zoom or
      // before the browser dispatches a dismissed dialog’s close event.
      refreshPointer();
      refreshFontTarget();
    },
    { capture: true, signal },
  );
  host.addEventListener(
    "scroll",
    (event) => {
      // An event can arrive after the pointer has already moved to the
      // new position or to a different line with its own scroll offset.
      if (host.scrollTop !== hintTop || hintScroller.scrollLeft !== hintLeft)
        dismiss();
      // The host redraw handles its own scroll. Horizontal scrolling in a
      // split cell also changes which name is under a stationary pointer.
      if (event.target !== host && pointer && !pinned)
        point(pointer.x, pointer.y);
    },
    { capture: true, signal },
  );
  host.addEventListener(
    "scroll",
    () => {
      markers.hide();
      if (opening) {
        // A resize can fire scroll first. Let the observer reflow the
        // marked row before deciding whether the name is still in view.
        if (width !== host.clientWidth || height !== host.clientHeight) return;
        if (opening.top !== host.scrollTop || opening.left !== host.scrollLeft)
          opening = undefined;
      }
      draw();
    },
    { signal },
  );
  // A stationary pointer may leave when the panel moves underneath it.
  // A real trip outside the code should also count as movement when the
  // pointer returns to exactly the same word.
  const nearOrigin = (e: PointerEvent) =>
    origin && Math.hypot(e.clientX - origin.x, e.clientY - origin.y) <= 4;
  function followsMouse() {
    return !pinned || (pinned === "opening" && !selection && !nameTarget);
  }
  function refreshPointer() {
    if (signal.aborted || scale === devicePixelRatio) return;
    scale = devicePixelRatio;
    if (drag) return;
    pointer = undefined;
    // Keep a validated pointer even when a keyboard jump has priority.
    // Scrolling the jump out of view should resume tracking the mouse.
    // A covered position stays inactive when a panel later closes.
    if (!mouse || !host.contains(document.elementFromPoint(mouse.x, mouse.y)))
      return;
    pointer = mouse;
    if (followsMouse()) {
      pinned = false;
      point(pointer.x, pointer.y);
    }
  }
  host.addEventListener(
    "pointerleave",
    (e) => {
      if (!drag && !document.querySelector("dialog[open]")) {
        if (!nearOrigin(e)) origin = undefined;
        pointer = undefined;
        // A floating panel can move under a stationary pointer during F8.
        // The keyboard destination is still the active name.
        dismiss(!!pinned);
        options.moved?.();
      }
    },
    { signal },
  );
  host.addEventListener(
    "pointerdown",
    (e) => {
      if (e.button !== 0 || (e.ctrlKey && navigator.platform.startsWith("Mac")))
        return;
      if (e.metaKey || e.ctrlKey) {
        pinned = false;
        e.preventDefault();
        pointer = pointerAt(e);
        point(e.clientX, e.clientY);
        if (at(e.clientX, e.clientY)) options.follow?.();
        return;
      }
      if (e.shiftKey && selection?.pendingSide) return;
      const anchor = e.shiftKey && e.detail < 2 ? selection?.anchor : undefined;
      const p = at(e.clientX, e.clientY, anchor?.side, true);
      if (!p) return;
      pinned = false;
      blank = false;
      e.preventDefault();
      focus();
      host.setPointerCapture(e.pointerId);
      active = p.row;
      side = p.side;
      column = p.column;
      pointer = pointerAt(e);
      if (e.detail >= 2) {
        selection =
          e.detail === 2
            ? word(p, rows.data.get(active)?.[side]?.text ?? "")
            : { anchor: p, focus: p, whole: true };
      } else {
        drag = anchor ?? p;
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
        markName();
      }
    },
    { signal },
  );
  host.addEventListener(
    "pointermove",
    (e) => {
      pointer = e.pointerType === "mouse" && mouse ? mouse : pointerAt(e);
      if (pinned && nearOrigin(e)) return;
      pinned = false;
      point(e.clientX, e.clientY, true);
    },
    { signal },
  );
  host.addEventListener(
    "lostpointercapture",
    () => {
      drag = undefined;
      cancelAnimationFrame(frame);
      if (pointer) point(pointer.x, pointer.y);
    },
    { signal },
  );
  // Moving by row keeps the pane in split view. In unified view the new
  // row chooses its side, even after a marker pinned a particular copy.
  function moveToRow(row: number) {
    jump(row, split ? side : undefined, 1, "line");
  }
  function moveLine(direction: number, extend: boolean) {
    if (!pinned && !extend) {
      host.scrollBy(0, direction * heights.line);
      return;
    }
    let row = active + direction;
    if (extend) {
      const which = selection?.anchor.side ?? side;
      while (
        row >= 0 &&
        row < total &&
        rows.data.has(row) &&
        !rows.data.get(row)?.[which]
      )
        row += direction;
      if (row < 0 || row >= total) return;
      jump(row, which, 1, "extend");
    } else moveToRow(row);
  }
  function moveName(direction: number) {
    if (!pinned) {
      host.scrollBy(direction * 40, 0);
      return;
    }
    const cell = rows.data.get(active)?.[side];
    const toward = direction > 0 ? "head" : "base";
    if (split && (!cell || (side !== toward && column === 1))) {
      jump(active, toward);
      return;
    }
    if (!cell) return;
    const names = rows.links.names(side, cell.line);
    const cols = names.map((link) => link.columns[0]);
    let unit = 0,
      scalar = 1;
    // Retain ordinary word movement before the index is ready and on
    // lines without parsed names.
    if (!cols.length)
      for (const m of cell.text.matchAll(
        /[\p{ID_Start}_$][\p{ID_Continue}$]*/gu,
      )) {
        scalar += Array.from(cell.text.slice(unit, m.index)).length;
        unit = m.index;
        cols.push(scalar);
      }
    if (direction < 0) cols.reverse();
    const found = cols.find((n) => (n - column) * direction > 0);
    if (found !== undefined) {
      openingScroll = undefined;
      afterJump = options.beginJump?.();
      column = found;
      const start = { row: active, side, column };
      destination = { ...start, lastColumn: undefined, whole: false };
      allowHint(start);
      nameTarget = true;
      selection = undefined;
      announce();
      const link = rows.links.at(side, cell.line, column);
      shade(rows, lines, {
        anchor: start,
        focus: link
          ? { ...start, column: link.columns[1] + 1 }
          : word(start, cell.text).focus,
        whole: false,
      });
    } else if (split) jump(active, direction > 0 ? "head" : "base");
  }
  function commands() {
    const pageSize = () =>
      Math.max(1, Math.floor(host.clientHeight / heights.line) - 1);
    function pageBy(direction: number) {
      const rows = direction * pageSize();
      // A drag can leave the active row far behind the visible page.
      if (!visible(active)) host.scrollBy(0, rows * heights.line);
      else moveToRow(active + rows);
    }
    return [
      { name: "Move up", key: "ArrowUp", run: () => moveLine(-1, false) },
      { name: "Move down", key: "ArrowDown", run: () => moveLine(1, false) },
      {
        name: "Previous name or scroll left",
        key: "ArrowLeft",
        run: () => moveName(-1),
      },
      {
        name: "Next name or scroll right",
        key: "ArrowRight",
        run: () => moveName(1),
      },
      {
        name: "Select line above",
        key: "Shift-ArrowUp",
        run: () => moveLine(-1, true),
      },
      {
        name: "Select line below",
        key: "Shift-ArrowDown",
        run: () => moveLine(1, true),
      },
      {
        name: "Select to start",
        key: "Shift-Home",
        run: () => jump(0, side, 1, "extend"),
      },
      {
        name: "Select to end",
        key: "Shift-End",
        run: () => jump(total - 1, side, 1, "extend"),
      },
      {
        name: "Select page above",
        key: "Shift-PageUp",
        run: () => jump(active - pageSize(), side, 1, "extend"),
      },
      {
        name: "Select page below",
        key: "Shift-PageDown",
        run: () => jump(active + pageSize(), side, 1, "extend"),
      },
      { name: "First line", key: "Home", run: () => moveToRow(0) },
      { name: "Last line", key: "End", run: () => moveToRow(total - 1) },
      {
        name: "Page up",
        key: "PageUp",
        run: () => pageBy(-1),
      },
      {
        name: "Page down",
        key: "PageDown",
        run: () => pageBy(1),
      },
      {
        name: "Select all source",
        key: "Ctrl-a",
        run: () => {
          selectLines({ row: 0, side, column: 1 }, total - 1);
          shade(rows, lines, selection);
        },
      },
      {
        name: "Copy selection",
        key: "Ctrl-c",
        enabled: !!selection,
        run: () => {
          if (selection) copy(rows, selection, options.fail);
        },
      },
      {
        name: "Clear selection",
        key: "Escape",
        enabled: !!selection,
        run: () => {
          selection = undefined;
          if (pinned && !split) pinned = "change";
          announce();
          shade(rows, lines);
        },
      },
      ...(split
        ? ["head", "base"].map((which) => ({
            name: `Target ${which} side`,
            run: () => jump(active, which as Side),
          }))
        : []),
    ];
  }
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
  function keepPeekTargetVisible() {
    const bottom = heights.top(active) + heights.line;
    if (bottom > host.scrollTop + host.clientHeight)
      host.scrollTop = bottom - host.clientHeight;
  }
  size();
  // A different base can insert or remove an entire hunk above the
  // visible target, even when both views show a comparison.
  function openingTop() {
    if (restored) return heights.top(active) + restored.offset;
    const start = heights.top(options.start);
    if (!options.snippet) return start + (options.position?.offset ?? 0);
    // Leave context above short ranges without hiding the start of tall
    // ones. The scroller clamps at either file edge.
    const span = heights.top(options.snippet.last + 1) - start;
    return start - Math.max(0, host.clientHeight / 3 - span / 2);
  }
  host.scrollTop = openingTop();
  // A saved offset can hit the same provisional file edge as a new
  // snippet. Reapply it once the surrounding rows have been measured.
  if (
    wrap &&
    (options.snippet || (restored && options.position?.offset !== undefined))
  )
    openingScroll = host.scrollTop;
  // Find can make the pane shorter while the main source is reopening.
  if (rows.input.source_side && restored) keepPeekTargetVisible();
  draw();
  // Until rows are mounted the empty block has no horizontal overflow.
  host.scrollLeft = options.position?.left ?? 0;
  if (!wrap && options.snippet) {
    // The first draw can add a horizontal scrollbar.
    const before = host.scrollTop;
    host.scrollTop = openingTop();
    if (host.scrollTop !== before) draw();
  }
  if (
    destination.lastColumn !== undefined &&
    options.position?.offset === undefined
  )
    revealDestination();

  rows.links.watch(rows.input, page, markName, signal, options.fail);
  window.addEventListener(
    "blur",
    () => {
      dismiss();
      options.moved?.();
    },
    { signal },
  );
  document.addEventListener(
    "focusin",
    (e) => {
      if (
        e.target instanceof HTMLElement &&
        e.target.matches("input,select,textarea")
      ) {
        dismiss();
        options.moved?.();
      }
    },
    { signal },
  );
  let width = host.clientWidth;
  // Keep the opening name in view through a resize until the reader moves.
  const peekPosition = () => ({
    destination,
    top: host.scrollTop,
    left: host.scrollLeft,
  });
  let opening =
    rows.input.source_side &&
    !options.position &&
    destination.lastColumn !== undefined
      ? peekPosition()
      : undefined;
  function layout(fontChanged = false) {
    let readingRow: number | undefined;
    let pinnedOffset = 0;
    const left = host.scrollLeft;
    if (scale !== devicePixelRatio) requestAnimationFrame(refreshPointer);
    // A reader can also scroll and resize within one frame. Only follow
    // the opening if the offset stayed put or the taller pane clamped it.
    const follow =
      pinned &&
      opening?.destination === destination &&
      Math.abs(
        host.scrollTop -
          Math.min(opening.top, host.scrollHeight - host.clientHeight),
      ) < 1;
    const line = parseFloat(getComputedStyle(host).lineHeight);
    if (width !== host.clientWidth || line !== heights.line) {
      width = host.clientWidth;
      hint.layoutChanged();
      // Plain lines keep their geometry and horizontal scroll offsets when
      // the pane narrows. Reflow wrapped lines around the pinned target.
      if (wrap || line !== heights.line) {
        // Ignore the sliver of the previous row left by fractional scroll
        // rounding. Reuse the same row when measuring the new wrapped heights.
        const delta = pointer
          ? pointer.y - host.getBoundingClientRect().top
          : fontChanged
            ? heights.line / 2
            : 0;
        const index =
          follow ||
          !followsMouse() ||
          (fontChanged && pinned && visible(active))
            ? active
            : heights.row(host.scrollTop + delta);
        if (fontChanged) readingRow = index;
        const offset = host.scrollTop - heights.top(index);
        heights = new Heights(total, line, wrap);
        block.replaceChildren();
        lines.clear();
        hits.clear();
        size();
        // A partly scrolled keyboard target may be many lines tall. Until
        // draw measures it, any offset past the first line hits another row.
        if (wrap && !followsMouse() && offset > 0) pinnedOffset = offset;
        host.scrollTop = heights.top(index) + offset - pinnedOffset;
      }
    } else if (fontChanged) {
      // Keep measured heights as estimates until draw remeasures each
      // wrapped row. Resetting to one line per row would clamp scrollTop
      // before we could restore the reading position near the end.
      if (wrap) {
        const y = host.scrollTop;
        const delta = pointer
          ? pointer.y - host.getBoundingClientRect().top
          : heights.line / 2;
        readingRow =
          y > 0 && y + height >= heights.top(total) - 1
            ? total
            : pinned && visible(active)
              ? active
              : heights.row(y + delta);
      }
      // The scroll container may have the same dimensions even when
      // glyph advances change. Rebuild hit geometry without moving rows.
      for (const [i, node] of lines) {
        const row = rows.data.get(i);
        if (row) hits.set(i, rowHit(node, row, i, split, wrap, heights.line));
      }
      hint.layoutChanged();
    }
    rail.draw();
    draw(readingRow, pinnedOffset);
    if (left !== host.scrollLeft) host.scrollLeft = left;
    if (follow) {
      revealDestination();
      opening = peekPosition();
    } else opening = undefined;
  }
  const observer = new ResizeObserver(() => layout());
  observer.observe(host);
  // A modal makes the code inert. Measuring a caret now would read the
  // dialog instead of the character under the pointer. Reflow immediately,
  // then resolve the character as soon as the code is accessible again.
  function refreshFontTarget() {
    if (!fontDialog || fontDialog.open) return;
    fontDialog = undefined;
    if (
      pointer &&
      !pinned &&
      !drag &&
      host.contains(document.elementFromPoint(pointer.x, pointer.y))
    ) {
      point(pointer.x, pointer.y);
    }
  }
  document.addEventListener(
    "rvw-font",
    () => {
      if (pointer && !pinned) {
        fontDialog =
          document.querySelector<HTMLDialogElement>("dialog[open]") ??
          undefined;
        fontDialog?.addEventListener("close", refreshFontTarget, {
          once: true,
          signal,
        });
      }
      layout(true);
    },
    { signal },
  );
  document.addEventListener(
    "rvw-theme",
    () => {
      rail.draw();
      find.recolor();
    },
    { signal },
  );
  return {
    rows,
    rect,
    pin() {
      if (!visible(active) || blank) return;
      origin = pointer;
      pinned ||= "jump";
    },
    commands,
    signatureDelay: hint.setDelay,
    markers: markers.update,
    matches: find.show,
    jump: (row, side, column, lastColumn) =>
      jump(
        row,
        side,
        column,
        column === undefined ? "line" : undefined,
        lastColumn,
      ),
    focus,
    target,
    selected,
    position,
    context,
    change,
    destroy() {
      hint.clear();
      if (!rows.input.source_side) find.clear();
      controller.abort();
      observer.disconnect();
      cancelAnimationFrame(frame);
      CSS.highlights.delete(layerName(rows, "selection"));
      host.removeAttribute("aria-activedescendant");
      host.replaceChildren();
      marks.replaceChildren();
    },
  };
}
