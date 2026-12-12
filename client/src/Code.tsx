import { createEffect, createSignal, onCleanup, Show } from "solid-js";
import { Markdown } from "./Markdown";
import type { Place, Position } from "./navigation";
import { renderCode } from "./viewer/render";
import { type FileInfo, type Page, type Query, Rows } from "./viewer/rows";
import type { Viewer } from "./viewer/target";

const cache = new Map<string, Rows>();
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

export function markdown(path?: string) {
  return /\.(md|markdown|mdown|mkd)$/i.test(path ?? "");
}

async function documentText(input: Query, page: Page) {
  const side = page.after ? "head" : "base";
  if (((page.after ?? page.before)?.size as number) > 1048576)
    throw Error("Markdown exceeds 1 MiB. Switch to Source to read it.");
  const source = openRows({ ...input, changes_only: false, layout: "unified" });
  const { total } = await source.ready;
  await source.ensure(0, total);
  const text = [];
  for (let i = 0; i < total; i++) {
    const cell = source.data.get(i)?.[side];
    if (cell) text.push(cell.text, cell.ending);
  }
  return text.join("");
}
export function Code(props: {
  place: Place;
  badge?: string;
  input: Query | undefined;
  wrap: boolean;
  rendered?: boolean;
  viewer: (viewer?: Viewer) => void;
  source: (info?: FileInfo) => void;
  report: (status: string) => void;
  mode: (rendered: boolean) => void;
  fail: (error: unknown) => void;
  ready: () => void;
  follow: () => void;
  moved: () => void;
  delay: () => number;
}) {
  let host!: HTMLDivElement, marks!: HTMLDivElement;
  const [message, setMessage] = createSignal("");
  const [notices, setNotices] = createSignal("");
  const banner = () => [props.badge, notices()].filter(Boolean).join(" · ");
  const [doc, setDoc] = createSignal<string>();
  const [line, setLine] = createSignal<number>();
  const [visible, setVisible] = createSignal(false);
  createEffect(() => {
    const input = props.input,
      place = props.place,
      wrap = props.wrap,
      rendered = props.rendered;
    let current = true,
      viewer: Viewer | undefined;
    onCleanup(() => {
      current = false;
      viewer?.destroy();
      props.viewer();
      props.source();
    });
    setDoc(undefined);
    setVisible(false);
    setNotices("");
    props.report("");
    if (!input || place.target?.missing) {
      setMessage(
        place.target?.missing
          ? `Missing file or range in this revision · ${place.target.path}. Choose an earlier revision to inspect the original.`
          : "Select a file to start reading.",
      );
      return;
    }
    setMessage("Opening…");
    let file = openRows(input);
    let droppedRange = false;
    async function show(page: Page) {
      if (!current || !input) return;
      const language = page.head.language ?? page.base.language ?? "Text";
      const info = page.notices.map((n) =>
        typeof n === "string" ? n : JSON.stringify(n),
      );
      if (page.head.limit || page.base.limit)
        info.push(`Plain text · ${page.head.limit ?? page.base.limit}`);
      if (page.comparison && !page.status)
        info.push("Unchanged in this comparison");
      if (page.previous) info.push(`Renamed from ${page.previous}`);
      if (page.before && page.after && page.before.mode !== page.after.mode)
        info.push(
          `Mode ${page.before.mode.toString(8)} → ${page.after.mode.toString(8)}`,
        );
      setNotices(info.join(" · "));
      const asDocument =
        markdown(page.path) &&
        (rendered ?? (!page.comparison || page.status === "Added"));
      props.mode(asDocument);
      if (!asDocument) props.source(page);
      props.ready();
      if (!page.total && !asDocument) {
        setMessage(
          page.notices.length
            ? `No source rows · ${(page.after ?? page.before)?.size ?? 0} bytes`
            : input.changes_only
              ? "No changes to show. Choose Whole file for context."
              : "Empty file",
        );
        return;
      }
      if (asDocument) {
        const text = await documentText(input, page);
        if (!current) return;
        setLine(place.position?.line ?? place.target?.lines?.[0]?.[0]);
        setDoc(text);
        setMessage(text ? "" : "Empty file");
        props.report("Markdown");
        return;
      }
      let start = page.offset;
      let pos: Position | undefined =
        droppedRange && page.head.lines
          ? { side: "head", line: 1 }
          : place.position;
      // An explicit jump already names a line in the destination snapshot.
      // Only positions captured from a previous base need translation.
      if (
        pos?.baseId !== undefined &&
        page.head.lines &&
        pos.baseId !== page.before?.id
      ) {
        // Base coordinates belong to one blob. Only carry an active cell
        // across to the head if it was on the same display row.
        const active = pos.active;
        if (active?.side === "base")
          pos = {
            ...pos,
            active: active.headLine
              ? { ...active, side: "head", line: active.headLine, column: 1 }
              : undefined,
          };
        if (pos.side === "base")
          pos = {
            ...pos,
            side: "head",
            line: pos.headAnchor ?? pos.line,
            offset: pos.headOffset ?? 0,
          };
      }
      if (pos && page[pos.side].lines) {
        start =
          (await file.locate(
            pos.side,
            Math.min(pos.line, page[pos.side].lines),
          )) ?? start;
        await file.ensure(start, start + 1);
      }
      const active = pos?.active;
      let row: number | undefined;
      if (active && active.line <= page[active.side].lines) {
        row =
          file.loaded(active.side, active.line) ??
          (await file.locate(active.side, active.line));
        if (row !== undefined && !file.data.has(row))
          await file.ensure(row, row + 1);
      }
      if (!current) return;
      setMessage("");
      setVisible(true);
      viewer = renderCode(host, marks, file, page, {
        wrap,
        start,
        position: pos,
        active: row,
        follow: props.follow,
        moved: props.moved,
        delay: props.delay,
        fail: props.fail,
        report: (line, side) =>
          props.report(`${language} · ${side} line ${line}`),
      });
      props.viewer(viewer);
    }
    file.ready
      .catch((error) => {
        if (
          current &&
          input.exploration_id &&
          (input.lines || input.base_lines) &&
          error.message === "Range is outside the file"
        ) {
          props.fail(
            "This range is no longer in the file. Showing the whole file.",
          );
          droppedRange = true;
          file = openRows({
            ...input,
            lines: undefined,
            base_lines: undefined,
          });
          return file.ready;
        }
        throw error;
      })
      .then(show)
      .catch((error) => {
        if (current) {
          setMessage(String(error));
          props.ready();
        }
      });
  });
  return (
    <>
      <Show when={banner()}>
        <div class="banner">{banner()}</div>
      </Show>
      <Show when={message()}>
        <div class="empty" role="status">
          {message()}
        </div>
      </Show>
      <Show when={doc()}>
        {(text) => <Markdown document text={text()} line={line()} />}
      </Show>
      <div class="canvas" hidden={!visible()}>
        <div
          class="code"
          role="listbox"
          aria-label="Source"
          tabindex="0"
          ref={host}
        />
        <div class="marks" ref={marks} aria-hidden="true" />
      </div>
    </>
  );
}
