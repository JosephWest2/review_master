import {
  type Interval,
  type Revision,
  request,
  type Side,
  type View,
} from "../api";
import { Rows } from "./rows";
import {
  type Point,
  rangeText,
  type Selection,
  selectedRange,
  selectedText,
  selectionBounds,
  units,
  type Viewer,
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
  CSS.highlights.set(name, layer);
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
  writeClipboard(selectedText(rows, selection)).catch(fail);
}

export async function writeClipboard(text: Promise<string>) {
  // Give the browser the promise while the user gesture is still active.
  const clipboard = navigator.clipboard;
  return typeof ClipboardItem === "undefined"
    ? text.then((value) => clipboard.writeText(value))
    : clipboard.write([
        new ClipboardItem({
          "text/plain": text.then(
            (value) => new Blob([value], { type: "text/plain" }),
          ),
        }),
      ]);
}

export function fullPath(root: string, path: string) {
  return `${root.replace(/\/$/, "")}/${path}`;
}

// Peek and rendered Markdown use native selections. A Range orders the
// endpoints even when the selection was made from bottom to top.
function selectedLines(root: Element, selector: string): Interval | undefined {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  function edge(node: Node, end: boolean) {
    const el = node instanceof Element ? node : node.parentElement;
    const block = el?.closest<HTMLElement>(selector);
    if (!block || !root.contains(block)) return;
    return Number(
      block.dataset.line ?? block.dataset.lines?.split("-")[end ? 1 : 0],
    );
  }
  const first = edge(range.startContainer, false);
  const last = edge(range.endContainer, true);
  if (first && last) return [first, last];
}

async function sourceRangeForCopy(
  rows: Rows,
  source?: ReturnType<Viewer["referenceSelection"]>,
  documentLine?: () => number | undefined,
) {
  const peek = document.querySelector<HTMLElement>(".peek");
  if (peek) {
    const selected = selectedLines(peek, "[data-line]");
    const line = Number(
      peek.querySelector<HTMLElement>("[data-line]:hover")?.dataset.line,
    );
    const side = peek.dataset.side as Side;
    const path = peek.dataset.path;
    if (path && (selected || (line && !source?.highlighted)))
      return { path, side, lines: selected ?? ([line, line] as Interval) };
  }
  if (source) {
    const range = await selectedRange(rows, source.selection);
    if (!range) throw Error("No source lines selected on this side.");
    const page = await rows.ready;
    const path =
      range.side === "base" ? (page.previous ?? page.path) : page.path;
    return { path, ...range };
  }
  const doc = document.querySelector(".document");
  const lines = doc && selectedLines(doc, "[data-lines]");
  const line = documentLine?.() ?? 1;
  const page = await rows.ready;
  const side: Side = page.after ? "head" : "base";
  return { path: page.path, side, lines: lines || ([line, line] as Interval) };
}

export async function reference(
  root: string,
  payload: Revision["payload"],
  rows: Rows,
  source?: ReturnType<Viewer["referenceSelection"]>,
  documentLine?: () => number | undefined,
) {
  const range = await sourceRangeForCopy(rows, source, documentLine);
  const {
    side,
    path,
    lines: [first, last],
  } = range;
  const { review_id, base_revision, exploration_id } = rows.input;
  let snapshot = payload[side];
  if (side === "base" && base_revision && !exploration_id) {
    const view = await request<View>("get_review", {
      review_id,
      revision: base_revision,
    });
    snapshot = view.revision.payload.head;
  }
  if (!snapshot) throw Error("Cannot identify this snapshot.");
  const location = `${fullPath(root, path)}:${first === last ? first : `${first}-${last}`} @ ${snapshot.commit ?? "WORKTREE"}`;
  const { settings } = await request<{ settings: { value: string }[] }>(
    "get_setting",
    { setting: "viewer.reference_format" },
  );
  if (settings[0].value !== "with_text") return location;
  if (!("start" in range)) {
    rows = new Rows({
      ...rows.input,
      path,
      changes_only: false,
      lines: undefined,
      base_lines: undefined,
      [side === "base" ? "base_lines" : "lines"]: [[first, last]],
    });
    await rows.ready;
  }
  const start = "start" in range ? range.start : await rows.locate(side, first);
  const end = "end" in range ? range.end : await rows.locate(side, last);
  if (start === undefined || end === undefined)
    throw Error("Cannot locate the selected lines.");
  const text = await rangeText(rows, {
    side,
    lines: range.lines,
    start,
    end,
    columns: undefined,
    ending: false,
  });
  return `${location}\n${text}`;
}
