import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import {
  basename,
  type Checks,
  checked,
  type Interval,
  type Item,
  type ListDestination,
  request,
} from "./api";
import type { Thread } from "./comments/model";
import { Icon } from "./Icon";
import { Markdown } from "./Markdown";
import { Overlay } from "./Overlay";

// A caret can snap to the end of a line even far into empty space.
// Only a hit on the text itself can start a word selection.
function onText({ clientX: x, clientY: y }: MouseEvent) {
  const caret = document.caretPositionFromPoint(x, y);
  if (!caret || !(caret.offsetNode instanceof Text)) return false;
  const { offsetNode: text, offset } = caret;
  const range = document.createRange();
  range.setStart(text, Math.max(0, offset - 1));
  range.setEnd(text, Math.min(text.length, offset + 1));
  return Array.from(range.getClientRects()).some(
    (r) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom,
  );
}

export function Note(props: {
  text: string;
  expanded: boolean;
  expand: (value: boolean) => void;
}) {
  let bar!: HTMLDivElement;
  const [more, setMore] = createSignal(false);
  let pending: number | undefined;
  const cancel = () => window.clearTimeout(pending);
  const toggle = () => {
    cancel();
    props.expand(!props.expanded);
  };
  onMount(() => {
    const clipped = new WeakMap<HTMLAnchorElement, string>();
    function fitLinks(body: HTMLElement, folded: boolean) {
      // Clipping the note to one line still leaves every link in the tab
      // order. Keep the text selectable, but only offer a complete link.
      const links = body.querySelectorAll<HTMLAnchorElement>("a.md-link");
      if (!links.length) return;
      const limit = folded ? body.getBoundingClientRect() : undefined;
      for (const link of links) {
        const box = limit && link.getBoundingClientRect();
        if (
          limit &&
          box &&
          (box.bottom > limit.bottom ||
            box.right > limit.right ||
            box.left < limit.left)
        ) {
          if (link.hasAttribute("href")) {
            clipped.set(link, link.href);
            link.removeAttribute("href");
          }
        } else {
          const url = clipped.get(link);
          if (url) {
            link.href = url;
            clipped.delete(link);
          }
        }
      }
    }
    function measure() {
      const body = bar.querySelector<HTMLElement>(".markdown");
      let first = body?.firstElementChild;
      if (!first || !body) {
        setMore(false);
        return;
      }
      // Measure with the whole bar available. The control must never be the
      // reason that an otherwise complete note needs another line.
      bar.classList.add("measuring");
      // Quotes and lists can wrap a heading or a code block. Follow
      // leading blocks only: a tight list item may start with bare text.
      while (
        first.matches("blockquote, ul, ol, li") &&
        first.firstChild instanceof Element &&
        getComputedStyle(first.firstChild).display !== "inline"
      ) {
        first = first.firstChild;
      }
      const style = getComputedStyle(first);
      // A list marker shares the first line's baseline. A small heading
      // can be shorter than the marker beside it.
      const item = first.closest("li");
      const line = Math.max(
        item ? parseFloat(getComputedStyle(item).lineHeight) : 0,
        parseFloat(style.lineHeight) +
          parseFloat(style.paddingTop) +
          parseFloat(style.paddingBottom) +
          // A table's collapsed borders can each be more than one CSS
          // pixel at fractional zoom, even with a single row.
          parseFloat(style.borderTopWidth) +
          parseFloat(style.borderBottomWidth),
      );
      bar.style.setProperty("--note-line", `${line}px`);
      // At fractional zoom a monospace span can raise the line box by a
      // pixel. Leave that line at its natural height, without a toggle.
      const hidden =
        body.scrollHeight > Math.ceil(line) + 1 ||
        body.scrollWidth > body.clientWidth;
      bar.classList.remove("measuring");
      setMore(hidden);
      if (!hidden) {
        cancel();
        props.expand(false);
      }
      fitLinks(body, hidden && !props.expanded);
    }
    // Update tab stops as soon as the fold changes, before the next paint.
    createEffect(on(() => props.expanded, measure, { defer: true }));
    const resize = new ResizeObserver(measure);
    // Expanding changes the bar's height. Observe the available space
    // instead, so removing a redundant control cannot feed back into resize.
    if (bar.parentElement) resize.observe(bar.parentElement);
    // Markdown is rendered asynchronously, sometimes without a size change.
    const content = new MutationObserver(() => {
      cancel();
      measure();
    });
    if (bar.firstElementChild)
      content.observe(bar.firstElementChild, { childList: true });
    function click(event: MouseEvent) {
      if (
        !more() ||
        event.defaultPrevented ||
        !(event.target instanceof Element) ||
        event.target.closest("button, a, .md-link") ||
        !document.getSelection()?.isCollapsed
      )
        return;
      // Keep the word under the pointer through a half-second double-click.
      if (event.detail === 1 && onText(event)) {
        pending = window.setTimeout(() => {
          if (document.getSelection()?.isCollapsed) toggle();
        }, 550);
      } else if (event.detail < 2) toggle();
    }
    document.addEventListener("pointerdown", cancel, true);
    bar.addEventListener("click", click);
    onCleanup(() => {
      cancel();
      document.removeEventListener("pointerdown", cancel, true);
      resize.disconnect();
      content.disconnect();
      bar.removeEventListener("click", click);
    });
  });
  return (
    <div
      ref={bar}
      class="note"
      classList={{ expanded: props.expanded && more(), expandable: more() }}
    >
      <Markdown text={props.text} />
      <Show when={more()}>
        <button type="button" aria-expanded={props.expanded} onClick={toggle}>
          <Icon name="down" />
          {props.expanded ? "Collapse" : "Expand"}
        </button>
      </Show>
    </div>
  );
}

