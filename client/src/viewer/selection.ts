import {
  type Interval,
  type Revision,
  request,
  type Side,
  type View,
} from "../api";
import { loadView } from "../explore";
import type { Peeked } from "../Follow";
import { Rows } from "./rows";
import {
  coveredRows,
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
    line.querySelector(`:scope > code, [data-side=${side}] code`) ??
    (line.childElementCount === 1 ? line.querySelector("code") : null);
  if (code) return codeRange(code, text, first, end);
}
export function codeRange(
  code: Element,
  text: string,
  first?: number,
  end?: number,
) {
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

// A drag can leave the pane or end in its gutter. Intersect the ordered
// browser range with source text only, ignoring headers and row numbers.
function selectedLines(root: Element, selector: string): Interval | undefined {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const nodes = document.createTreeWalker(
    root,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
    {
      acceptNode(node) {
        if (!range.intersectsNode(node)) return NodeFilter.FILTER_REJECT;
        return node instanceof Text
          ? NodeFilter.FILTER_ACCEPT
          : NodeFilter.FILTER_SKIP;
      },
    },
  );
  const blocks: HTMLElement[] = [];
  let endOffset = 0;
  for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
    const length = node.textContent?.length ?? 0;
    if (
      !length ||
      (node === range.startContainer && range.startOffset === length)
    )
      continue;
    const block = node.parentElement?.closest<HTMLElement>(selector);
    if (!block) continue;
    blocks.push(block.closest<HTMLElement>("[data-line]") ?? block);
    endOffset = node === range.endContainer ? range.endOffset : length;
  }
  const [start, end] = coveredRows(0, blocks.length - 1, endOffset);
  if (end < start) throw Error("No source lines selected in this pane.");
  const first = blocks[start].dataset;
  const last = blocks[end].dataset;
  return [
    Number(first.line ?? first.lines?.split("-")[0]),
    Number(last.line ?? last.lines?.split("-")[1]),
  ];
}

type Marked = ReturnType<Viewer["referenceSelection"]>;

// The line that the pointer was moved to in Peek. A command for a line acts on
// it, unless code is marked in the reader.
export function peekLine(source?: Marked, peeked?: Peeked) {
  if (!peeked?.pointed || source?.highlighted) return;
  const row = document.querySelector<HTMLElement>(".peek [data-line]:hover");
  const { path, side } = row?.closest<HTMLElement>(".peek")?.dataset ?? {};
  const line = Number(row?.dataset.line);
  if (!line || !path) return;
  return { path, side: side as Side, lines: [line, line] as Interval };
}

async function sourceRangeForCopy(
  rows: Rows,
  source?: Marked,
  documentLine?: () => number | undefined,
  peeked?: Peeked,
) {
  const peek = document.querySelector<HTMLElement>(".peek");
  const selected =
    peek && source?.peek && selectedLines(peek, "[data-line] > code");
  if (selected)
    return {
      path: peek.dataset.path as string,
      side: peek.dataset.side as Side,
      lines: selected,
      at: peeked?.snapshot,
    };
  const pointed = peekLine(source, peeked);
  if (pointed) return { ...pointed, at: peeked?.snapshot };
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
  source?: Marked,
  documentLine?: () => number | undefined,
  peeked?: Peeked,
) {
  const range = await sourceRangeForCopy(rows, source, documentLine, peeked);
  const at = "at" in range ? range.at : undefined;
  if (at) {
    const { view, shot } = await loadView(at);
    payload = (shot ?? view).revision.payload;
    root = shot?.repo ?? view.entry?.review.scope ?? root;
  }
  const {
    side,
    path,
    lines: [first, last],
  } = range;
  const { review_id, revision, base_revision, exploration_id } =
    at ?? rows.input;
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
      review_id,
      revision,
      base_revision,
      exploration_id,
      path,
      layout: "unified",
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

// The name around a UTF-16 offset, if the offset touches one. A name is
// what Whole word treats as one: word characters (as the server's regex
// \w) and `$`, which in a shell only reads the name after it. A custom property
// is one name with its dashes, where styles are written. Where scripts are too, only
// before a colon, in var() or in quotes, as `--count` counts down there. A caret
// between characters also touches the name that ends there.
export function wordAt(
  text: string,
  offset: number,
  caret = false,
  language?: string | null,
) {
  const letters = String.raw`\p{Alphabetic}\p{M}\p{Nd}\p{Pc}\p{Join_Control}`;
  const property = `(?<![${letters}-])--[${letters}-]+`;
  const styles = /^(s?css|less)$/.test(language ?? "")
    ? `${property}|`
    : /^(vue|svelte|astro)$/.test(language ?? "")
      ? `(?<=var\\(\\s*|["'\`:])${property}|${property}(?=\\s*:)|`
      : "";
  const name = new RegExp(
    `${styles}[${letters}${language === "shell" ? "" : "$"}]+`,
    "gu",
  );
  for (const match of text.matchAll(name)) {
    const end = match.index + match[0].length;
    if (match.index <= offset && (offset < end || (caret && offset === end)))
      return { word: match[0], index: match.index };
    if (match.index > offset) return;
  }
}
