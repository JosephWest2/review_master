import {
  createEffect,
  createMemo,
  createSignal,
  Index,
  type JSX,
  on,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { type Interval, request, type Side } from "./api";
import type { Command } from "./commands";
import { Divider, splitWidth } from "./Divider";
import { drawings, reserve } from "./drawings";
import { Markdown, type MarkdownEvent } from "./Markdown";
import type { Place, Position } from "./navigation";
import { subject } from "./viewer/links";
import { followed, stillShown } from "./viewer/place";
import { renderCode, underNote } from "./viewer/render";
import {
  type Kind,
  type Page,
  type Query,
  type Row,
  Rows,
} from "./viewer/rows";
import type { Pane, Viewer } from "./viewer/target";

const cache = new Map<string, Rows>();
export function refreshIndexes(
  viewers: (Viewer | undefined)[],
  affected: boolean,
) {
  const files = new Set(cache.values());
  for (const viewer of viewers) {
    if (!viewer) continue;
    if (affected) files.add(viewer.rows);
    else files.delete(viewer.rows);
  }
  for (const file of files) file.links.invalidate();
}
export function openRows(input: Query) {
  const key = JSON.stringify(input);
  let rows = cache.get(key);
  if (rows) cache.delete(key);
  else {
    rows = new Rows(input);
    rows.ready.catch(() => {
      if (cache.get(key) === rows) cache.delete(key);
    });
  }
  cache.set(key, rows);
  if (cache.size > 5) cache.delete(cache.keys().next().value ?? "");
  return rows;
}

// Unified comparisons can put rows from the other side in the middle
// of a requested range. Count the intervening rows in its visual height.
function firstSnippet(page: Page, input: Query) {
  const first = page.rows[0];
  if (!first) return;
  const side: "head" | "base" = first.head?.selected ? "head" : "base";
  const start = first[side];
  if (!start?.selected) return;
  const ranges = side === "head" ? input.lines : input.base_lines;
  const requested = ranges?.find(
    ([a, b]) => a <= start.line && start.line <= b,
  );
  if (!requested) return;
  // Marks cover the entire layout, even when a deletion pushes the next
  // requested line beyond the opening page. Adjacent ranges can share a mark.
  let remaining = requested[1] - start.line + 1;
  let last = page.offset;
  for (const [from, to] of page.marks?.[side] ?? []) {
    if (input.changes_only) {
      // Hidden context can skip line numbers. Stop at the next range, or
      // once the snippet already extends beyond the opening page.
      for (let i = from; i <= to; i++) {
        const cell = page.rows[i - page.offset]?.[side];
        if (!cell) return { side, last: i };
        if (cell.line > requested[1]) return { side, last };
        last = i;
        if (cell.line === requested[1]) return { side, last };
      }
    } else {
      last = Math.min(to, from + remaining - 1);
      remaining -= last - from + 1;
      if (!remaining) break;
    }
  }
  return { side, last };
}

export function markdown(path?: string) {
  return /\.(md|markdown|mdown|mkd)$/i.test(path ?? "");
}

// File jumps may request line 1 on an empty side. The server accepts
// that address, but it has no source row to visit or mark.
function existingRanges(input: Query, page: Page) {
  return {
    lines: input.lines?.filter(([, end]) => end <= page.head.lines),
    base_lines: input.base_lines?.filter(([, end]) => end <= page.base.lines),
  };
}

export interface Display {
  ranges: NonNullable<Place["range"]>[];
  current?: Place["range"];
  // Whether this layout leaves out the range the reader is at.
  hidden?: boolean;
  // How many of the item's ranges the file is now too short for.
  gone: number;
  opening?: Row;
  // Whether any of them are old lines that the code shows.
  oldRanges: boolean;
  // Which of them have text that the page of a document lacks, such as HTML.
  leftOut: Interval[];
  document?: {
    // Whether the file has changes in this comparison, which only the source shows.
    changed: boolean;
    side: Side;
    first?: number;
    line: () => number | undefined;
    // Where the reader scrolled to.
    scrolled: () => Place["scrolled"];
    // The line at the top of the pane, wherever the pointer is, and how far it is past
    // that. It is negative for a block that starts further down.
    seen: () => { line: number; offset: number } | undefined;
    shows: (line: number) => boolean;
    focus: () => void;
    commands: () => Command[];
    // Goes to a heading or a footnote, or to the top. False without such a one.
    to: (name?: string) => boolean;
    rows: Rows;
  };
}

// What the footer says of a pane: a line of it, and the side that is pointed at.
export interface Status {
  text: string;
  side?: Side;
  indexed?: boolean;
}

// Whether a Markdown file opens as a page. Without a value it does, unless the page lacks
// the lines that are meant. Automatic leaves the changes of a file to the source.
export type AsPage = boolean | "automatic" | undefined;

export function Code(props: {
  pane: Pane;
  // What goes around it, such as the place for the other pane.
  frame?: (props: { children: JSX.Element }) => JSX.Element;
  children?: JSX.Element;
  place: Place;
  badge?: string;
  // How many comments and notes are on its old lines.
  oldComments: string;
  input: Query | undefined;
  offline: boolean;
  // There is no file to open.
  empty: boolean;
  // How to go on from a file that cannot be read.
  onward: () => string;
  // The name that a file which is not in this version has now, and how to open it.
  renamed: (
    path: string,
  ) => Promise<{ path: string; open: () => void } | undefined>;
  wrap: boolean;
  rendered?: AsPage;
  // Goes to what changed in the document, and to a line of its source.
  toChanges?: () => void;
  toLine?: (side: Side, line: number) => void;
  // How many open discussions a document has, and how to go to the first.
  discussions?: (page: Page) => { count: number; open: () => void };
  viewer: (viewer?: Viewer) => void;
  editorPath: (path?: string) => void;
  openEditor?: () => void;
  openLink: (to: string) => void;
  // Says what a link did not find, until the next one.
  say: (text: string) => void;
  source: (page?: Page) => void;
  report: (status: Status) => void;
  display: (display?: Display) => void;
  expand: (
    kind: Kind,
    runs: Interval[],
    place?: (next: Rows) => Promise<Position | undefined>,
    show?: boolean,
  ) => void;
  takeFocus: () => boolean;
  fail: (error: unknown) => void;
  ready: () => void;
  landed: () => void;
  follow: () => void;
  moved: () => void;
  pressed: () => void;
  beginJump: () => () => void;
}) {
  let track!: HTMLDivElement;
  let host!: HTMLDivElement, marks!: HTMLDivElement;
  let surface!: HTMLDivElement;
  let pointed: HTMLElement | null = null;
  const linesOf = (node: Element) =>
    ((node as HTMLElement).dataset.lines ?? "").split("-").map(Number);
  // The top-level block with this line, or the next one. The footnotes are at the
  // end, wherever their lines are.
  const blockAt = (doc: Element, line: number) =>
    [...doc.querySelectorAll(".md-footnotes > li")].find((note) => {
      const [first, last] = linesOf(note);
      return first <= line && line <= last;
    })?.parentElement ??
    [...(doc.querySelector("article")?.children ?? [])].find(
      (node) => linesOf(node)[1] >= line,
    );
  const topOf = (node: Element) => node.getBoundingClientRect().top;
  // Blocks that are not drawn have an estimated height. Those around the place
  // are drawn first, so that nothing on screen moves after the jump. Drawing
  // all of a long document would take too long.
  function openDocument(line: number, at?: Place["scrolled"]) {
    const doc = surface.querySelector(".document");
    if (doc && at) reserve(doc, at);
    const block = doc && blockAt(doc, line);
    if (!block) return;
    openAt(doc, block, at?.into ?? 0);
    if (at) return;
    const under = props.pane === "main" ? underNote(doc) : 0;
    openAt(doc, block, intoBlock(block, line) - under);
  }
  // The place that was marked in the source stays in view, also when what is above
  // it is higher here, or it is a footnote. A diagram there gets its height later.
  function keepMarked(line: number) {
    const doc = documentPane();
    const at = doc ? topOfLine(doc, line) : undefined;
    if (!doc || at === undefined) return;
    const { top } = doc.getBoundingClientRect();
    const later = [...doc.querySelectorAll(".md-diagram")].some((node) => {
      const box = node.getBoundingClientRect();
      return box.bottom > top && box.bottom <= at;
    });
    if (later || !shows(line)) openDocument(line);
  }
  function topOfLine(doc: Element, line: number) {
    const block = blockAt(doc, line);
    return block && topOf(block) + intoBlock(block, line);
  }
  // Whether the document has this line in the pane. One it opened at can be a
  // fraction of a pixel above.
  function shows(line: number) {
    const doc = documentPane();
    const at = doc ? topOfLine(doc, line) : undefined;
    if (!doc || at === undefined) return false;
    const { top, bottom } = doc.getBoundingClientRect();
    return at > top - 1 && at <= bottom - 40;
  }
  function documentTo(name?: string) {
    const doc = documentPane();
    if (!doc) return false;
    if (!name) {
      doc.scrollTop = 0;
      return true;
    }
    const named = [...doc.querySelectorAll<HTMLElement>("[data-name]")];
    const node =
      named.find((n) => n.dataset.name === name) ??
      named.find((n) => n.dataset.name === name.toLowerCase());
    const block = node?.closest("article > *");
    if (!node || !block) return false;
    openAt(doc, block, 0);
    openAt(doc, block, topOf(node) - topOf(block));
    // Tab goes on from there.
    node.tabIndex = -1;
    node.focus({ preventScroll: true });
    return true;
  }
  // Mark the smallest blocks with these lines.
  function markLines(ranges: Interval[]) {
    const doc = documentPane();
    const on = (first: number, last: number) =>
      ranges.some(([from, to]) => first <= to && from <= last);
    function mark(block: HTMLElement): boolean {
      const [first, last] = linesOf(block);
      const notes = block.matches(".md-footnotes");
      if (!notes && !on(first, last)) return false;
      const inner = block.matches("tr")
        ? []
        : [
            ...block.querySelectorAll<HTMLElement>(
              ":scope > [data-lines]:not(em, strong, s, span, a)",
            ),
          ];
      // An item has text of its own before the first block in it.
      const text = inner[0] ? linesOf(inner[0])[0] - 1 : last;
      const own = !notes && first <= text && on(first, text);
      if (!own && (inner.filter(mark).length || notes)) return true;
      block.classList.add("md-range");
      return true;
    }
    for (const old of doc?.querySelectorAll(".md-range") ?? [])
      old.classList.remove("md-range");
    for (const block of doc?.querySelector("article")?.children ?? [])
      mark(block as HTMLElement);
  }
  // How far down the block the line is: at its table row, list item or other
  // block inside, or among the lines of code.
  function intoBlock(block: Element, line: number) {
    const node =
      [...block.querySelectorAll("[data-lines]:not(em, strong, s, span, a)")]
        .filter((inner) => {
          const [first, last] = linesOf(inner);
          const passed = block.matches(".md-footnotes") && last < line;
          return first <= line && !passed;
        })
        .pop() ?? block;
    const { top, height } = node.getBoundingClientRect();
    const [first, last] = linesOf(node);
    const share = (line - first) / (last - first + 1);
    const code = node.matches("pre") ? Math.min(1, Math.max(0, share)) : 0;
    return top - topOf(block) + height * code;
  }
  function openAt(doc: Element, block: Element, into: number) {
    const room = 3 * doc.clientHeight;
    function draw(next: "previousElementSibling" | "nextElementSibling") {
      let last = block;
      for (let node: Element | null = last; node; ) {
        for (let i = 0; node && i < 8; i++) {
          last = node;
          node.classList.add("drawn");
          node = node[next];
        }
        const edge = last.getBoundingClientRect();
        const place = topOf(block) + into;
        if (Math.max(place - edge.top, edge.bottom - place) > room) break;
      }
    }
    draw("previousElementSibling");
    draw("nextElementSibling");
    doc.scrollTop += into - (topOf(doc) - topOf(block));
  }
  const documentPane = () => surface.querySelector<HTMLElement>(".document");
  const focusDocument = () => documentPane()?.focus({ preventScroll: true });
  // The commands that scroll the code scroll a document too.
  function documentCommands(): Command[] {
    const by = (id: Command["id"], pages: number, pixels = 0) => ({
      id,
      run() {
        const doc = documentPane();
        if (doc) doc.scrollTop += pages * doc.clientHeight + pixels;
      },
    });
    return [
      by("move_up", 0, -40),
      by("move_down", 0, 40),
      by("page_up", -0.9),
      by("page_down", 0.9),
      by("first_line", 0, -1e9),
      {
        id: "last_line",
        run() {
          const doc = documentPane();
          const article = doc?.querySelector("article");
          if (!doc || !article) return;
          let end = 0;
          // The blocks there are drawn first, or the end would move away.
          const go = () => {
            const last = article.lastElementChild;
            if (last) openAt(doc, last, 0);
            doc.scrollTop = 1e9;
            end = doc.scrollTop;
          };
          go();
          // A diagram takes the place of its source later, and can be higher.
          const drawn = new MutationObserver(() => {
            // One that is not laid out yet can be lower, which moves the page up.
            const most = doc.scrollHeight - doc.clientHeight;
            if (doc.scrollTop >= Math.min(end, most) - 1) go();
            else drawn.disconnect();
          });
          drawn.observe(article, { childList: true });
        },
      },
    ];
  }
  function documentScrolled() {
    const doc = surface.querySelector(".document");
    const line = doc && documentLine();
    const block = line && blockAt(doc, line);
    if (block)
      return {
        line,
        into: topOf(doc) - topOf(block),
        drawings: drawings(doc),
      };
  }
  function documentLine() {
    const doc = surface.querySelector(".document");
    if (!doc) return;
    const { top, bottom } = doc.getBoundingClientRect();
    const visible = (node: HTMLElement) => {
      const box = node.getBoundingClientRect();
      return box.bottom > top && box.top < bottom;
    };
    // Moving to the toolbar leaves the last visible block as the target.
    if (pointed && doc.contains(pointed) && visible(pointed))
      return linesOf(pointed)[0];
    const target = topBlock(doc);
    return target && linesOf(target)[0];
  }
  function documentSeen() {
    const doc = documentPane();
    const target = doc && topBlock(doc);
    if (!target) return;
    const [first, last] = linesOf(target);
    const { top, height } = target.getBoundingClientRect();
    const past = topOf(doc) - top;
    if (past <= 0) return { line: first, offset: past };
    // The line among those of a block that is taller than the pane.
    const lines = Math.floor((past / height) * (last - first + 1));
    return { line: Math.min(last, first + lines), offset: 0 };
  }
  function topBlock(doc: Element) {
    const { top, bottom } = doc.getBoundingClientRect();
    // Skip whole offscreen subtrees. A list or table can span the
    // viewport even though its first visible row is far from its start.
    let first: HTMLElement | undefined;
    let firstTop = bottom;
    let clipped: HTMLElement | undefined;
    function visit(parent: Element) {
      for (const block of parent.children) {
        if (!(block instanceof HTMLElement) || !block.dataset.lines) continue;
        const box = block.getBoundingClientRect();
        if (box.bottom <= top) continue;
        if (box.top >= bottom || box.top > firstTop) break;
        if (box.top < top) clipped = block;
        else if (!first || first.contains(block)) {
          first = block;
          firstTop = box.top;
        }
        visit(block);
      }
    }
    const article = doc.querySelector("article");
    if (article) visit(article);
    // A diagram that fills most of the pane is what the reader is at, and not
    // the text that starts below it.
    const diagram =
      firstTop > (top + bottom) / 2 &&
      clipped?.closest<HTMLElement>(".md-diagram");
    return diagram || (first ?? clipped);
  }
  const [message, setMessage] = createSignal("");
  const [notices, setNotices] = createSignal("");
  const [cut, setCut] = createSignal("");
  const banner = () =>
    [props.badge, notices(), cut()].filter(Boolean).join(" · ");
  // What the page of a document does not show, and where that is.
  const elsewhere = () => {
    const page = documentOf();
    if (!page) return [];
    const missing = leftOut();
    const { count = 0, open } = props.discussions?.(page) ?? {};
    const lines = missing
      .slice(0, 3)
      .map(([a, b]) => (a === b ? a : `${a}–${b}`));
    const one = missing.length === 1 && missing[0][0] === missing[0][1];
    return [
      changed() && {
        text: "Changed in this comparison",
        label: "Show changes",
        go: props.toChanges,
      },
      missing.length && {
        text: `Not on this page: ${one ? "line" : "lines"} ${lines.join(", ")}${missing.length > 3 ? " and more" : ""}`,
        label: "Show",
        go: () => props.toLine?.(page.after ? "head" : "base", missing[0][0]),
      },
      count && {
        text: `${count} open ${count === 1 ? "discussion" : "discussions"}`,
        label: "Open",
        go: open,
      },
    ].filter((note) => !!note);
  };
  const [doc, setDoc] = createSignal<MarkdownEvent[]>();
  const [changed, setChanged] = createSignal(false);
  const [leftOut, setLeftOut] = createSignal<Interval[]>([]);
  const [documentOf, setDocumentOf] = createSignal<Page>();
  const [visible, setVisible] = createSignal(false);
  const [allRemoved, setAllRemoved] = createSignal(0);
  const [unread, setUnread] = createSignal(false);
  const [newName, setNewName] =
    createSignal<Awaited<ReturnType<typeof props.renamed>>>();
  const fileKey = createMemo(() =>
    JSON.stringify({ ...props.input, lines: undefined, base_lines: undefined }),
  );
  createEffect(() => {
    // An amended item changes the ranges and leaves the file open. Any other
    // change of place opens it.
    fileKey();
    const input = untrack(() => props.input),
      place = props.place,
      wrap = props.wrap,
      rendered = props.rendered;
    // Zoom can change while the new file or layout is loading.
    const openingScale = devicePixelRatio;
    const abort = new AbortController();
    let viewer: Viewer | undefined;
    onCleanup(() => {
      if (viewer) host.dispatchEvent(new Event("rvw-leaves"));
      abort.abort();
      viewer?.destroy();
      // The first tree selection replaces a placeholder, not an open file.
      if (input) props.viewer();
      pointed = null;
      props.editorPath();
      props.source();
      props.display();
    });
    setDoc(undefined);
    setChanged(false);
    setLeftOut([]);
    setDocumentOf();
    setAllRemoved(0);
    setUnread(false);
    setNewName();
    setVisible(false);
    setNotices("");
    setCut("");
    props.report({ text: "" });
    if (!input || place.target?.missing) {
      setMessage(
        place.target?.missing
          ? place.review_id
            ? `Missing file or range in this revision · ${place.target.path}. Choose an earlier revision to inspect the original.`
            : `The lines of this entry are not in this version of ${place.target.path}. They were changed or deleted after it was listed.`
          : props.empty
            ? "This folder has no files to show."
            : "Select a file to start reading.",
      );
      return;
    }
    setMessage("Opening…");
    let file = openRows(input);
    let droppedRange = false;
    let display: Display | undefined;
    // The lines with text that the page lacks.
    let hidden: Interval[] = [];
    // An agent can point into an entry for a whole file, which has no ranges.
    const meant = (ranges: Display["ranges"]) =>
      place.pointed && !ranges.length
        ? [{ ...place.pointed, index: 0 }]
        : ranges;
    const onPage = (ranges: Display["ranges"], side: Side) =>
      meant(ranges)
        .filter((r) => r.side === side)
        .map((r): Interval => [r.first, r.last]);
    function listed(input: Query, page: Page) {
      const { lines, base_lines } = existingRanges(input, page);
      const ranges = (["head", "base"] as const)
        .flatMap((side) =>
          ((side === "head" ? lines : base_lines) ?? [])
            .map(([first, last]) => ({ side, first, last }))
            .sort((a, b) => a.first - b.first),
        )
        .map((range, index) => ({ ...range, index }));
      const current = ranges.find(
        // Its index changes when a range before it is not in this snapshot.
        ({ side, first, last }) =>
          side === place.range?.side &&
          first === place.range.first &&
          last === place.range.last,
      );
      const asked =
        (input.lines ?? []).concat(input.base_lines ?? []).length +
        (place.target?.gone?.length ?? 0);
      return {
        ranges,
        current,
        gone: asked - ranges.length,
        oldRanges: !!page.marks?.base.length,
        leftOut: hidden.flatMap(([first, last]) =>
          ranges
            .filter((r) => r.side === (page.after ? "head" : "base"))
            .filter((r) => first <= r.last && r.first <= last)
            .map(
              (r): Interval => [
                Math.max(first, r.first),
                Math.min(last, r.last),
              ],
            ),
        ),
      };
    }
    async function show(page: Page) {
      if (abort.signal.aborted || !input) return;
      props.editorPath(input.path);
      const language =
        [page.head, page.base]
          .map((side) => side.language ?? side.syntax?.name)
          .find(Boolean) ?? "Text";
      const doubtful = page.notices.includes("MaybeChanged");
      const info = page.notices
        .filter((n) => !doubtful || n !== "RawFilter")
        // The pane says it, with the size.
        .filter(
          (n) => !page.reason || !/^(Large|Binary|Submodule)$/.test(String(n)),
        )
        .map((n) =>
          n === "MaybeChanged"
            ? "May have changed. Only its Git filter or encoding could tell, so this is what Git's index has"
            : n === "RawFilter"
              ? "Shown as on disk, without its Git filter or encoding"
              : typeof n === "string"
                ? n
                : JSON.stringify(n),
        );
      const limit = page.head.limit ?? page.base.limit;
      if (limit)
        info.push(
          `Plain text · ${limit === "Size" ? "too long to colour" : limit}`,
        );
      // The second pane has one side only, and is mostly on such files.
      const oneSided = input.layout === "head" || input.layout === "base";
      if (page.comparison && !page.status && !doubtful && !oneSided)
        info.push("Unchanged in this comparison");
      if (page.previous) info.push(`Renamed from ${page.previous}`);
      if (page.before && page.after && page.before.mode !== page.after.mode)
        info.push(
          `Mode ${page.before.mode.toString(8)} → ${page.after.mode.toString(8)}`,
        );
      setNotices(info.join(" · "));
      const side = page.after ? "head" : "base";
      const shown = listed(input, page);
      const asDocument =
        markdown(page.path) &&
        (rendered === "automatic"
          ? !page.comparison || page.status === "Added"
          : (rendered ??
            (!!page.after &&
              meant(shown.ranges).every((r) => r.side === "head")))) &&
        page[side].lines > 0 &&
        !page.notices.includes("InvalidUtf8");
      const differs =
        !!page.status && !!page.before && page.before.id !== page.after?.id;
      const first = shown.ranges.find((r) => r.side === side)?.first;
      display = {
        ...shown,
        opening: page.rows[0],
        document: asDocument
          ? {
              changed: differs,
              side,
              first,
              line: documentLine,
              scrolled: documentScrolled,
              seen: documentSeen,
              shows,
              focus: focusDocument,
              commands: documentCommands,
              to: documentTo,
              rows: file,
            }
          : undefined,
      };
      props.display(display);
      if (asDocument) {
        try {
          const read = await request<{
            events: MarkdownEvent[];
            hidden: Interval[];
            empty: Interval[];
          }>(
            "markdown",
            { ...subject(input), path: input.path, side },
            abort.signal,
          );
          if (abort.signal.aborted) return;
          hidden = read.hidden;
          display = { ...display, ...listed(input, page) };
          const lines = onPage(shown.ranges, side);
          const { pointed } = place;
          const wanted = pointed ? [[pointed.first, pointed.last]] : lines;
          const nowhere = wanted.every(([from, to]) =>
            read.empty.some(([first, last]) => first <= from && to <= last),
          );
          // The source stands in where no line that is meant has a place on the page.
          if (rendered === undefined && wanted.length && nowhere)
            throw undefined;
          props.display(display);
          setDoc(read.events);
          markLines(lines);
          // Without lines the whole file is meant.
          setLeftOut(shown.ranges.length ? display.leftOut : hidden);
          setDocumentOf(page);
          if (differs) setChanged(!!page.after);
          setNotices(
            [
              ...info,
              page.status === "Added" && "Added in this comparison",
              !page.after && "Deleted in this comparison",
            ]
              .filter(Boolean)
              .join(" · "),
          );
          const line = place.position?.line ?? first;
          const at = place.scrolled;
          if (at) openDocument(at.line, at);
          else if (line) openDocument(line);
          const { active, passive } = place.position ?? {};
          if (!at && active?.side === side && !passive) keepMarked(active.line);
          if (props.takeFocus()) focusDocument();
          if (!at && !place.position && place.heading)
            if (!documentTo(place.heading))
              props.say(`${page.path} has no heading “${place.heading}”`);
          setMessage("");
          props.report({ text: "Markdown" });
          props.ready();
          return;
        } catch (error) {
          if (abort.signal.aborted) return;
          // The source has them all.
          hidden = [];
          display = { ...display, leftOut: [], document: undefined };
          props.display(display);
          if (error) setNotices([...info, String(error)].join(" · "));
        }
      }
      const at = place.range ?? place.kept;
      const left =
        !page.marks?.head.length &&
        !page.marks?.base.length &&
        (shown.current ?? shown.ranges[0]);
      // The file can be too short for it. That is another matter.
      if (at)
        file.locate(at.side, at.first, at.last).then(
          (row) => {
            if (abort.signal.aborted || !display || row !== undefined) return;
            display = { ...display, hidden: true };
            props.display(display);
          },
          () => {},
        );
      // Without a place of its own, the item opens at the first one shown.
      else if (left) {
        display = { ...display, hidden: true };
        props.display(display);
      }
      props.source(page);
      props.ready();
      if (!page.total) {
        if (input.layout === "new" && page.base.lines && !page.after?.size) {
          setMessage(page.after ? "All lines removed." : "Deleted file.");
          setAllRemoved(page.base.lines);
          return;
        }
        const changed =
          page.notices.includes("Large") && page.before && page.after
            ? page.status
            : null;
        const own = input.layout === "base" ? page.before : page.after;
        if (oneSided && !own)
          return setMessage("This file is not in this version");
        setUnread(!!page.reason);
        setMessage(
          doubtful && input.changes_only && !page.status
            ? "This file may have changed. Choose Whole file to see what Git's index has."
            : page.reason
              ? `${changed ? "Changed, but too large to compare. " : ""}${page.reason}.`
              : input.changes_only
                ? "No changes to show. Choose Whole file for context."
                : "Empty file",
        );
        return;
      }
      let start = page.offset;
      let pos: Position | undefined =
        droppedRange && page.head.lines
          ? { side: "head", line: 1 }
          : place.position && (await followed(file, page, place.position));
      // An explicit jump already names a line in the destination snapshot.
      // Only positions captured from a previous base need translation.
      if (
        pos?.baseId !== undefined &&
        !oneSided &&
        (input.layout === "new" || pos.baseId !== page.before?.id)
      ) {
        // Base coordinates belong to one blob. Only carry an active cell
        // across to the head if it was on the same display row.
        // Lines of an open run are still in New only.
        const { baseId } = pos;
        const shown = async (line: number) =>
          baseId === page.before?.id &&
          (await file.locate("base", line)) !== undefined;
        const active = pos.active;
        if (active?.side === "base" && !(await shown(active.line)))
          pos = {
            ...pos,
            active: active.headLine
              ? { ...active, side: "head", line: active.headLine, column: 1 }
              : undefined,
          };
        // Without new lines there is nothing to carry over.
        if (pos.side === "base" && !(await shown(pos.line)))
          pos = page.head.lines
            ? {
                ...pos,
                side: "head",
                line: pos.headAnchor ?? pos.line,
                offset: pos.headOffset ?? 0,
              }
            : undefined;
      }
      if (pos) pos = await stillShown(file, page, pos);
      if (pos && page[pos.side].lines) {
        start =
          (await file.locate(
            pos.side,
            Math.min(pos.line, page[pos.side].lines),
          )) ?? start;
        await file.ensure(start, start + 1);
      }
      // A key can choose a layout without the item's lines before there were
      // rows to keep a place in. Open where these lines are left out, or as
      // without them when that cannot be told.
      const [missing] =
        !pos && left
          ? await file
              .find([{ side: left.side, line: left.first }])
              .catch(() => [])
          : [];
      if (missing) {
        start = missing.row;
        await file.ensure(start, start + 1);
      }
      const active = pos?.active;
      let row: number | undefined;
      if (active && active.line <= page[active.side].lines) {
        row =
          file.loaded(active.side, active.line) ??
          (await file.locate(active.side, active.line));
        // A jump also shows what is above it.
        const above = active.offset === undefined ? 40 : 0;
        if (row !== undefined) await file.ensure(row - above, row + 1);
      }
      if (abort.signal.aborted) return;
      setMessage("");
      setVisible(true);
      viewer = renderCode(host, marks, track, file, page, {
        pane: props.pane,
        wrap,
        openingScale,
        start,
        position: pos,
        itemJump: !pos && place.itemJump,
        active: row,
        snippet: missing
          ? { side: "head", last: start }
          : !pos
            ? firstSnippet(page, file.input)
            : undefined,
        range: place.pointed ?? display.current,
        checkedSide: place.target?.checked?.side,
        follow: props.follow,
        moved: props.moved,
        pressed: props.pressed,
        beginJump: props.beginJump,
        expand: props.expand,
        fail: props.fail,
        cut: (cut) =>
          setCut(
            cut
              ? `The end of this file does not show, because the browser cannot draw a page this tall. Smaller text ${page.comparison && input.layout !== "new" ? "or New only " : ""}shows more of it, and your editor shows all`
              : "",
          ),
        report: (line, side, pointed) => {
          const { links } = file;
          const attached = links.attached(side);
          const limit = !attached && links.leftOut(side);
          const text = `${language} · ${side} line ${line}`;
          const cut = file.page?.[side].syntax?.limit;
          const parts = [
            text,
            limit && `Index incomplete: ${limit}`,
            cut && `Colors incomplete: ${cut}`,
          ];
          props.report({
            text: parts.filter(Boolean).join(" · "),
            side: pointed,
            indexed: links.attached(pointed),
          });
        },
      });
      props.viewer(viewer);
      // A step to this file opens it at its first or its last change.
      if (!pos && place.change)
        viewer.change(place.change === "last" ? -1 : 1, true, true);
    }
    const opened = file.ready
      .catch(async (error) => {
        if (
          !abort.signal.aborted &&
          input.exploration_id &&
          (input.lines || input.base_lines) &&
          error.message === "Range is outside the file"
        ) {
          // One stale endpoint rejects the entire query. Use the current
          // snapshot's lengths to retry with just the surviving ranges.
          file = openRows({
            ...input,
            lines: undefined,
            base_lines: undefined,
          });
          const page = await file.ready;
          if (abort.signal.aborted) return page;
          const { lines, base_lines } = existingRanges(input, page);
          if (!lines?.length && !base_lines?.length) {
            props.fail(
              "This range is no longer in the file. Showing the whole file.",
            );
            droppedRange = true;
            return page;
          }
          file = openRows({ ...input, lines, base_lines });
          return file.ready;
        }
        throw error;
      })
      .then(show)
      .catch((error) => {
        if (!abort.signal.aborted) {
          setMessage((error as Error).message + props.onward());
          props.ready();
          if (error.message === "This file is not in this version")
            props.renamed(input.path).then(
              (found) => !abort.signal.aborted && setNewName(found),
              () => {},
            );
        }
      })
      .finally(() => {
        if (!abort.signal.aborted) props.landed();
      });
    createEffect(
      on(
        // A request that failed is made again once the daemon answers.
        [() => props.input, () => props.offline],
        ([next, offline]) => {
          if (offline) return;
          let latest = true;
          onCleanup(() => {
            latest = false;
          });
          async function amend() {
            await opened;
            const page = file.page;
            if (!latest || !next || !page) return;
            const input = { ...next, ...existingRanges(next, page) };
            // The same rows, with the marks where the new ranges are.
            const { marks } = await openRows(input).ready;
            if (!latest || !display) return;
            display = { ...display, ...listed(next, { ...page, marks }) };
            props.display(display);
            const side = display.document?.side;
            if (side) markLines(onPage(display.ranges, side));
            setLeftOut(display.ranges.length ? display.leftOut : hidden);
            viewer?.ranges(marks, place.pointed ?? display.current);
          }
          amend().catch((e) => latest && props.fail(e));
        },
        { defer: true },
      ),
    );
  });
  const code = (
    <>
      <Show when={banner() || elsewhere().length}>
        <div class="banner">
          {banner()}
          <Index each={elsewhere()}>
            {(note, i) => (
              <span class="elsewhere">
                {(i || banner() ? " · " : "") + note().text}
                <button
                  type="button"
                  class="btn removedAll"
                  onClick={() => note().go?.()}
                >
                  {note().label}
                </button>
              </span>
            )}
          </Index>
        </div>
      </Show>
      <div
        class="readingSurface"
        ref={surface}
        onPointerOver={(event) => {
          if (doc()) pointed = event.target.closest(".document [data-lines]");
        }}
      >
        <Show when={message()}>
          <div class="empty" role="status" tabindex="-1">
            {message()}
            <Show when={newName()}>
              {(found) => (
                <button
                  type="button"
                  class="btn removedAll"
                  onClick={found().open}
                >
                  Open {found().path}
                </button>
              )}
            </Show>
            <Show when={unread() && props.openEditor}>
              <button
                type="button"
                class="btn removedAll"
                onClick={() => props.openEditor?.()}
              >
                Open in editor
              </button>
            </Show>
            <Show when={allRemoved()}>
              <button
                type="button"
                class="btn removedAll"
                ref={(button) => {
                  if (props.takeFocus()) queueMicrotask(() => button.focus());
                }}
                onClick={() => props.expand("removed", [[1, allRemoved()]])}
              >
                Show {allRemoved()} removed{" "}
                {allRemoved() === 1 ? "line" : "lines"}
              </button>
              {props.oldComments &&
                ` ${props.oldComments} on the removed lines`}
            </Show>
          </div>
        </Show>
        <Show when={doc()}>
          {(events) => (
            <Markdown document events={events()} follow={props.openLink} />
          )}
        </Show>
        <div class="canvas" data-area="code-view" hidden={!visible()}>
          <div
            id={props.pane === "main" ? "source" : "second-source"}
            class="code"
            role="listbox"
            aria-label="Source"
            tabindex="0"
            ref={host}
          />
          <div class="splitTrack" ref={track}>
            <Divider
              size={splitWidth}
              label="Left diff width"
              fail={props.fail}
            />
          </div>
          <div class="marks" ref={marks} aria-hidden="true" />
        </div>
        {props.children}
      </div>
    </>
  );
  return props.frame ? props.frame({ children: code }) : code;
}