function ranges(lines?: Interval[]) {
  return lines?.map(([a, b]) => (a === b ? a : `${a}–${b}`)).join(", ");
}
export function Reading(props: {
  title?: string;
  items: Item[];
  checks: Checks;
  threads: Thread[];
  changed: string[];
  selected?: string;
  editable: boolean;
  hidden: boolean;
  toggle: () => void;
  open: (item: Item, keyboard: boolean) => void;
  check: (item: Item, read: boolean) => void;
  remove: (item: Item) => void;
  add: () => void;
}) {
  const [expanded, setExpanded] = createSignal(true);
  const list = createMemo(() => {
    let previous: string | undefined,
      heading = false;
    const result = new Map<string, { item: Item; heading?: string }>();
    for (const item of props.items) {
      if (item.section !== previous) {
        previous = item.section;
        heading = true;
      }
      if (props.hidden && checked(props.checks, item)) continue;
      result.set(item.id, {
        item,
        heading: heading ? item.section : undefined,
      });
      heading = false;
    }
    return result;
  });
  const count = () =>
    props.items.filter((item) => checked(props.checks, item)).length;
  return (
    <section class="reading">
      <div class="cap">
        <button
          type="button"
          aria-expanded={expanded()}
          onClick={() => setExpanded(!expanded())}
        >
          Reading list
        </button>
        <span class="progress">
          {count()} of {props.items.length} read
        </span>
        <button
          type="button"
          aria-label={props.hidden ? "Show read items" : "Hide read items"}
          title={props.hidden ? "Show read items" : "Hide read items"}
          onClick={props.toggle}
        >
          <Icon name={props.hidden ? "hidden" : "eye"} />
        </button>
        <Show when={props.editable}>
          <button
            type="button"
            title="Add item"
            aria-label="Add item"
            onClick={props.add}
          >
            <Icon name="plus" />
          </button>
        </Show>
      </div>
      <div class="items" hidden={!expanded()}>
        <Show when={props.title && props.title !== "Reading list"}>
          <h3>{props.title}</h3>
        </Show>
        <For
          each={Array.from(list().keys())}
          fallback={
            <div class="hint">
              {props.items.length ? "All items read" : "No items on the list"}
            </div>
          }
        >
          {(id) => {
            const record = () => list().get(id);
            const item = () => record()?.item;
            const target = () => item()?.target;
            const read = () => Object.hasOwn(props.checks, id);
            const openThreads = createMemo(
              () =>
                props.threads.filter((t) => {
                  const a = t.anchor.data,
                    row = target();
                  if (
                    !a ||
                    !row ||
                    t.outdated ||
                    t.state !== "open" ||
                    a.path !== row.path ||
                    t.comments.every((c) => c.draft)
                  )
                    return false;
                  if (
                    !a.lines ||
                    !(row.lines?.length || row.base_lines?.length)
                  )
                    return true;
                  const [first, last] = a.lines;
                  const ranges = a.side === "base" ? row.base_lines : row.lines;
                  return ranges?.some(([a, b]) => first <= b && last >= a);
                }).length,
            );
            const range = () =>
              [
                target()?.base_lines ? `−${ranges(target()?.base_lines)}` : "",
                ranges(target()?.lines),
              ]
                .filter(Boolean)
                .join(" · ");
            let row!: HTMLDivElement;
            createEffect(() => {
              if (props.selected === id && expanded())
                queueMicrotask(() => row.scrollIntoView({ block: "nearest" }));
            });
            return (
              <>
                <Show when={record()?.heading}>
                  {(title) => <h3>{title()}</h3>}
                </Show>
                <div
                  class="item"
                  data-item={id}
                  ref={row}
                  classList={{
                    current: props.selected === id,
                    grouped: !!item()?.section,
                    read: read(),
                  }}
                >
                  <input
                    type="checkbox"
                    aria-label={`Read ${target()?.missing ? "missing item " : ""}${target()?.path} ${range()}`}
                    checked={read()}
                    onChange={(e) => {
                      const value = item();
                      e.currentTarget.checked = read();
                      if (value) props.check(value, !read());
                    }}
                  />
                  <button
                    type="button"
                    class="itemLink"
                    title={`${target()?.path} ${range()}`}
                    onClick={(event) => {
                      const value = item();
                      if (value) props.open(value, event.detail === 0);
                    }}
                  >
                    <span class="cut">{basename(target()?.path ?? "")}</span>
                    <small class="cut">{range()}</small>
                    <Show when={openThreads()}>
                      <small class="warning" title="Open threads">
                        ● {openThreads()}
                      </small>
                    </Show>
                    <Show
                      when={target()?.missing}
                      fallback={
                        <Show when={!read() && props.changed.includes(id)}>
                          <small class="warning">Changed</small>
                        </Show>
                      }
                    >
                      <small class="warning">Missing</small>
                    </Show>
                  </button>
                  <Show
                    when={item()?.added_by?.by === "human" && props.editable}
                  >
                    <button
                      type="button"
                      title="Remove your item"
                      aria-label={`Remove ${target()?.path}`}
                      onClick={() => {
                        const value = item();
                        if (value) props.remove(value);
                      }}
                    >
                      <Icon name="close" />
                    </button>
                  </Show>
                </div>
              </>
            );
          }}
        </For>
      </div>
    </section>
  );
}

