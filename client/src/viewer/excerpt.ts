import type { Interval, Side } from "../api";
import { closesCard } from "../commands";
import { rangeAnchor } from "../comments/model";
import { rowHit } from "./geometry";
import { hover } from "./hover";
import { element, highlight, lineHeight, mostRows, watchEnd } from "./paint";
import { answered, colouring, type Page, type Rows } from "./rows";
import { codeRange, writeClipboard } from "./selection";
import { uncovered } from "./sideways";
import { type Point, rangeText } from "./target";

interface Options {
  side: Side;
  // The definition, and the columns of its name.
  line: number;
  columns?: Interval;
  // Whether the line has marked text, or the name a list of its own.
  marked: (line: HTMLElement) => boolean;
  listed: (line: number, column: number) => boolean;
  fail: (e: unknown) => void;
  // The end of the lines is past what the browser draws, or shows again.
  cut: (cut: boolean) => void;
  signal: AbortSignal;
}

// One side of a file in a scroller of its own, for Peek. Lines are counted from
// 1 and none wraps, so a line's number gives its place. The browser selects the
// text, so the lines where a selection starts and ends stay in the page.
export function renderExcerpt(
  host: HTMLElement,
  rows: Rows,
  page: Page,
  options: Options,
) {
  const { side, line, columns, signal, fail } = options;
  const total = page[side].lines;
  const path = side === "base" ? (page.previous ?? page.path) : page.path;
  const lines = new Map<number, HTMLElement>();
  const hits = new Map<number, ReturnType<typeof rowHit>>();
  const hint = hover(rows, lines, "follow-peek");
  const block = element("div", "excerptLines");
  let height = lineHeight(host);
  let pointed: Point | undefined;
  // The first and last line that were in view since a press began.
  let pressed: Interval | undefined;
  let loading = false;
  host.prepend(block);

  const lineOf = (node: Node | null) => {
    const at = node instanceof Element ? node : node?.parentElement;
    const found = at?.closest<HTMLElement>("[data-line]");
    return found && block.contains(found) ? found : undefined;
  };
  // The start of a line stands for the end of the one before it.
  function chosen() {
    const text = getSelection();
    const ends = [text?.anchorNode, text?.focusNode].flatMap((node) => {
      const n = Number(lineOf(node ?? null)?.dataset.line);
      return n ? [n - 1, n] : [];
    });
    return new Set(ends.concat(pressed ?? []));
  }

  function paint(n: number) {
    const row = rows.at(side, n);
    const cell = row?.[side];
    if (!row || !cell) return;
    const node = element("div", n === line ? "definition" : "");
    node.dataset.line = String(n);
    // Find reports an unchanged line once, on the head side.
    if (side === "base" && row.head && !row.changed)
      node.dataset.head = String(row.head.line);
    const code = document.createElement("code");
    highlight(code, cell.text, cell.tokens);
    const number = element("span", "");
    number.dataset.number = String(n);
    node.append(number, code);
    lines.set(n, node);
    hits.set(n, rowHit(node, row, n, false, false, height));
    return node;
  }
  // The browser follows a drag out of Peek only from lines in the normal flow.
  // So each leaves room for the ones that are not in the page before it.
  function place() {
    let before = 0;
    for (const node of block.children as HTMLCollectionOf<HTMLElement>) {
      const n = Number(node.dataset.line);
      const room = n - before - 1;
      node.style.marginTop = room ? `${room * height}px` : "";
      before = n;
    }
  }

  function load(n: number) {
    loading = true;
    answered(() => rows.destination(side, n), signal, fail).then((there) => {
      loading = false;
      if (!there || !rows.at(side, n)) return;
      draw();
      colour();
    });
  }

  function draw() {
    const first = Math.max(1, Math.floor(host.scrollTop / height) - 10);
    const shown = Math.min(mostRows, Math.ceil(host.clientHeight / height));
    const last = Math.min(total, first + shown + 20);
    const keep = chosen();
    for (const [n, node] of lines) {
      if ((n >= first && n <= last) || keep.has(n)) continue;
      node.remove();
      lines.delete(n);
      hits.delete(n);
    }
    // Selecting and copying need the lines in their order.
    let next =
      [...block.children].find(
        (node) => Number((node as HTMLElement).dataset.line) > last,
      ) ?? null;
    let missing = 0;
    let added = false;
    for (let n = last; n >= first; n--) {
      let node = lines.get(n);
      if (!node) {
        node = paint(n);
        if (!node) {
          missing = n;
          continue;
        }
        block.insertBefore(node, next);
        added = true;
      }
      next = node;
    }
    place();
    if (added) host.dispatchEvent(new Event("rvw-rows"));
    if (loading || !total) return;
    missing ||=
      [last + 192, first - 192]
        .map((n) => Math.max(1, Math.min(total, n)))
        .find((n) => !rows.at(side, n)) ?? 0;
    if (missing) load(missing);
  }

  const colour = colouring(rows, signal, (page) => {
    // Painting a line again would lose the selection in it.
    const keep = chosen();
    for (const row of page.rows) {
      const cell = row[side];
      const node = cell && lines.get(cell.line);
      if (!node || keep.has(cell.line)) continue;
      node.remove();
      lines.delete(cell.line);
    }
    hint.clear();
    draw();
    show();
  });

  function show() {
    const node = pointed && lines.get(pointed.row);
    const cell = pointed && rows.at(side, pointed.row)?.[side];
    if (!pointed || !node || !cell || options.marked(node)) hint.clear();
    else
      hint.show(
        { ...pointed, cell, path },
        !options.listed(pointed.row, pointed.column),
      );
  }
  function leave() {
    pointed = undefined;
    hint.clear();
  }

  // A new size of the text keeps the first line in view.
  function layout() {
    const was = height;
    height = lineHeight(host);
    if (was !== height) {
      const top = (host.scrollTop * height) / was;
      leave();
      for (const [n, node] of lines) {
        const row = rows.at(side, n);
        if (row) hits.set(n, rowHit(node, row, n, false, false, height));
      }
      block.style.height = `${total * height}px`;
      host.scrollTop = top;
    }
    draw();
  }

  const digits = Math.max(3, String(total).length);
  const tab = Number.parseInt(getComputedStyle(host).tabSize, 10) - 1;
  host.style.setProperty("--digits", String(digits));
  host.style.setProperty(
    "--widest",
    `${page.marks?.columns[side][tab] ?? 0}ch`,
  );
  block.style.height = `${total * height}px`;
  watchEnd(block, () => total * height, options.cut, signal);
  // The lines above the definition often are its comment.
  const over = Math.floor(host.clientHeight / height / 4);
  host.scrollTop = (line - 1 - over) * height;
  draw();
  const code = lines.get(line)?.querySelector("code");
  const text = rows.at(side, line)?.[side]?.text;
  if (code && text && columns) {
    // The definition can start or end beyond the pane.
    const { left } = host.getBoundingClientRect();
    host.scrollLeft = uncovered(
      host.scrollLeft,
      codeRange(code, text, columns[0], columns[1] + 1).getBoundingClientRect(),
      {
        left: left + (code.previousElementSibling?.clientWidth ?? 0),
        right: left + host.clientWidth,
      },
    );
  }

  const observer = new ResizeObserver(layout);
  observer.observe(host);
  signal.addEventListener("abort", () => {
    observer.disconnect();
    hint.clear();
  });
  document.addEventListener("rvw-font", layout, { signal });
  host.addEventListener(
    "scroll",
    () => {
      leave();
      follow();
      draw();
    },
    { signal },
  );
  host.addEventListener(
    "pointermove",
    (e) => {
      const n = Number(lineOf(e.target as Element)?.dataset.line);
      pointed = e.buttons
        ? undefined
        : hits.get(n)?.(e.clientX, e.clientY, side, false);
      show();
    },
    { signal },
  );
  host.addEventListener("pointerdown", leave, { signal });
  host.addEventListener("pointerleave", leave, { signal });
  window.addEventListener("blur", leave, { signal });
  document.addEventListener(
    "keydown",
    (e) => {
      closesCard(e, hint.shown());
      // Holding Ctrl or Cmd to follow a name leaves its card open.
      if (!["Control", "Meta", "Alt", "Shift"].includes(e.key)) leave();
      settle();
    },
    { capture: true, signal },
  );
  function inView(): Interval {
    const { top } = host.getBoundingClientRect();
    const start = block.getBoundingClientRect().top;
    const at = (y: number) =>
      Math.max(1, Math.min(total, Math.ceil((y - start) / height)));
    return [at(top + 1), at(top + host.clientHeight - 1)];
  }
  // Near an edge the browser scrolls Peek during a drag.
  function follow() {
    if (!pressed) return;
    const [first, last] = inView();
    pressed = [Math.min(first, pressed[0]), Math.max(last, pressed[1])];
  }
  // The page has some lines beyond those in view, and other ones after a
  // scroll. What is marked from or to a place outside Peek would take them too,
  // so it starts and ends at the edges that were seen.
  function settle() {
    const text = getSelection();
    if (!text?.rangeCount || text.isCollapsed) return;
    const { anchorNode, anchorOffset, focusNode, focusOffset } = text;
    const range = text.getRangeAt(0);
    // Text beside the code is left alone.
    if (!anchorNode || !focusNode || !range.intersectsNode(block)) return;
    if (lineOf(anchorNode) && lineOf(focusNode)) return;
    // Select all has no press, and takes the rest of the page too.
    if (!pressed && !lineOf(anchorNode) && !lineOf(focusNode)) return;
    const down =
      range.startContainer === anchorNode && range.startOffset === anchorOffset;
    function end(
      node: Node,
      offset: number,
      [first, last]: Interval,
      start: boolean,
    ): [Node, number] | undefined {
      if (lineOf(node)) return [node, offset];
      const code = lines.get(start ? first : last)?.querySelector("code");
      return code ? [code, start ? 0 : code.childNodes.length] : undefined;
    }
    follow();
    const view = inView();
    const anchor = end(anchorNode, anchorOffset, pressed ?? view, down);
    const focus = end(focusNode, focusOffset, view, !down);
    if (!anchor || !focus) return;
    const seen = document.createRange();
    seen.setStart(...(down ? anchor : focus));
    // This moves the start too if it comes after the end.
    seen.setEnd(...(down ? focus : anchor));
    if (seen.toString()) text.setBaseAndExtent(...anchor, ...focus);
    else if (!lineOf(anchorNode)) {
      // None of the marked code was in view.
      const at = [...host.childNodes].indexOf(block);
      text.extend(host, down ? at : at + 1);
    }
  }
  document.addEventListener(
    "pointerdown",
    (e) => {
      pressed = e.shiftKey || e.button ? undefined : inView();
    },
    { capture: true, signal },
  );
  document.addEventListener(
    "pointerup",
    () => {
      settle();
      pressed = undefined;
    },
    { signal },
  );
  // Of several lines the browser would copy only those in the page.
  document.addEventListener(
    "copy",
    (e) => {
      if ((e.target as Element).matches?.("input,textarea")) return;
      settle();
      const text = getSelection();
      if (!text?.rangeCount) return;
      const range = text.getRangeAt(0);
      const start = lineOf(range.startContainer);
      const end = lineOf(range.endContainer);
      if (!start || !end || start === end) return;
      e.preventDefault();
      writeClipboard(marked(range)).catch(fail);
    },
    { signal },
  );
  async function marked(range: Range) {
    const { lines, columns } = rangeAnchor(range) ?? {};
    if (!lines || !columns) return "";
    const start = rows.loaded(side, lines[0]) ?? 0;
    const end = rows.loaded(side, lines[1]) ?? 0;
    const last = rows.at(side, lines[1])?.[side]?.text ?? "";
    const ending = columns[1] > [...last].length;
    return rangeText(rows, { side, lines, columns, start, end, ending });
  }
  // Nothing of the other side is shown, so its links are not asked for.
  const other = side === "base" ? "head" : "base";
  const own = { ...page, [other]: { ...page[other], lines: 0 } };
  rows.links.watch(rows.input, own, show, signal, fail);
  colour();
  return { setDelay: hint.setDelay };
}
