import { createEffect, createMemo, createRoot, on } from "solid-js";
import type { Interval, Side } from "../api";
import { behaviour } from "../behaviour";
import { type Command, choice, closesCard, tip } from "../commands";
import { ownRules } from "../look";
import type { Place, Position } from "../navigation";
import { findLayer } from "./find";
import { rowHit } from "./geometry";
import { hover } from "./hover";
import { type Marker, markerLayer } from "./markers";
import {
  element,
  Heights,
  column as letter,
  lineHeight,
  mostRows,
  paintRanges,
  paintRow,
  repaint,
  strip,
  watchEnd,
} from "./paint";
import { sameRows, textAround } from "./place";
import { visibleInk } from "./popover";
import { removedMarks } from "./removed";
import {
  answered,
  colouring,
  type Kind,
  linesOf,
  type Page,
  type Row,
  Rows,
  unchanged,
} from "./rows";
import { copy, shade, sourceRange, word, wordAt } from "./selection";
import { sideways } from "./sideways";
import {
  type CommandTarget,
  firstMarked,
  type Pane,
  type Point,
  type Selection,
  type Source,
  selectionBounds,
  selectionContext,
  units,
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

// With lines.css, keeps lines where they are counted in any stylesheet.
function pin(node: HTMLElement, name: string, px: number) {
  node.style.setProperty(name, `${px}px`, "important");
}
// The one place for what a jump goes to: its middle is a third of the way down,
// so that the lines above it show, or where the setting puts it. A tall target
// starts at the top. This is the room above it. The scroller clamps at either
// edge of the file.
function roomAbove(pane: number, target: number) {
  const place = behaviour("viewer.jump_position");
  if (place === "top") return 0;
  return Math.max(0, pane / (place === "center" ? 2 : 3) - target / 2);
}
// How far down a pane the card of a note can reach, if notes open by themselves. It is
// the same for each note, and so is the place of the code that it is about. A low pane
// keeps a good part for the code.
export function underNote(pane: Element) {
  const slot = document.querySelector(".noteSlot.opens");
  if (!slot) return 0;
  const { top } = slot.getBoundingClientRect();
  const end = top + parseFloat(getComputedStyle(slot).maxHeight) + 12;
  const reach = end - pane.getBoundingClientRect().top;
  return Math.max(0, Math.min(reach, 0.6 * pane.clientHeight));
}
interface Options {
  pane: Pane;
  openingScale: number;
  wrap: boolean;
  start: number;
  itemJump?: boolean;
  position?: Position;
  active?: number;
  snippet?: { side: Side; last: number };
  range?: Place["pointed"];
  checkedSide?: Side;
  follow: () => void;
  moved: () => void;
  // A press here takes the place of what is marked in the other pane.
  pressed: () => void;
  beginJump: () => () => void;
  fail: (e: unknown) => void;
  // The end of the rows is past what the browser draws, or shows again.
  cut: (cut: boolean) => void;
  report: (line: number, side: Side, pointed: Side) => void;
  // Open these runs of lines, or fold them if all are open, at the place found
  // in the new rows. `show` never folds them.
  expand: (
    kind: Kind,
    runs: Interval[],
    place: (next: Rows) => Promise<Position | undefined>,
    show?: boolean,
  ) => void;
}
export function renderCode(
  host: HTMLElement,
  marks: HTMLElement,
  track: HTMLElement,
  rows: Rows,
  page: Page,
  options: Options,
): Viewer {
  const { total } = page;
  const split =
    page.comparison &&
    rows.input.layout === "split" &&
    page.base.lines > 0 &&
    page.head.lines > 0;
  const rowLayout = split
    ? "split"
    : page.comparison && rows.input.layout === "unified"
      ? "unified"
      : "single";
  const { wrap } = options;
  const second = options.pane === "second";
  // The page has one set of highlights and ids for both panes.
  const own = (name: string) => (second ? `second-${name}` : name);
  // Only the main pane has the bar above it.
  const findBar = () =>
    (!second &&
      document.querySelector<HTMLElement>(".findBar")?.offsetHeight) ||
    0;
  let { range } = options;
  let listed = page.marks;
  const controller = new AbortController();
  const { signal } = controller;
  const lines = new Map<number, HTMLElement>();
  const hits = new Map<number, ReturnType<typeof rowHit>>();
  const block = element("div", "block");
  // Lists open at a name share the scroller and outlive a file or layout.
  host.prepend(block);
  host.classList.toggle("wrap", wrap);
  host.classList.toggle("split", split);
  host.parentElement?.style.setProperty(
    "--digits",
    String(
      Math.max(3, String(Math.max(page.base.lines, page.head.lines)).length),
    ),
  );
  host.parentElement?.style.setProperty(
    "--sign",
    String(page.marks?.sign ?? 0),
  );
  host.ariaLabel = page.path;
  let heights = new Heights(total, lineHeight(host), wrap);
  let counted = !wrap && !ownRules() && letter(host).fixed;
  const restored =
    options.active !== undefined ? options.position?.active : undefined;
  let active = options.active ?? options.start,
    side: Side =
      restored?.side ??
      options.position?.side ??
      options.checkedSide ??
      options.snippet?.side ??
      (page.after ? "head" : "base"),
    column = restored?.column ?? 1;
  let selection: Selection | undefined, drag: Point | undefined;
  let pointer: ReturnType<typeof pointerAt> | undefined;
  let fontDialog: HTMLDialogElement | undefined;
  // The scale the pointer was last checked at, unset while a check is due.
  let scale: number | undefined = options.openingScale;
  let fetching: Promise<boolean> | undefined,
    frame = 0;
  let previousTop: number | undefined;
  let openingScroll: number | undefined;
  // Where the code opened, and how far short of the place it was given: the end
  // of the file can be in the way, and the browser rounds to whole pixels of the
  // screen. That place holds until the reader scrolls.
  let opened = { top: 0, short: 0 };
  let travel = 0,
    lastMove = 0;
  // An opening row supplies a keyboard starting point. Only an explicit
  // destination has priority when a zoom uncovers the mouse over code.
  let pinned: "opening" | "jump" | "marker" | "change" | false =
    restored?.marker
      ? "marker"
      : options.itemJump ||
          (options.position && !options.position.passive) ||
          options.checkedSide
        ? "jump"
        : "opening";
  let blank = false;
  let nameTarget = false;
  let afterJump: (() => void) | undefined;
  // A destination whose row has not been painted yet can be cut off.
  let uncover =
    restored !== undefined && options.position?.offset === undefined;
  let ending = false;
  // The first new line of the change that a step went to, until it is known
  // whether that is on screen with what it replaced.
  let ahead: number | undefined;
  let origin: typeof pointer;
  // The line that was last clicked or gone to. Another layout of the same text
  // keeps it, and one that does not show it hands it on.
  let pressed: Point | undefined;
  let handed: Position["pressed"];
  // The line that the footer names.
  let named: Point | undefined;
  const { pressed: click, headId, baseId } = options.position ?? {};
  if (
    click &&
    (click.side === "head"
      ? headId === page.after?.id
      : baseId === page.before?.id)
  ) {
    const row = rows.loaded(click.side, click.line);
    if (row === undefined) handed = { ...click, hidden: true };
    else pressed = { row, side: click.side, column: 1 };
  }
  // Where the mouse was then.
  let pressedAt: typeof pointer;
  // The keys go on from there, line by line. The code then moves no more than the
  // next line needs.
  let fromClick = false,
    near = false;
  // The pointer rests on something over the code, such as a list.
  let covered = false;
  // A list open at a name is inside the scroller, but is not code.
  const inCode = (at: EventTarget | null) =>
    at instanceof Element && host.contains(at) && !at.closest(".popover");
  let dismissed: false | "card" | "all" = false;
  let held: Source[] = [];
  let hintSide: Side = side;
  let hintTop = 0,
    hintLeft = 0;
  const hint = hover(rows, lines, own("follow"));
  const across = sideways(
    host,
    lines,
    split ? [["base"], ["head"]] : [["head", "base"]],
    page.marks?.columns ?? { head: [], base: [] },
    options.position?.left ?? {},
    wrap,
    signal,
  );
  let previous: Point | undefined;
  function stripJump(row: number, side?: Side, columns?: Marker["columns"]) {
    const [first, last] = columns ?? [1];
    jump(row, side, first, side ? "marker" : undefined, last);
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
  const onMark = removedMarks(host, rows, toggleRemoved, signal);
  // The result supplies its full span. The file's links can arrive after
  // the first paint, so place the panel using the text already on screen.
  let destination = restored && {
    row: active,
    side,
    column,
    lastColumn: restored.lastColumn,
    whole: false,
  };
  // Where the last move by key, Find or a jump went. The pointer moves the
  // active row too, without pinning it.
  let went = options.position?.passive ? options.position.went : undefined;
  function goneTo() {
    // Restoring a hover on a layout change is not a new destination.
    if (went && followsMouse()) return;
    const at = destinationSpan();
    if (!at) return;
    const path = side === "base" ? (page.previous ?? page.path) : page.path;
    const last = (at.end ?? at.cell.text.length + 1) - 1;
    went = { path, side, line: at.cell.line, columns: [at.first, last] };
  }
  function destinationBounds(columns?: Interval) {
    const line = lines.get(active);
    const at = destinationSpan(columns);
    if (!line || !at) return;
    const { cell, first, end } = at;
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
    return bounds(first, end);
  }
  // The span the destination covers. Go to Line covers the whole line.
  function destinationSpan(columns?: Interval) {
    const cell = rows.data.get(active)?.[side];
    if (!cell) return;
    // A selected name wins even if the pointer has moved to a different
    // visual line of this row. Use the same choice as the lookup.
    const point = selection && target(true);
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
        return first ? { cell, first } : undefined;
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
    return { cell, first: span[0], end: span[1] + 1 };
  }
  function rect(row: number, columns?: Interval) {
    const chosen = clicked();
    if (chosen?.row === row) {
      const line = lines.get(row);
      const cell = rows.data.get(row)?.[chosen.side];
      const ink =
        line &&
        cell &&
        sourceRange(
          line,
          chosen.side,
          cell.text,
          chosen.column,
          selection?.focus.column,
        )?.getBoundingClientRect();
      if (ink?.height) return ink;
    }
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
  function position() {
    const at = clicked() ?? { row: active, side, column };
    const current = visible(at.row) ? rows.data.get(at.row) : undefined;
    const selected = current?.[at.side];
    const top =
      host.scrollTop + (host.scrollTop === opened.top ? opened.short : 0);
    const bottom = top + host.clientHeight;
    // A page above the visible rows may still be in flight.
    let row = heights.row(top);
    // The row for lines left out has none of its own.
    const empty = (at?: Row) => !at?.head && !at?.base;
    while (
      row < total &&
      heights.top(row) < bottom &&
      empty(rows.data.get(row))
    )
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
    let same: Position["same"];
    for (let i = row; i < total && heights.top(i) < bottom && !same; i++) {
      const line = rows.data.get(i)?.head?.line;
      const old = unchanged(rows.data.get(i));
      if (line && old) same = { old, line, offset: top - heights.top(i) };
    }
    const seen: Position["seen"] = [];
    for (let i = row; i < total && heights.top(i + 1) <= bottom; i++) {
      const { head, base } = rows.data.get(i) ?? {};
      const offset = top - heights.top(i);
      if (offset <= 0 && (head || base))
        seen.push([head?.line, base?.line, offset]);
    }
    const click =
      pressed && visible(pressed.row)
        ? rows.data.get(pressed.row)?.[pressed.side]
        : undefined;
    if (cell)
      return {
        line: cell.line,
        side: data?.head ? ("head" as const) : ("base" as const),
        // Carry the viewport through layout changes without turning a
        // default row or a hover into a deliberate keyboard destination.
        passive: followsMouse(),
        findBar: findBar(),
        went,
        baseId: page.before?.id,
        headId: page.after?.id,
        same,
        seen,
        around: !same && data?.head ? textAround(rows, cell.line) : undefined,
        headAnchor,
        headOffset,
        offset: top - heights.top(row),
        left: across.offsets(),
        pressed:
          pressed && click
            ? {
                side: pressed.side,
                line: click.line,
                marked: active === pressed.row && side === pressed.side,
              }
            : handed,
        active: selected
          ? {
              side: at.side,
              line: selected.line,
              column: at.column,
              offset: top - heights.top(at.row),
              headLine: current?.head?.line,
              old: unchanged(current),
              around:
                at.side === "head"
                  ? textAround(rows, selected.line)
                  : undefined,
              marker: pinned === "marker",
            }
          : undefined,
      };
  }
  function rowsInView(): Interval {
    const last = heights.row(host.scrollTop + host.clientHeight - 1);
    return [heights.row(host.scrollTop), Math.min(last, total - 1)];
  }
  function seen(): Interval | undefined {
    const [first, last] = rowsInView();
    const lines: number[] = [];
    for (let i = first; i <= last; i++) {
      const line = rows.data.get(i)?.head?.line;
      if (line) lines.push(line);
    }
    const end = lines.at(-1);
    return end ? [lines[0], end] : undefined;
  }
  function carried(next: Rows, [top, end]: Interval, kept: number) {
    const [first, last] = rowsInView();
    const here = position();
    const now = seen();
    const from = rows.loaded("head", top);
    const to = next.loaded("head", kept);
    // Another file to compare with has other lines, and its rows count otherwise.
    const { page: then } = next;
    if (!here || !then || then.before?.id !== page.before?.id) return;
    if (from === undefined || to === undefined) return;
    if (now?.[0] !== top || now[1] !== end) return;
    const by = to - from;
    if (!sameRows(rows, next, first, last, by)) return;
    const line = (of: Side, line?: number) => {
      const row = line === undefined ? undefined : rows.loaded(of, line);
      // Lines that are not on screen can have gone another way.
      if (row === undefined || row < first || row > last) return;
      return next.data.get(row + by)?.[of]?.line;
    };
    const place = line(here.side, here.line);
    if (place === undefined) return;
    const { same, active, went, pressed: click } = here;
    const both = same && line("head", same.line);
    const cursor = active && line(active.side, active.line);
    const name = went && line(went.side, went.line);
    const clickedLine = click && line(click.side, click.line);
    const moved: Position = {
      ...here,
      line: place,
      headId: then.after?.id,
      same: both ? { ...same, line: both } : undefined,
      around: here.around && textAround(next, place),
      headAnchor: line("head", here.headAnchor),
      went: name ? { ...went, line: name } : undefined,
      pressed: clickedLine ? { ...click, line: clickedLine } : undefined,
      active: cursor
        ? {
            ...active,
            line: cursor,
            headLine: line("head", active.headLine),
            around: active.around && textAround(next, cursor),
          }
        : undefined,
    };
    return { position: moved, line };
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
  function highlighted(s: Selection) {
    return (
      s.whole ||
      s.anchor.row !== s.focus.row ||
      s.anchor.column !== s.focus.column
    );
  }
  function selectionAt(row: number) {
    if (!selection || selection.pendingSide || !highlighted(selection)) return;
    const { first, end } = selectionBounds(selection);
    if (row >= first.row && row <= end) return selection;
  }
  function onScreen(pane: HTMLElement, range: Range) {
    const box = pane.getBoundingClientRect();
    const ink = visibleInk(pane, range);
    return (
      ink.width > 0 &&
      ink.bottom > Math.max(0, box.top) &&
      ink.top < Math.min(innerHeight, box.top + pane.clientHeight)
    );
  }
  // A focused row can be scrolled out of view, and the keys act on what shows.
  function focusedRow() {
    const row = document.activeElement?.closest<HTMLElement>(
      ".navigationResults [data-index]",
    );
    const list = row?.closest(".results");
    if (!row || !list) return;
    const { top, bottom } = row.getBoundingClientRect();
    const box = list.getBoundingClientRect();
    // A file's heading can cover the first rows.
    const above = parseFloat(getComputedStyle(list).scrollPaddingTop) || 0;
    const middle = (top + bottom) / 2;
    if (box.top + above < middle && middle < box.bottom) return row;
  }
  // Whether the keys went to a name. A place that a list led to is none of its own.
  function onName() {
    if (!pinned || pinned === "opening" || !visible(active)) return false;
    if (destination?.lastColumn !== undefined) return false;
    const at = target(true);
    return !!at && !!rows.links.occurrence(at);
  }
  function commandTarget(rows = false): CommandTarget {
    if (rows) {
      const row =
        document.querySelector<HTMLElement>(
          ".navigationResults [data-index]:hover",
        ) ?? focusedRow();
      if (row) return { row };
    }
    if (selection?.clicked) {
      const ink = CSS.highlights.get(own("selection"))?.values().next().value;
      if (ink instanceof Range && onScreen(host, ink))
        return { selection, clicked: true };
    }
    return {
      selection: selection?.clicked ? undefined : selection,
      named: onName(),
    };
  }
  // A press in the code clears what the browser marks, so its text is newer. A
  // double click beside any text marks only blanks, which nobody sees.
  function copyTarget() {
    const aim = commandTarget();
    if (!getSelection()?.toString().trim()) return aim;
  }
  function clicked() {
    if (selection?.clicked) return commandTarget().selection?.anchor;
  }
  function selected() {
    if (clicked()) return selection;
    if ((pinned || pointer) && lines.has(active) && visible(active)) {
      const current = !selection?.clicked ? selectionAt(active) : undefined;
      if (current?.anchor.side === side) return current;
    }
  }
  // Text that a person can read is marked, wherever the pointer went since.
  function marked() {
    if (clicked()) return selection;
    if (!selection || selection.clicked || selection.pendingSide) return;
    // A sliver at an edge of the code is nothing that a person can read. A line
    // that wraps, and can be taller than the pane, counts by its pieces.
    const { top } = host.getBoundingClientRect();
    const read = (range: Range) =>
      [...range.getClientRects()].some(
        (ink) =>
          ink.width > 0 &&
          ink.top >= top - 1 &&
          ink.bottom <= top + host.clientHeight + 1 &&
          // About one character.
          visibleInk(host, range, ink).width >=
            Math.min(ink.width, heights.line / 3),
      );
    for (const range of CSS.highlights.get(own("selection")) ?? [])
      if (range instanceof Range && read(range)) return selection;
  }
  const mark = (part?: Selection) => shade(rows, lines, part, own("selection"));
  // Clicks use the ordinary text highlight, but only a clicked name keeps
  // keyboard commands on its row while the pointer previews another one.
  // The pointer crosses other lines on its way to a button, so there the line
  // counts that was clicked or gone to, while it is in view.
  function target(hover = false, button = false) {
    const chosen =
      !hover &&
      (clicked() ||
        (button && pressed && visible(pressed.row) && pressed) ||
        // It crosses blank space below a short file as well.
        (button && blank && named && visible(named.row) && named));
    if (selection?.pendingSide || (!chosen && !pinned && blank)) return;
    const at = chosen || { row: active, side, column };
    const cell = lines.has(at.row) && rows.data.get(at.row)?.[at.side];
    if (cell)
      return {
        ...at,
        cell,
        path: at.side === "base" ? (page.previous ?? page.path) : page.path,
        selection: hover && selection?.clicked ? undefined : selected(),
      };
  }
  // The line in the footer is the one that the Comment button takes. What answers
  // for names is said of the side that is pointed at.
  function tell(line?: number, pointed = side) {
    const text = selection?.clicked ? undefined : marked();
    const first = text && firstMarked(rows, text);
    if (first instanceof Promise) {
      // It is read now. A later report can ask again.
      first.then(() => signal.aborted || tell()).catch(() => {});
      return;
    }
    if (first)
      return options.report(first.cell.line, text.anchor.side, pointed);
    const at = target(false, true);
    named = at && { row: at.row, side: at.side, column: at.column };
    const shown = at?.cell.line ?? line;
    if (shown) options.report(shown, at?.side ?? pointed, pointed);
  }
  function markName() {
    if (drag && !selection) return;
    const current =
      !drag && (pinned || pointer) && visible(active)
        ? target(true)
        : undefined;
    const sameLine = previous?.row === active && previous.side === side;
    if (!sameLine || previous?.column !== column) {
      // A slight move over the same name should not cancel an in-flight
      // lookup. Compare both columns against the current occurrence,
      // even if its navigation page hasn't arrived yet.
      const span =
        sameLine && current && rows.links.occurrence(current)?.columns;
      if (
        !span ||
        !previous ||
        previous.column < span[0] ||
        previous.column > span[1]
      )
        options.moved();
      previous = { row: active, side, column };
    }
    // Drag and line selections suppress previews on their own lines.
    hint.show(
      current && !current.selection && (pinned || dismissed !== "all")
        ? current
        : undefined,
      !dismissed &&
        (!pinned || nameTarget) &&
        !held.some(
          (s) =>
            s.path === current?.path &&
            s.side === side &&
            s.line === current.cell.line &&
            column >= s.columns[0] &&
            column <= s.columns[1],
        ),
    );
  }
  function inferSide() {
    if (pinned === "change") return true;
    // A marker or jump can pin the base copy of a shared line. Keep
    // that choice when selecting text and when the row is repainted.
    return !split && (!pinned || !rows.data.get(active)?.[side]);
  }
  function rowOf({ path, side: which, line }: Source) {
    const open = which === "base" ? (page.previous ?? page.path) : page.path;
    return open === path ? rows.loaded(which, line) : undefined;
  }
  // The row for lines left out is no place of its own. The keys go past it.
  function past(row: number, up = false) {
    if (!rows.data.get(row)?.left_out) return row;
    return (up && row) || row + 1 === total ? row - 1 : row + 1;
  }
  // The side a row stands for when none was chosen.
  const ownSide = (row: Row) => (row.base && !row.head ? "base" : "head");
  function announce() {
    if (pinned && active !== past(active)) {
      active = past(active);
      if (destination) destination.row = active;
    }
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
      side = ownSide(data);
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
      if (pinned) goneTo();
      if (pinned && pinned !== "opening")
        pressed = { row: active, side: spoken, column };
      tell(cell.line, spoken);
      if (uncover && pinned) {
        uncover = false;
        revealAcross();
      }
      if (ending && pinned) {
        ending = false;
        revealEnd(node);
      }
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
  // Show or fold the lines counted on this row. They open below the rule or
  // the row itself, so that and the code above it stay in place.
  function toggleRemoved(row: number) {
    const runs = rows.runs(row);
    const [first] = runs;
    if (!first) return;
    const keys = runs.map(linesOf);
    options.expand(first.kind, keys, async (next) => {
      // Earlier clicks can have moved the run in the new layout.
      const [found] = await next.find([{ side: "base", line: first.first }]);
      if (!found) return;
      // Folded, unchanged lines leave a row that has no line. The place is that
      // of the line below it, or above it at the end of the file.
      const last = found.row + 1 === next.page?.total;
      const at = found.row + (found.old !== "unchanged" ? 0 : last ? -1 : 1);
      // Folded, the lines below the last one are counted on it.
      const below = first.first + first.count - 1 === page.base.lines;
      const old =
        found.old === "unchanged"
          ? first.row + at - found.row - 1
          : first.row - (found.old && below ? 1 : 0);
      // Folding a run from inside it can remove every row on screen. The
      // line after the run then replaces the one it was folded from.
      const top = host.scrollTop;
      const inside = first.row < heights.row(top);
      let offset = top - heights.top(inside ? row : old);
      // At the bottom of the screen the lines would open out of sight.
      // Bring them up as far as a jump would.
      const count = runs.reduce((sum, r) => sum + r.count, 0);
      const room = host.clientHeight + offset;
      if (
        next.isOpen(first.kind, keys[0]) &&
        room < Math.min(count, 3) * heights.line
      )
        offset = -host.clientHeight * 0.25;
      // Load the new screen first, so the old one is replaced at once.
      // The end of the file can keep the first line from going that high.
      const screen = host.clientHeight / heights.line;
      const start = Math.floor(
        Math.min(at + offset / heights.line, (next.page?.total ?? 0) - screen),
      );
      await next.ensure(Math.min(at, start - 10), start + screen + 14);
      const data = next.data.get(at);
      const cell = data?.head ?? data?.base;
      const here = position();
      if (!data || !cell || !here) return;
      const { line } = cell;
      const side = data.head ? "head" : "base";
      const headLine = data.head?.line ?? data.head_anchor;
      return {
        ...here,
        side,
        line,
        offset,
        headAnchor: headLine,
        headOffset: offset,
        active: { side, line, column: 1, offset, headLine },
      };
    });
  }
  // Goes to a line that Changes only leaves out, and shows those around it.
  async function open(at: NonNullable<Position["active"]>) {
    const [found] = await rows.find([at]);
    if (!found) return;
    await rows.ensure(found.row, found.row + 1);
    const runs = rows.runs(found.row).filter((r) => !r.open);
    if (signal.aborted || !runs.length) return;
    options.beginJump();
    options.expand(
      runs[0].kind,
      runs.map(linesOf),
      async () => ({ side: at.side, line: at.line, active: at }),
      true,
    );
  }
  function load(first: number, end: number) {
    fetching = answered(() => rows.ensure(first, end), signal, options.fail);
    fetching.then((there) => {
      fetching = undefined;
      if (!there) return;
      draw();
      colour();
    });
  }
  const colour = colouring(rows, signal, (page) => {
    page.rows.forEach((row, i) => {
      const at = page.offset + i;
      const node = lines.get(at);
      if (!node) return;
      repaint(node, row);
      hits.set(at, rowHit(node, row, at, split, counted, heights.line));
    });
    // It holds on to the text that was replaced.
    hint.clear();
    draw(pinned && visible(active) ? active : heights.row(host.scrollTop));
  });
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
  // The height in the pane the reader is looking at, if the mouse is over
  // the code. The pointer can be unset while the mouse rests there, after
  // a zoom or when this viewer replaced another.
  const looker = () => pointer ?? (drag ? undefined : mouse);
  function readingY() {
    const at = looker();
    if (!at) return;
    const box = host.getBoundingClientRect();
    if (
      at === pointer ||
      (at.x >= box.left &&
        at.x < box.right &&
        at.y >= box.top &&
        at.y < box.bottom)
    )
      return at.y - box.top;
  }
  let height = host.clientHeight;
  let width = host.clientWidth;
  let leftWidth = track.clientWidth;
  // Where the code stood when it was last drawn. The browser moves it up at the
  // end of the file as the pane becomes taller.
  let drawnTop = host.scrollTop;
  // Where the second pane is.
  const paneAt = () =>
    second && host.closest<HTMLElement>(".panes")?.dataset.place;
  let wasAt = paneAt();
  // Where the pane was on the screen. The interface's size moves it.
  let edge = host.getBoundingClientRect().top;
  // Where the line that is read was before the second pane opened, moved or changed
  // size. Each later change starts from there and not from the one before, until the
  // reader scrolls, goes to another line when the code is back `there`, or something
  // else gives the pane another place. `read` is the line that is read by now, and
  // `to` where the code was put.
  const noted = (row: number) => ({
    row,
    read: row,
    y: heights.top(row) - drawnTop,
    edge,
    place: wasAt,
    height,
    width,
    to: drawnTop,
    there: false,
  });
  let kept: ReturnType<typeof noted> | undefined;
  // The scale of the current layout.
  let laidOut = scale;
  // The wrapped row under the mouse and how far into it, noted while the
  // rows on screen match the measured heights. A zoom or resize relays the
  // rows out and puts that spot back under the mouse, if it has not moved.
  let reading: { row: number; into: number; at: [number, number] } | undefined;
  function noteReading() {
    if (!wrap || devicePixelRatio !== laidOut || host.clientWidth !== width)
      return;
    const y = readingY();
    if (y === undefined) {
      reading = undefined;
      return;
    }
    const row = heights.row(host.scrollTop + y);
    reading = {
      row,
      into: host.scrollTop + y - heights.top(row),
      at: screenAt(),
    };
  }
  // Where the mouse is on the screen. A zoom keeps this, and the pointer
  // events of one position give separate objects with the same value.
  function screenAt(): [number, number] {
    const at = looker();
    return at ? [at.x * devicePixelRatio, at.y * devicePixelRatio] : [NaN, NaN];
  }
  const sameSpot = (noted: [number, number]) =>
    screenAt().every((v, i) => Math.abs(v - noted[i]) < 0.5);
  // A spot inside a row that may have become shorter.
  const within = (into: number, rowHeight: number) =>
    into < rowHeight ? into : Math.max(0, rowHeight - 1);
  function draw(
    readingRow?: number,
    pinnedOffset = 0,
    place?: { into: number; y: number },
  ) {
    // A zoom can redraw the source before the sidebar takes its new
    // position. Keep the last target until we can hit-test that layout.
    // A second zoom can return to the old scale before that hit test runs,
    // so forget the scale along with the pointer.
    if (scale !== devicePixelRatio && !drag) {
      pointer = undefined;
      scale = undefined;
    }
    const viewport = host.clientHeight;
    // A drawing can come before the observer. The line keeps its place from the
    // size before, which this would forget.
    if (
      readingRow === undefined &&
      (height !== viewport ||
        width !== host.clientWidth ||
        paneAt() !== wasAt) &&
      steady()
    )
      return beside();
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
    const bottom = Math.min(top + mostRows, heights.row(y + viewport));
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
        const open = rows.runs(i).every((r) => r.open);
        node = paintRow(row, i, total, rowLayout, open);
        node.id = own(node.id);
        paintRanges(node, row, i, rowLayout, listed, range);
        // The browser rounds the top and the height down, each for itself. Rows
        // a trifle taller leave no line of the background between them.
        pin(node, wrap ? "min-height" : "height", heights.line + 1 / 32);
        block.insertBefore(node, next);
        lines.set(i, node);
        hits.set(i, rowHit(node, row, i, split, counted, heights.line));
        across.add(node);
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
      // Neither rounded to whole pixels nor scaled by the zoom of the page.
      for (const [i, node] of lines)
        heights.measure(i, parseFloat(getComputedStyle(node).height));
      pin(block, "height", heights.top(total));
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
            : place
              ? start +
                within(place.into, heights.top(anchor + 1) - start) -
                place.y
              : y + start - before;
      }
      // Follow the same anchor unless the reader has already scrolled away.
      if (hintTop === y) hintTop = host.scrollTop;
      // Remeasuring wrapped rows can change the top row without scrolling.
      previousTop = heights.row(host.scrollTop);
    } else previousTop = top;
    if (dirty) {
      for (const [i, node] of lines) pin(node, "top", heights.top(i));
      across.settle();
      if (atEnd) host.scrollTop = host.scrollHeight;
      if (selection) mark(selection);
      else if (nameTarget) shadeName();
      find.paint();
      hint.layoutChanged();
      host.dispatchEvent(new Event("rvw-rows"));
    }
    rail.move();
    drawnTop = host.scrollTop;
    // Lines above that got their heights are no scrolling.
    if (kept?.to === y) kept.to = drawnTop;
    noteReading();
    if (pinned && viewport && !visible(active)) pinned = false;
    if (!pinned) {
      afterJump = undefined;
      uncover = false;
      ending = false;
    }
    if (pointer && !pinned && !fontDialog) point(pointer.x, pointer.y);
    else announce();
    goAhead();
    if (fetching || signal.aborted) return;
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
  // Rows with lines left out name the key that shows them.
  createRoot((dispose) => {
    signal.addEventListener("abort", dispose);
    const named = createMemo(() => tip("", "removed_lines"));
    const rename = () => {
      for (const [i, node] of lines) {
        if (!node.querySelector(".removed, .leftOut")) continue;
        node.remove();
        lines.delete(i);
        hits.delete(i);
      }
      draw();
    };
    createEffect(on(named, rename, { defer: true }));
    // Named, so that a key that moves from one to the other is a change.
    const hinted = createMemo(
      () => tip("Go", "definition") + tip("Uses", "uses"),
    );
    createEffect(on(hinted, hint.renew, { defer: true }));
  });
  // A person's stylesheet can place the two sides of a line differently.
  function inHead(row: number, x: number) {
    const cells = Array.from(lines.get(row)?.children ?? []);
    if (cells.length < 2) return false;
    const [base, head] = cells.map((cell) => cell.getBoundingClientRect());
    return head.left < base.left ? x < head.right : x >= base.right;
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
        : (split ? inHead(row, x) : data.head)
          ? "head"
          : "base";
    return hits.get(row)?.(x, y, side, boundary);
  }
  function point(x: number, y: number, moved = false) {
    noteReading();
    if (nameTarget) {
      nameTarget = false;
      mark(selection);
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
          split && x - host.getBoundingClientRect().left < track.clientWidth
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
      if (!selection && drag.row === p.row && drag.column === p.column) return;
      selection = { anchor: drag, focus: p, whole: false };
      mark(selection);
    }
    announce();
  }
  // A press can become a drag or land on punctuation. End the old
  // selection before either pane decides what the new gesture means.
  function beginCodePress(e: PointerEvent) {
    if (e.button !== 0 || (e.ctrlKey && navigator.platform.startsWith("Mac")))
      return false;
    options.pressed();
    clearMark();
    return true;
  }
  function clearMark() {
    if (!selection) return;
    selection = undefined;
    mark();
  }
  function selectLines(anchor: Point, end: number) {
    getSelection()?.removeAllRanges();
    openingScroll = undefined;
    // Shift extends from the anchor. Select all starts at row zero but
    // takes its side from the active row, just like a settled jump.
    let pendingSide = selection?.pendingSide;
    if (!selection && inferSide()) {
      const row = active;
      const data = rows.data.get(row);
      if (data) {
        anchor.side = ownSide(data);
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
      mark(selection);
      announce();
    }, options.fail);
  }
  function jump(
    row: number,
    which?: Side,
    col = 1,
    mode?: "marker" | "extend" | "line" | "step" | "open",
    lastColumn?: number,
    // A row below that should be in view with it.
    until?: number,
  ) {
    openingScroll = ahead = undefined;
    if (!near) fromClick = false;
    afterJump = options.beginJump();
    // Moving line by line keeps the columns being read.
    uncover = mode !== "extend" && mode !== "step";
    origin = pointer;
    const end = Math.max(0, Math.min(total - 1, row));
    const to = mode === "extend" ? end : past(end, end < active);
    ending = wrap && mode === "step" && to === total - 1;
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
    // The row can still be on its way, and with it the side.
    pressed = handed = undefined;
    destination = {
      row: active,
      side,
      column,
      lastColumn,
      whole: mode === "line" || mode === "extend" || mode === "step",
    };
    nameTarget = false;
    const start = heights.top(active);
    const under = near
      ? heights.top(active + 1)
      : heights.top(until ?? active) + heights.line;
    const pane = host.clientHeight;
    // The card of a note hides what is behind it. A press on a line moves nothing.
    const card =
      !second && !near && mode !== "marker" && mode !== "extend"
        ? document.querySelector(".note.expanded")
        : null;
    const { bottom = 0 } = card?.getBoundingClientRect() ?? {};
    const hidden = Math.max(0, bottom - host.getBoundingClientRect().top);
    // The sums and the browser round. Less than a pixel hides no line.
    const above = start < host.scrollTop + hidden - 1;
    if (above || under > host.scrollTop + pane + 1) {
      const least = under - pane;
      const edge = above ? start : Math.min(start, least);
      const top = standing(active, active, !!card || mode === "open");
      host.scrollTop = near ? edge : least > start ? top : Math.max(top, least);
    }
    // A file that opens takes the focus only if it had it before.
    if (mode !== "open") focus();
    draw();
    if (
      mode === "open" ||
      mode === "line" ||
      mode === "step" ||
      (which && !mode)
    )
      revealDestination();
    mark(selection);
    // What is marked counts once it shows.
    if (selection) tell();
  }
  // Where the pane starts for a jump to these rows. The removed lines right above
  // them are what they replaced, so it starts at the first of those, if all fit
  // and leave half of the pane to the new code.
  // A file that opens leaves the place of a note's card free, whether one is open or not.
  function standing(first: number, last = first, free = true) {
    const [start, end] = [heights.top(first), heights.top(last + 1)];
    const pane = host.clientHeight;
    const above = Math.max(
      roomAbove(pane, end - start),
      free && !second ? underNote(host) : 0,
    );
    const top = start - above;
    let old = first;
    const removed = (row: number) => {
      const { base, head } = rows.data.get(row) ?? {};
      return base && !head;
    };
    if (!removed(first)) while (removed(old - 1)) old--;
    const from = heights.top(old);
    const fits = start - from <= pane / 2 && end - from <= pane;
    return from < top && fits ? from : top;
  }
  // Bring the name, or the start of the line, into its pane.
  function revealAcross() {
    if (wrap) return;
    const at = destinationSpan();
    const line = at && lines.get(active);
    const last = destination?.whole ? undefined : at?.end;
    const ink =
      line &&
      sourceRange(line, side, at.cell.text, at.first, last ?? at.first + 1);
    if (ink) across.reveal(side, ink.getBoundingClientRect());
  }
  function revealDestination() {
    if (wrap) {
      // The logical row can start in view but wrap past the bottom.
      const ink = destinationBounds();
      const box = host.getBoundingClientRect();
      if (!ink) return;
      // Letters are higher than lines that are close together, by half on each side.
      // Less than a pixel hides nothing, as in `jump`.
      const lines = Math.round(ink.height / heights.line);
      const room = 1 + Math.max(0, ink.height - lines * heights.line) / 2;
      if (
        ink.top < box.top - room ||
        ink.bottom > box.top + host.clientHeight + room
      ) {
        host.scrollTop +=
          ink.top - box.top - roomAbove(host.clientHeight, ink.height);
        draw();
      }
    }
  }
  // The end of the file is the end of its last line, as far as that fits.
  function revealEnd(line: HTMLElement) {
    const box = host.getBoundingClientRect();
    const { top, bottom } = line.getBoundingClientRect();
    const below = bottom - box.top - host.clientHeight;
    if (below > 0) host.scrollTop += Math.min(below, top - box.top);
  }
  // A stationary result panel can cover the destination of an explicit
  // jump. Bring the name into the unobstructed strip of the reader.
  function revealBetween(top: number, bottom: number) {
    const box = destinationBounds();
    if (!box || (box.top >= top && box.bottom <= bottom)) return;
    openingScroll = undefined;
    host.scrollTop += box.top - top - roomAbove(bottom - top, box.height);
    draw();
  }
  function change(
    direction: number,
    round = true,
    opening = false,
    inclusive = false,
  ) {
    const { changes = [], steps = [] } = page.marks ?? {};
    const places = changes.map(([from], i) => ({ from, step: steps[i] }));
    // From a removed line, a step down goes through those that are not on screen yet.
    let rest = Math.max(active, heights.row(host.scrollTop)) + 1;
    while (begins(rest + 1)) rest++;
    const on =
      !opening && direction > 0
        ? places.find(({ from, step }) => from <= active && rest < step)
        : undefined;
    if (on) on.from = rest;
    if (direction < 0) places.reverse();
    // A file that opens can be at its first change already.
    const next = opening
      ? places[0]
      : places.find(({ from, step }) =>
          direction > 0
            ? from > active || (inclusive && step >= active)
            : from < active && step !== active,
        );
    const place = on ?? next ?? (round ? places[0] : undefined);
    if (!place) return false;
    const { from, step } = place;
    jump(from, undefined, 1, opening ? "open" : "line", undefined, step);
    if (step > from) ahead = step;
    goAhead();
    return true;
  }
  // Whether the first line of a row, which can wrap, is on screen, and with it all
  // of the row above.
  function begins(row: number) {
    const bottom = heights.top(row) + heights.line;
    return visible(row) && bottom <= host.scrollTop + host.clientHeight + 1;
  }
  // A step shows what a change removed. It is at the first new line if that is on
  // screen too, which only the rows themselves tell when lines wrap.
  function goAhead() {
    const to = ahead;
    if (to === undefined) return;
    let row = active;
    while (row < to && lines.has(row) && begins(row + 1)) row++;
    // The rest of the screen is still to come.
    if (pinned && begins(row) && !lines.has(row)) return;
    ahead = undefined;
    if (!pinned || row < to) return;
    active = row;
    pinned = "change";
    if (destination) destination.row = row;
    announce();
  }
  function autoscroll() {
    if (!drag || !pointer) return;
    const box = host.getBoundingClientRect();
    const delta =
      pointer.y - Math.max(box.top, Math.min(pointer.y, box.bottom));
    const speed = (by: number) =>
      Math.sign(by) * Math.min(Math.abs(by) + 6, 80);
    const beyond = wrap ? 0 : across.beyond(drag.side, pointer.x);
    if (beyond) across.by(drag.side, speed(beyond));
    if (delta) {
      host.scrollTop += speed(delta);
      draw();
    }
    if (delta || beyond) point(pointer.x, pointer.y);
    frame = requestAnimationFrame(autoscroll);
  }
  function allowHint(at: Point | undefined) {
    dismissed = false;
    // Track the hit cell, even while the viewer captures pointer events.
    hintSide = at?.side ?? side;
    // The pointer can follow the same name before the scroll event arrives.
    // Even a small scroll can reveal a longer line without mounting new rows.
    const top = host.scrollTop;
    const left = across.left(hintSide);
    if (top !== hintTop || left !== hintLeft) hint.layoutChanged();
    hintTop = top;
    hintLeft = left;
  }
  function dismiss(keepMark = false) {
    dismissed = keepMark ? "card" : "all";
    if (keepMark) hint.hide();
    else hint.clear();
  }
  // A redraw or a late link must not reopen a dismissed card.
  document.addEventListener(
    "keydown",
    (e) => {
      closesCard(e, hint.shown());
      // In particular, holding Ctrl or Cmd to follow a name should leave
      // the preview on screen while deciding whether to click it.
      // Follow commands take the actual card before dismissing the
      // passive preview. Keep it through the command dispatch below.
      const followKey = choice(e, "definition", "second_pane", "uses");
      if (!followKey && !["Control", "Meta", "Alt", "Shift"].includes(e.key))
        dismiss(true);
      // A command can arrive before the first frame at the new zoom or
      // before the browser dispatches a dismissed dialog’s close event.
      refreshPointer();
      refreshFontTarget();
    },
    { capture: true, signal },
  );
  host.addEventListener(
    "scroll",
    () => {
      // An event can arrive after the pointer has already moved to the
      // new position or to the other side with its own offset.
      if (host.scrollTop !== hintTop || across.left(hintSide) !== hintLeft)
        dismiss();
    },
    { capture: true, signal },
  );
  host.addEventListener(
    "scroll",
    () => {
      markers.hide();
      draw();
    },
    { signal },
  );
  function followsMouse() {
    return !pinned || (pinned === "opening" && !selection && !nameTarget);
  }
  function refreshPointer() {
    if (signal.aborted || scale === devicePixelRatio) return;
    scale = devicePixelRatio;
    if (drag) return;
    pointer = undefined;
    // A zoom can move a list off the pointer, if only until the list is
    // placed again. Only moving the pointer brings it back to the code.
    if (covered) return;
    // Keep a validated pointer even when a keyboard jump has priority.
    // Scrolling the jump out of view should resume tracking the mouse.
    // A covered position stays inactive when a panel later closes.
    if (!mouse || !inCode(document.elementFromPoint(mouse.x, mouse.y))) return;
    pointer = mouse;
    if (followsMouse()) {
      pinned = false;
      point(pointer.x, pointer.y);
    }
  }
  // A pointer can leave the code for a list via the split handle. Track
  // both exits, including a leave caused by releasing pointer capture.
  function noteCover(e: PointerEvent, next = e.relatedTarget) {
    const box = host.getBoundingClientRect();
    covered =
      !(next instanceof Node && (track.contains(next) || inCode(next))) &&
      e.clientX >= box.left &&
      e.clientX < box.right &&
      e.clientY >= box.top &&
      e.clientY < box.bottom;
  }
  track.addEventListener("pointerleave", (e) => noteCover(e), { signal });
  function leave(e: PointerEvent, next = e.relatedTarget) {
    if (!drag && !document.querySelector("dialog[open]")) {
      pointer = undefined;
      noteCover(e, next);
      // A floating panel can move under a stationary pointer during F8.
      // The keyboard destination is still the active name.
      dismiss(!!pinned);
      options.moved();
    }
  }
  host.addEventListener("pointerleave", (e) => leave(e), { signal });
  host.addEventListener(
    "pointerover",
    (e) => {
      if (!inCode(e.target) && !covered) leave(e, e.target);
    },
    { signal },
  );
  host.addEventListener(
    "pointerup",
    (e) => {
      if (
        !drag ||
        selection ||
        e.shiftKey ||
        e.altKey ||
        e.ctrlKey ||
        e.metaKey
      )
        return;
      const p = at(e.clientX, e.clientY);
      const cell = p && rows.data.get(p.row)?.[p.side];
      if (!p || !cell || p.row !== drag.row || p.side !== drag.side) return;
      let span = rows.links.occurrence({
        ...p,
        cell,
        path: page.path,
      })?.columns;
      if (!span) {
        // Search also works before links arrive and on unindexed text.
        const found = wordAt(
          cell.text,
          units(cell.text, p.column),
          false,
          page[p.side].language,
        );
        if (!found) return;
        const first = [...cell.text.slice(0, found.index)].length + 1;
        span = [first, first + [...found.word].length - 1];
      }
      selection = {
        anchor: { ...p, column: span[0] },
        focus: { ...p, column: span[1] + 1 },
        whole: false,
        clicked: true,
      };
      mark(selection);
    },
    { signal },
  );
  host.addEventListener(
    "pointerdown",
    (e) => {
      if (!inCode(e.target)) return;
      covered = false;
      // The click toggles the lines, without selecting a name beside it.
      if (onMark(e)) return;
      if (e.shiftKey && selection?.pendingSide) return;
      const anchor = e.shiftKey && e.detail < 2 ? selection?.anchor : undefined;
      if (!beginCodePress(e)) return;
      if (e.metaKey || e.ctrlKey) {
        pinned = false;
        e.preventDefault();
        pointer = pointerAt(e);
        point(e.clientX, e.clientY);
        if (at(e.clientX, e.clientY)) {
          options.follow();
        }
        return;
      }
      const p = at(e.clientX, e.clientY, anchor?.side, true);
      if (!p) return;
      pinned = false;
      blank = false;
      e.preventDefault();
      focus();
      window.getSelection()?.removeAllRanges();
      host.setPointerCapture(e.pointerId);
      active = p.row;
      side = p.side;
      column = p.column;
      pressed = p;
      handed = undefined;
      pointer = pointerAt(e);
      pressedAt = pointer;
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
      mark(selection);
      announce();
    },
    { signal },
  );
  host.addEventListener(
    "dblclick",
    (e) => {
      if (!inCode(e.target)) return;
      const p = at(e.clientX, e.clientY);
      if (p) {
        selection = word(p, rows.data.get(p.row)?.[p.side]?.text ?? "");
        mark(selection);
        markName();
      }
    },
    { signal },
  );
  host.addEventListener(
    "pointermove",
    (e) => {
      if (!inCode(e.target)) return;
      covered = false;
      pointer = e.pointerType === "mouse" && mouse ? mouse : pointerAt(e);
      if (
        pinned &&
        origin &&
        Math.hypot(pointer.x - origin.x, pointer.y - origin.y) <= 4
      )
        return;
      pinned = fromClick = false;
      if (handed) handed = { ...handed, marked: false };
      point(e.clientX, e.clientY, true);
    },
    { signal },
  );
  host.addEventListener(
    "lostpointercapture",
    () => {
      if (!drag) return;
      drag = undefined;
      cancelAnimationFrame(frame);
      if (pointer) point(pointer.x, pointer.y);
    },
    { signal },
  );
  // Moving by row keeps the pane in split view. In unified view the new
  // row chooses its side, even after a marker pinned a particular copy.
  function moveToRow(row: number) {
    jump(row, split ? side : undefined, 1, "step");
  }
  // The keys start from a line that was clicked, until the mouse moves on. A
  // clicked name and marked text stay while they scroll.
  function startAtClick() {
    if (pinned || !pressed || !visible(pressed.row)) return;
    if (selection && highlighted(selection)) return;
    if (!pointer || !pressedAt) return;
    if (Math.hypot(pointer.x - pressedAt.x, pointer.y - pressedAt.y) > 4)
      return;
    ({ row: active, side, column } = pressed);
    pinned = "jump";
    origin = pointer;
    fromClick = true;
  }
  function moveLine(direction: number, extend: boolean) {
    startAtClick();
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
      near = fromClick;
      jump(row, which, 1, "extend");
    } else {
      near = fromClick;
      moveToRow(row);
    }
    near = false;
  }
  // Marks the name that the keys went to.
  function shadeName() {
    const cell = rows.data.get(active)?.[side];
    if (!cell) return;
    const start = { row: active, side, column };
    const link = rows.links.at(side, cell.line, column);
    mark({
      anchor: start,
      focus: link
        ? { ...start, column: link.columns[1] + 1 }
        : word(start, cell.text).focus,
      whole: false,
    });
  }
  function moveName(direction: number) {
    startAtClick();
    if (!pinned) {
      across.by(side, direction * 40);
      return;
    }
    const cell = rows.data.get(active)?.[side];
    const toward = direction > 0 ? "head" : "base";
    // Whether text of the active line is out of view in this direction.
    const cut = (first?: number, end?: number) => {
      const line = lines.get(active);
      const ink =
        line &&
        cell &&
        sourceRange(line, side, cell.text, first, end)?.getBoundingClientRect();
      const edge = ink?.[direction > 0 ? "right" : "left"];
      return (
        !wrap && !!edge && across.beyond(side, Math.round(edge)) * direction > 0
      );
    };
    const pan = () => across.by(side, direction * 40);
    if (split && (!cell || (side !== toward && column === 1))) {
      if (!cut() || !pan()) jump(active, toward);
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
    // Scroll until the next name is in view, and on past the last one.
    if ((!found || cut(found, found + 1)) && pan()) return;
    if (found !== undefined) {
      openingScroll = undefined;
      afterJump = options.beginJump();
      destination = undefined;
      column = found;
      const start = { row: active, side, column };
      revealAcross();
      allowHint(start);
      nameTarget = true;
      selection = undefined;
      announce();
      shadeName();
    } else if (split) jump(active, direction > 0 ? "head" : "base");
  }
  function commands(): Command[] {
    const copied = copyTarget();
    const pageSize = () =>
      Math.max(1, Math.floor(host.clientHeight / heights.line) - 1);
    function pageBy(direction: number) {
      const rows = direction * pageSize();
      // A drag can leave the active row far behind the visible page.
      if (!visible(active)) host.scrollBy(0, rows * heights.line);
      else moveToRow(active + rows);
    }
    return [
      { id: "move_up", run: () => moveLine(-1, false) },
      { id: "move_down", run: () => moveLine(1, false) },
      {
        id: "move_left",
        run: () => moveName(-1),
      },
      {
        id: "move_right",
        run: () => moveName(1),
      },
      {
        id: "select_up",
        run: () => moveLine(-1, true),
      },
      {
        id: "select_down",
        run: () => moveLine(1, true),
      },
      {
        id: "select_start",
        run: () => jump(0, side, 1, "extend"),
      },
      {
        id: "select_end",
        run: () => jump(total - 1, side, 1, "extend"),
      },
      {
        id: "select_page_up",
        run: () => jump(active - pageSize(), side, 1, "extend"),
      },
      {
        id: "select_page_down",
        run: () => jump(active + pageSize(), side, 1, "extend"),
      },
      { id: "first_line", run: () => moveToRow(0) },
      { id: "last_line", run: () => moveToRow(total - 1) },
      {
        id: "page_up",
        run: () => pageBy(-1),
      },
      {
        id: "page_down",
        run: () => pageBy(1),
      },
      {
        id: "select_all",
        run: () => {
          selectLines({ row: 0, side, column: 1 }, total - 1);
          mark(selection);
          tell();
        },
      },
      {
        id: "removed_lines",
        enabled: visible(active) && rows.runs(active).length > 0,
        run: () => toggleRemoved(active),
      },
      {
        id: "copy",
        enabled: !!copied?.selection,
        run: () => {
          if (copied?.selection) copy(rows, copied.selection, options.fail);
        },
      },
      {
        id: "clear_selection",
        enabled: !!selection,
        run: () => {
          selection = undefined;
          if (pinned && !split) pinned = "change";
          announce();
          mark();
        },
      },
      ...(split
        ? ["head", "base"].map((which) => ({
            id: `${which as Side}_side` as const,
            run: () => jump(active, which as Side),
          }))
        : []),
    ];
  }
  host.addEventListener(
    "copy",
    (e) => {
      const selection = copyTarget()?.selection;
      if (selection && inCode(e.target)) {
        e.preventDefault();
        copy(rows, selection, options.fail);
      }
    },
    { signal },
  );
  function size() {
    pin(block, "height", heights.top(total));
    rail.draw();
  }
  size();
  watchEnd(block, () => heights.top(total), options.cut, signal);
  const placed = options.position?.offset !== undefined;
  // Find can open or close while the file opens. The code moves by its height
  // then, as an open file does.
  const barGrew = findBar() - (options.position?.findBar ?? findBar());
  // A different base can insert or remove an entire hunk above the
  // visible target, even when both views show a comparison.
  function openingTop() {
    const shift = placed ? barGrew : 0;
    if (restored?.offset !== undefined)
      return heights.top(active) + restored.offset + shift;
    const start = heights.top(restored ? active : options.start);
    const { side: of, last: to } = options.range ?? {};
    const last = restored
      ? Math.max(active, (of && to && rows.loaded(of, to)) || 0)
      : options.snippet?.last;
    if (last === undefined)
      return start + (options.position?.offset ?? 0) + shift;
    return standing(restored ? active : options.start, last);
  }
  // A short file needs room to move up behind the Find bar. Changes only gives
  // it just when Find opens, so that a change does not go out of view.
  if (placed && findBar() && (barGrew > 0 || !rows.input.changes_only))
    block.style.minHeight = `calc(100% + ${Math.min(findBar(), openingTop())}px)`;
  host.scrollTop = openingTop();
  // A saved offset can hit the same provisional file edge as a new
  // snippet. Reapply it once the surrounding rows have been measured.
  if (wrap && (options.snippet || restored)) openingScroll = host.scrollTop;
  draw();
  if (!wrap && (placed || options.snippet || restored)) {
    // The first draw can add a sideways scroll bar. The place is for the height that
    // is left, and nothing moved.
    height = host.clientHeight;
    const before = host.scrollTop;
    host.scrollTop = openingTop();
    if (host.scrollTop !== before) draw();
  }
  opened = {
    top: host.scrollTop,
    short: placed ? Math.max(-1, openingTop() - host.scrollTop) : 0,
  };
  // The last layout marked another line in the place of this one.
  if (click?.hidden && click.marked && pressed && visible(pressed.row)) {
    ({ row: active, side, column } = pressed);
    announce();
  }
  if (
    restored?.lastColumn !== undefined &&
    options.position?.offset === undefined
  )
    revealDestination();
  // The links of a side that is not shown are not asked for.
  const none = { ...page.head, lines: 0 };
  const { layout: shown } = rows.input;
  rows.links.watch(
    rows.input,
    shown === "head"
      ? { ...page, base: none }
      : shown === "base"
        ? { ...page, head: none }
        : page,
    () => {
      markName();
      const cell = rows.data.get(active)?.[side];
      if (cell) tell(cell.line, side);
    },
    signal,
    options.fail,
  );
  colour();
  window.addEventListener(
    "blur",
    () => {
      dismiss();
      options.moved();
    },
    { signal },
  );
  window.addEventListener(
    "focus",
    () => {
      if (
        pointer &&
        !pinned &&
        !drag &&
        inCode(document.elementFromPoint(pointer.x, pointer.y))
      )
        point(pointer.x, pointer.y, true);
    },
    { signal },
  );
  // Below the last line no row shows. Tab brings the keyboard one.
  host.addEventListener(
    "focus",
    () => {
      if (!blank || !host.matches(":focus-visible")) return;
      blank = false;
      pinned = "jump";
      origin = pointer;
      announce();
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
        options.moved();
      }
    },
    { signal },
  );
  // The second pane opens, closes, moves or changes size. The line that is read
  // keeps its height, or comes up as far as it needs to stay in view. A pane that
  // moves takes its line along, as far down as it was for the height of the pane.
  function beside() {
    // A scroll that is not drawn yet counts, unless the browser moved the code up
    // for a taller pane.
    const drawn = host.scrollTop;
    const end = host.scrollHeight - host.clientHeight;
    if (drawn > drawnTop || drawn < end - 1) drawnTop = drawn;
    const inView = (row: number) =>
      heights.top(row + 1) > drawnTop && heights.top(row) < drawnTop + height;
    const chosen = selection?.clicked && selection.anchor.row;
    // The pointer crosses other lines of the pane on its way to a button.
    const opened = second && range && followsMouse() && range.first - 1;
    const last = kept?.to === drawnTop ? kept : undefined;
    const row =
      typeof chosen === "number" && inView(chosen)
        ? chosen
        : typeof opened === "number" && inView(opened)
          ? opened
          : inView(active)
            ? active
            : (last?.read ?? heights.row(drawnTop));
    // Back where it was, another line that the reader went to since starts anew.
    const start =
      last && (last.read === row || !last.there) ? last : noted(row);
    edge = host.getBoundingClientRect().top;
    wasAt = paneAt();
    const pane = host.clientHeight;
    // As it was, also in width: a wrapped line can need more rows than before.
    const back =
      wasAt === start.place &&
      pane === start.height &&
      host.clientWidth === start.width;
    const y =
      wasAt !== start.place
        ? Math.max(0, (start.y * pane) / start.height)
        : // In a narrower window the note gets a row above, as the pane moves below.
          start.y + (second ? 0 : start.edge - edge);
    if (height !== pane) hint.clear();
    height = pane;
    const resized =
      width !== host.clientWidth || leftWidth !== track.clientWidth;
    let rewrap = wrap && resized;
    if (resized) {
      width = host.clientWidth;
      leftWidth = track.clientWidth;
      for (const [i, node] of lines) {
        const data = rows.data.get(i);
        if (data)
          hits.set(i, rowHit(node, data, i, split, counted, heights.line));
      }
      hint.layoutChanged();
    }
    rail.draw();
    // Wrapped lines get their new heights as they are drawn, around the first line.
    // Those that come into view then can move it once more. Another line that the
    // reader went to since only has to be in view.
    function keep() {
      const [top, bottom] = [heights.top(row), heights.top(row + 1)];
      let to = heights.top(start.row) - y;
      if (!back && bottom <= to) to = top;
      else if (!back && (row === start.row || top >= to + pane))
        to = Math.max(to, Math.min(top, bottom - pane));
      host.scrollTop = to;
    }
    // At the same width they have their heights. Scroll first, so that no line is
    // drawn for a place that is left at once.
    if (!rewrap) keep();
    for (let i = 0, was = Number.NaN; i < 5 && was !== host.scrollTop; i++) {
      was = host.scrollTop;
      if (rewrap) draw(start.row, 0, { into: 0, y });
      else if (wrap) draw();
      rewrap = false;
      keep();
    }
    draw();
    start.read = row;
    start.to = host.scrollTop;
    // The end of the file can keep it off.
    const off = heights.top(start.row) - y - start.to;
    start.there = back && Math.abs(off) < 1;
    kept = start;
  }
  function steady() {
    return (
      host.clientHeight &&
      scale === devicePixelRatio &&
      lineHeight(host) === heights.line &&
      document.querySelector(".panes[data-steady]")
    );
  }
  function layout(fontChanged = false) {
    if (!fontChanged && steady()) return beside();
    let readingRow: number | undefined;
    if (scale !== devicePixelRatio) requestAnimationFrame(refreshPointer);
    const line = lineHeight(host);
    if (fontChanged) counted = !wrap && !ownRules() && letter(host).fixed;
    const was = edge;
    edge = host.getBoundingClientRect().top;
    let pinnedOffset = 0;
    let place: { into: number; y: number } | undefined;
    const movedSplit = split && wrap && leftWidth !== track.clientWidth;
    leftWidth = track.clientWidth;
    const resized = width !== host.clientWidth || line !== heights.line;
    // Divider drags only change widths. Reuse mounted rows and remeasure
    // them as for a split move, keeping the top row even in keyboard mode.
    const dragging =
      !fontChanged &&
      line === heights.line &&
      document.querySelector(".divider[data-dragging]");
    if (dragging) width = host.clientWidth;
    // The lines get other heights, or the pane another place on the screen, as when
    // the bar of an agent goes. The code does not have to scroll for that.
    if (resized || fontChanged || movedSplit || edge !== was) kept = undefined;
    if (resized && !dragging) {
      width = host.clientWidth;
      laidOut = devicePixelRatio;
      const looking =
        wrap &&
        !fontChanged &&
        followsMouse() &&
        reading &&
        sameSpot(reading.at)
          ? readingY()
          : undefined;
      // Ignore the sliver of the previous row left by fractional scroll
      // rounding. Reuse the same row when measuring the new wrapped heights.
      const delta = pointer
        ? pointer.y - (fontChanged ? was : edge)
        : fontChanged
          ? heights.line / 2
          : 0;
      const staying =
        !followsMouse() || (fontChanged && pinned && visible(active));
      const index =
        looking !== undefined && reading
          ? reading.row
          : staying
            ? active
            : heights.row(host.scrollTop + delta);
      let offset = host.scrollTop - heights.top(index);
      // Keep the pointer as far down the same row, in its new height.
      const under = fontChanged && pointer && !staying ? pointer.y - edge : 0;
      if (under) offset = ((offset + delta) * line) / heights.line - under;
      // The new heights are estimates until draw measures the wrapped rows,
      // so a row found from them is not the one the reader was looking at.
      // Keep this row where it was, or under the mouse.
      if (fontChanged || wrap) readingRow = index;
      if (wrap)
        place =
          looking !== undefined && reading
            ? { into: reading.into, y: looking }
            : { into: offset + under, y: under };
      heights = new Heights(total, line, wrap);
      block.replaceChildren();
      lines.clear();
      hits.clear();
      size();
      // A partly scrolled keyboard target may be many lines tall. Until
      // draw measures it, any offset past the first line hits another row.
      if (wrap && !followsMouse() && offset > 0) pinnedOffset = offset;
      host.scrollTop =
        heights.top(index) +
        (place ? place.into - place.y : offset) -
        pinnedOffset;
    } else if (fontChanged || movedSplit || (dragging && wrap)) {
      // A row of buttons above may have wrapped.
      if (fontChanged && pointer) host.scrollTop += edge - was;
      // Keep measured heights as estimates until draw remeasures each
      // wrapped row. Resetting to one line per row would clamp scrollTop
      // before we could restore the reading position near the end.
      if (wrap) {
        const y = host.scrollTop;
        const delta = pointer
          ? pointer.y - host.getBoundingClientRect().top
          : heights.line / 2;
        if (dragging) {
          readingRow = heights.row(y);
          place = { into: y - heights.top(readingRow), y: 0 };
        } else {
          const under = fontChanged && pointer && !pinned;
          readingRow =
            !under && y > 0 && y + height >= heights.top(total) - 1
              ? total
              : pinned && visible(active)
                ? active
                : heights.row(y + delta);
          // It can end above the pointer when its text needs fewer lines.
          if (under) {
            place = { into: y + delta - heights.top(readingRow), y: delta };
            rail.leaveEnd();
          }
        }
      }
      // The scroll container may have the same dimensions even when
      // glyph advances change. Rebuild hit geometry without moving rows.
      for (const [i, node] of lines) {
        const row = rows.data.get(i);
        if (row)
          hits.set(i, rowHit(node, row, i, split, counted, heights.line));
      }
      hint.layoutChanged();
    }
    if ((resized && !dragging) || fontChanged) across.reset();
    // A divider move changes wrapping but not the overview's dimensions.
    if (!movedSplit || resized || height !== host.clientHeight) rail.draw();
    draw(readingRow, pinnedOffset, place);
  }
  const observer = new ResizeObserver(() => layout());
  observer.observe(host);
  if (split && wrap) observer.observe(track);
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
      inCode(document.elementFromPoint(pointer.x, pointer.y))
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
    restoreName(which, line, first) {
      const row = rows.loaded(which, line);
      if (row === undefined || !visible(row) || !lines.has(row) || drag)
        return false;
      active = row;
      side = which;
      column = first;
      blank = false;
      announce();
      hint.show(target(), false);
      return true;
    },
    takePreview(column) {
      const preview = hint.take(target(), column);
      dismiss(true);
      return preview;
    },
    holdPreview(sources) {
      held = sources;
    },
    rect,
    destination() {
      if (pinned) goneTo();
      return went;
    },
    across: (side) => Math.round(across.left(side)),
    lineAt(source) {
      const row = rowOf(source);
      if (row === undefined) return;
      return { top: heights.top(row), bottom: heights.top(row + 1) };
    },
    nameRect(source) {
      const row = rowOf(source);
      if (row === undefined) return;
      const { side: which, columns } = source;
      const node = lines.get(row);
      const cell = rows.data.get(row)?.[which];
      const range =
        node &&
        cell &&
        sourceRange(node, which, cell.text, columns[0], columns[1] + 1);
      const ink = range && visibleInk(host, range);
      if (ink?.height) return ink.width ? ink : undefined;
      const box = host.getBoundingClientRect();
      const top = box.top + heights.top(row) - host.scrollTop;
      return new DOMRect(box.left, top, 0, heights.line);
    },
    inView(which, first, last = first) {
      const top = rows.loaded(which, first);
      const end = rows.loaded(which, last);
      if (top === undefined || end === undefined) return;
      const past = host.scrollTop - heights.top(top);
      const bottom = host.scrollTop + host.clientHeight;
      if (past <= 0 && heights.top(end + 1) <= bottom) return past;
    },
    revealBetween,
    commands,
    signatureDelay: hint.setDelay,
    markers: markers.update,
    oldLines: markers.oldLines,
    ranges(next, current) {
      listed = next;
      range = current;
      for (const [i, node] of lines) {
        const row = rows.data.get(i);
        if (row) paintRanges(node, row, i, rowLayout, listed, range);
      }
      rail.draw(next);
    },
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
    marked,
    marks: () => !!selection && !selection.clicked,
    landing() {
      if (pinned && visible(active) && !lines.has(active))
        return rows.ensure(active, active + 1).then(() => {
          if (!signal.aborted) draw();
        });
    },
    commandTarget,
    clearMark,
    referenceSelection() {
      const selection = marked();
      if (selection) return { selection, highlighted: true };
      const row = visible(active) ? active : heights.row(host.scrollTop);
      const data = rows.data.get(row);
      const point: Point = {
        row,
        side:
          row === active && data?.[side] ? side : data?.head ? "head" : "base",
        column: 1,
      };
      return {
        selection: { anchor: point, focus: point, whole: true },
        highlighted: false,
      };
    },
    position,
    seen,
    carried,
    open,
    context,
    change,
    destroy() {
      hint.clear();
      find.clear();
      controller.abort();
      observer.disconnect();
      cancelAnimationFrame(frame);
      CSS.highlights.delete(own("selection"));
      host.removeAttribute("aria-activedescendant");
      block.remove();
      marks.replaceChildren();
    },
  };
}