export function AddItem(props: {
  destination: ListDestination;
  path?: string;
  items: Item[];
  close: () => void;
  added: (item: Item) => void;
}) {
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const destination = props.destination;
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy()) return;
    const data = new FormData(e.currentTarget as HTMLFormElement);
    const field = (name: string) => String(data.get(name) ?? "");
    try {
      setBusy(true);
      const lines = field("lines").trim();
      const item = {
        path: field("path"),
        section: field("section") || undefined,
        note: field("note"),
        [field("side")]: !lines
          ? undefined
          : lines.split(",").map((part) => {
              const match = /^\s*(\d+)\s*(?:[-–]\s*(\d+))?\s*$/.exec(part);
              if (!match) throw Error("Enter line ranges such as 4–8, 12.");
              return [Number(match[1]), Number(match[2] ?? match[1])];
            }),
      };
      const result = await request<{ items: Item[] }>("add_items", {
        ...destination,
        items: [item],
        key: crypto.randomUUID(),
      });
      props.added(result.items[0]);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Overlay title="Add to reading list" close={props.close}>
      <form onSubmit={submit}>
        <label>
          File
          <input data-first name="path" value={props.path ?? ""} required />
        </label>
        <label>
          Section
          <input name="section" list="sections" />
        </label>
        <datalist id="sections">
          <For
            each={Array.from(
              new Set(
                props.items.flatMap((i) => (i.section ? [i.section] : [])),
              ),
            )}
          >
            {(name) => <option value={name}>{name}</option>}
          </For>
        </datalist>
        <label>
          Lines <small>Leave empty for the whole file</small>
          <div class="flex">
            <select name="side" aria-label="Side">
              <option value="lines">Head</option>
              <option value="base_lines">Base</option>
            </select>
            <input name="lines" placeholder="4–8, 12" />
          </div>
        </label>
        <label>
          Note
          <textarea name="note" />
        </label>
        <div role="alert">{error()}</div>
        <button type="submit" class="btn primary" disabled={busy()}>
          Add item
        </button>
      </form>
    </Overlay>
  );
}
