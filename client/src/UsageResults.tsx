import {
  createEffect,
  createMemo,
  createSignal,
  on,
  onCleanup,
  Show,
} from "solid-js";
import type { Location, Locations } from "./locations";
import { drawnRows, resultRow as height, rowsInView, steadyRows } from "./look";
import "./usage-results.css";

const overscan = 8;

interface FileGroup {
  path: string;
  top: number;
  hits: { hit: Location; index: number; line: number }[];
}

// Keep the server's ordering. Headers occupy a row but never count as a
// keyboard stop.
function layout(hits: Location[]) {
  const slots: FileGroup[] = [];
  const offsets: number[] = [];
  let digits = 2;
  for (const [index, hit] of hits.entries()) {
    const { path, lines, base_lines } = hit.target;
    const line = (lines ?? base_lines)?.[0]?.[0] ?? 0;
    digits = Math.max(digits, String(line).length);
    let file = slots.at(-1);
    if (file?.path !== path) {
      file = { path, top: slots.length, hits: [] };
      slots.push(file);
    }
    offsets.push(slots.length);
    slots.push(file);
    file.hits.push({ hit, index, line });
  }
  return { slots, offsets, digits };
}

// SCIP excerpts omit indentation, so the original column isn't necessarily
// the offset in the preview. Only emphasize a single unambiguous spelling.
function preview(text: string, name: string) {
  const start = text.indexOf(name);
  if (!name || start < 0 || text.lastIndexOf(name) !== start) return text;
  const before = text.slice(0, start);
  const after = text.slice(start + name.length);
  if (/[\p{ID_Continue}$]$/u.test(before) || /^[\p{ID_Continue}$]/u.test(after))
    return text;
  return emphasized(before, name, after);
}

// A row that is too long loses its start, and never the name or match. For that it
// goes from right to left, and would put the parts beside a tab in that order, and
// a blank at the end first. The mark after the name keeps that one in its place.
export function emphasized(before: string, name: string, after: string) {
  const spaced = (text: string) => text.replaceAll("\t", " ");
  return (
    <>
      <bdi class="usagePrefix cut" dir="rtl">
        <bdi dir="ltr">
          {spaced(before)}
          <mark>{spaced(name)}</mark>
          {"\u200e"}
        </bdi>
      </bdi>
      <bdi class="cut" dir="ltr">
        {after}
      </bdi>
    </>
  );
}

export function UsageResults(props: { locations: Locations }) {
  const { locations } = props;
  let scroller!: HTMLDivElement;
  const origin = createMemo(() => locations.list()?.origin);
  const hits = createMemo(() => locations.list()?.locations);
  const rows = createMemo(() => layout(hits() ?? []));
  const [first, setFirst] = createSignal(0);
  const [room, setRoom] = createSignal(0);
  const sticky = () => room() >= 2 * height();
  // Keep the rows for one viewport mounted while the list changes height.
  const depth = createMemo(() =>
    Math.ceil(Math.max(room(), innerHeight) / height()),
  );
  const end = () => first() + depth() + 2 * overscan;
  // A file can start thousands of results above this window. Include its
  // sticky label without walking through every earlier page on scroll.
  const { drawn, onFocus } = drawnRows(
    () => scroller,
    first,
    end,
    () => rows().slots.length,
    () => hits() ?? [],
    (index) => rows().offsets[index] ?? -1,
  );
  const visible = createMemo(() =>
    Array.from(new Set(drawn().map((slot) => rows().slots[slot]))),
  );
  // More of a long list comes when the reader scrolls to its end.
  function onScroll() {
    const moved = scroll();
    const { scrollTop, clientHeight, scrollHeight } = scroller;
    if (moved && scrollTop + clientHeight > scrollHeight - height())
      locations.list()?.more?.();
  }
  const { scroll, placed, settle } = rowsInView(
    () => scroller,
    height,
    (row) => setFirst(Math.max(0, row - overscan)),
    () => rows().offsets[locations.index()] ?? -1,
    reveal,
    () => header() / height(),
  );
  // Not from `room`, which learns of a new height only after the list has it.
  function header() {
    return scroller.clientHeight >= 2 * height() ? height() : 0;
  }
  function reveal() {
    const index = locations.index();
    // A new list is not yet in its place, and has no height to go by.
    if (!room()) return;
    if (index < 0) {
      // In the shortest panes, leave a full first hit available to click.
      if (scroller.scrollTop <= height())
        scroller.scrollTop = Math.max(0, 2 * height() - room());
      return;
    }
    const tall = scroller.clientHeight;
    const top = rows().offsets[index] * height();
    const above = scroller.scrollTop + header() - top;
    const below = top + height() - scroller.scrollTop - tall;
    if (above <= 0 && below <= 0) return;
    // A row that is only cut off needs no more than the rest of it.
    if (Math.max(above, below) < height())
      scroller.scrollTop += above > 0 ? -above : below;
    else scroller.scrollTop = top - (tall + header() - height()) / 2;
    placed();
  }
  createEffect(
    on(origin, () => {
      scroller.scrollTop = 0;
      placed();
      reveal();
    }),
  );
  let chose = false;
  const observer = new ResizeObserver(() => {
    setRoom(scroller.clientHeight);
    settle(chose);
    chose = false;
    if (locations.index() < 0) reveal();
  });
  onCleanup(() => observer.disconnect());
  // The panel can pass through other heights before the next paint and end at
  // the one it had, which is no resize. Observing it anew always reports the
  // height it ends at.
  createEffect(
    on(locations.cursor, () => {
      chose = true;
      reveal();
      observer.unobserve(scroller);
      observer.observe(scroller);
    }),
  );
  return (
    <div
      class="results usageResults"
      ref={scroller}
      classList={{ stickyPaths: sticky() }}
      style={{
        "max-height": `${((rows().offsets[locations.rows() - 1] ?? rows().slots.length - 1) + 1) * height()}px`,
        "--row-height": `${height()}px`,
        "--usage-line": `${rows().digits}ch`,
      }}
      onScroll={onScroll}
    >
      <div
        style={{ height: `${rows().slots.length * height()}px` }}
        ref={(list) =>
          steadyRows(list, visible, (file) => (
            <div
              class="usageGroup"
              style={{
                top: `${file.top * height()}px`,
                height: `${(file.hits.length + 1) * height()}px`,
              }}
              ref={(group) =>
                steadyRows(
                  group,
                  () =>
                    drawn().flatMap(
                      (slot) => file.hits[slot - file.top - 1] ?? [],
                    ),
                  ({ hit, line, index }) => {
                    const label = () =>
                      [file.path, `line ${line}`, hit.preview, hit.reason]
                        .filter(Boolean)
                        .join(" · ");
                    return (
                      <button
                        type="button"
                        data-index={index}
                        aria-label={label()}
                        title={label()}
                        aria-current={
                          index === locations.index() ? "true" : undefined
                        }
                        classList={{ chosen: index === locations.index() }}
                        style={{
                          top: `${(rows().offsets[index] - file.top) * height()}px`,
                        }}
                        onFocus={() => onFocus(index)}
                        onClick={() => locations.select(index)}
                      >
                        <small>{line}</small>
                        <code class="cut">
                          {preview(
                            hit.preview ?? "",
                            locations.list()?.usage ?? "",
                          )}
                        </code>
                        <Show when={hit.reason}>
                          <span class="cut">{hit.reason}</span>
                        </Show>
                      </button>
                    );
                  },
                )
              }
            >
              <h3 class="usageFile cut" title={file.path}>
                <bdi dir="ltr">{file.path}</bdi>
              </h3>
            </div>
          ))
        }
      />
    </div>
  );
}
