import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import {
  basename,
  type Checks,
  checked,
  type Interval,
  type Item,
  type ItemRange,
  itemRanges,
  type ListDestination,
  present,
  request,
  type Target,
  type Ticks,
} from "./api";
import { behaviour, starting } from "./behaviour";
import { Count } from "./Count";
import { tip } from "./commands";
import type { Thread } from "./comments/model";
import { Heading } from "./Heading";
import { Icon } from "./Icon";
import { Markdown, type MarkdownEvent, noteEvents } from "./Markdown";
import { nameTip } from "./nameTip";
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
  events?: MarkdownEvent[];
  expanded: boolean;
  expand: (value: boolean) => void;
  // Shows it over the code, where it has more room.
  whole: () => void;
}) {
  let bar!: HTMLDivElement;
  // A refresh sends the same document again. Rebuilding it would drop a
  // selection in the note. A changed text mounts a new Note.
  const events = untrack(() => props.events ?? noteEvents(props.text));
  const [more, setMore] = createSignal(false);
  const [clipped, setClipped] = createSignal(false);
  let pending: number | undefined;
  const cancel = () => window.clearTimeout(pending);
  const toggle = () => {
    cancel();
    props.expand(!props.expanded);
  };
  onMount(() => {
    function measure() {
      const body = bar.querySelector<HTMLElement>(".markdown");
      let first = body?.firstElementChild;
      if (!first || !body) {
        setMore(false);
        return;
      }
      // Measure with the whole bar available. The control must never be the
      // reason that an otherwise complete note needs another line. The text can be
      // shorter meanwhile, which would leave the note scrolled less far.
      const { scrollTop } = bar;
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
      bar.scrollTop = scrollTop;
      setMore(hidden);
      if (!hidden) {
        cancel();
        props.expand(false);
      }
    }
    const resize = new ResizeObserver(measure);
    // A diagram arrives later. A few pixels are only rounding.
    const room = new ResizeObserver(() =>
      setClipped(bar.scrollHeight > bar.clientHeight + 4),
    );
    room.observe(bar);
    if (bar.firstElementChild) room.observe(bar.firstElementChild);
    // Expanding changes the bar's height. Observe the available space
    // instead, so removing a redundant control cannot feed back into resize.
    if (bar.parentElement) resize.observe(bar.parentElement);
    // Code colours, and a long list's formatting, arrive later without a size change.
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
    // Tab can reach a link in a part of the note that is not shown. The browser has
    // scrolled to it by the folded height, so the open note does that again.
    function focus({ target }: FocusEvent) {
      const link = target as Element;
      if (!more() || props.expanded || !link.matches("a:focus-visible")) return;
      cancel();
      props.expand(true);
      const [at, box] = [link, bar].map((el) => el.getBoundingClientRect());
      bar.scrollTop += (at.top + at.bottom - box.top - box.bottom) / 2;
    }
    document.addEventListener("pointerdown", cancel, true);
    bar.addEventListener("focusin", focus);
    bar.addEventListener("click", click);
    onCleanup(() => {
      cancel();
      document.removeEventListener("pointerdown", cancel, true);
      resize.disconnect();
      room.disconnect();
      content.disconnect();
      bar.removeEventListener("focusin", focus);
      bar.removeEventListener("click", click);
    });
  });
  return (
    <div
      ref={bar}
      class="note"
      data-area="note"
      classList={{
        expanded: props.expanded && more(),
        "expandable pressable": more(),
      }}
    >
      <Markdown text={props.text} events={events} />
      <Show when={more()}>
        <span class="noteActions">
          <button type="button" aria-expanded={props.expanded} onClick={toggle}>
            <Icon name="down" />
            {props.expanded ? "Collapse" : "Expand"}
          </button>
          <Show when={props.expanded && clipped()}>
            <button
              type="button"
              title={tip("Show the whole note", "read_note")}
              onClick={props.whole}
            >
              Show all
            </button>
          </Show>
        </span>
      </Show>
    </div>
  );
}

function ranges(lines?: Interval[]) {
  return lines?.map(([a, b]) => (a === b ? a : `${a}–${b}`)).join(", ");
}
function Tick(props: {
  label: string;
  checked: boolean;
  mixed?: boolean;
  // What the box ticks. An amendment can put something else in the same row,
  // and another window can tick it during a press.
  target?: Target;
  change: () => void;
}) {
  let box!: HTMLInputElement;
  const target = () => JSON.stringify([props.target, props.checked]);
  let pressed: string | undefined;
  // The box shows what the list says. A click only asks for a change.
  const show = () => {
    box.checked = props.checked;
    box.indeterminate = !!props.mixed;
  };
  createEffect(show);
  return (
    <label
      onPointerDown={() => {
        pressed = target();
      }}
    >
      <input
        type="checkbox"
        ref={box}
        aria-label={props.label}
        onKeyDown={(e) => {
          if (e.key === " " && !e.repeat) pressed = target();
        }}
        onChange={() => {
          show();
          const same = (pressed ?? target()) === target();
          pressed = undefined;
          if (same) props.change();
        }}
      />
    </label>
  );
}
export function Reading(props: {
  title?: string;
  items: Item[];
  checks: Checks;
  partial?: Ticks;
  range?: Pick<ItemRange, "side" | "first" | "last">;
  threads: Thread[];
  changed: string[];
  // Those of the changed files in a comparison of two revisions.
  touched?: string[];
  selected?: string;
  editable: boolean;
  hidden: boolean;
  toggle: () => void;
  open: (item: Item, keyboard: boolean) => void;
  openRange: (item: Item, range: ItemRange) => void;
  check: (item: Item, read: boolean, range?: ItemRange) => void;
  remove: (item: Item) => void;
  add: () => void;
}) {
  const [expanded, setExpanded] = starting("viewer.reading_list");
  // An entry unfolds its ranges when it is first opened and stays that way,
  // so opening another one does not move the rows above it.
  const [unfolded, setUnfolded] = createSignal<Record<string, boolean>>({});
  createEffect(() => {
    const id = props.selected;
    if (id) setUnfolded((all) => ({ [id]: true, ...all }));
  });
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
  // Files of the same name are told apart by the folders they do not share.
  const folders = createMemo(() => {
    const names = new Map<string, Set<string>>();
    for (const { target } of props.items) {
      const name = basename(target.path);
      names.set(name, (names.get(name) ?? new Set()).add(target.path));
    }
    const result = new Map<string, string>();
    for (const paths of names.values()) {
      if (paths.size < 2) continue;
      const split = [...paths].map((path) => path.split("/").slice(0, -1));
      const tail = (n: number) => split.map((p) => p.slice(-n).join("/"));
      let n = 1;
      while (new Set(tail(n)).size < paths.size) n++;
      [...paths].forEach((path, i) => void result.set(path, tail(n)[i]));
    }
    return result;
  });
  const folder = (path = "") => {
    const place = path.split("/").slice(0, -1);
    const shown = behaviour("viewer.list_paths");
    if (shown === "path") return place.join("/");
    const apart = folders().get(path);
    return shown === "folder" ? (apart ?? place.at(-1)) : apart;
  };
  const count = () =>
    props.items.filter((item) => checked(props.checks, item)).length;
  return (
    <section class="reading" data-area="reading-list">
      <div class="cap bar">
        <Heading
          title="Reading list"
          expanded={expanded()}
          toggle={() => setExpanded(!expanded())}
        >
          <span class="progress">
            <Count n={count()} total={props.items.length} unit="read" />
          </span>
        </Heading>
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
            const here = () => {
              const target = item()?.target;
              return target && present(target);
            };
            const read = () => Object.hasOwn(props.checks, id);
            const parts = createMemo(() => {
              const value = item();
              return value
                ? itemRanges(value, props.checks, props.partial)
                : [];
            });
            const ticked = () => parts().filter((r) => r.read).length;
            const open = () => !!parts().length && unfolded()[id] === true;
            const openThreads = createMemo(
              () =>
                props.threads.filter((t) => {
                  const a = t.anchor.data,
                    row = here();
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
                here()?.base_lines ? `−${ranges(here()?.base_lines)}` : "",
                ranges(here()?.lines),
              ]
                .filter(Boolean)
                .join(" · ");
            let row!: HTMLDivElement;
            let group: HTMLDivElement | undefined;
            createEffect(() => {
              if (props.selected === id && expanded())
                queueMicrotask(() => {
                  group?.scrollIntoView({ block: "nearest" });
                  row.scrollIntoView({ block: "nearest" });
                });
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
                  <Tick
                    label={`Read ${target()?.missing ? "missing item " : ""}${target()?.path} ${range()}`}
                    checked={read()}
                    mixed={!read() && ticked() > 0}
                    target={target()}
                    change={() => {
                      const value = item();
                      if (value) props.check(value, !read());
                    }}
                  />
                  <button
                    type="button"
                    class="itemLink"
                    aria-current={props.selected === id ? "true" : undefined}
                    onClick={(event) => {
                      const value = item();
                      if (value) props.open(value, event.detail === 0);
                    }}
                  >
                    <span
                      class="cut"
                      onPointerEnter={(e) =>
                        nameTip(e.currentTarget, target()?.path ?? "")
                      }
                    >
                      {basename(target()?.path ?? "")}
                    </span>
                    <Show when={folder(target()?.path)}>
                      {(folder) => (
                        <small class="folder cut" title={folder()}>
                          <bdi dir="ltr">{folder()}</bdi>
                        </small>
                      )}
                    </Show>
                    <small class={parts().length ? "spoken" : "cut"}>
                      {range()}
                    </small>
                    <Show when={openThreads()}>
                      <small class="warning" title="Open threads">
                        ● {openThreads()}
                      </small>
                    </Show>
                    <Show
                      when={target()?.missing}
                      fallback={
                        <Show
                          when={
                            props.touched?.includes(id) ??
                            (!read() && props.changed.includes(id))
                          }
                        >
                          <small class="warning">Changed</small>
                        </Show>
                      }
                    >
                      <small class="warning">Missing</small>
                    </Show>
                  </button>
                  <Show when={parts().length}>
                    <button
                      type="button"
                      class="fold"
                      aria-expanded={open()}
                      aria-label={`Ranges of ${target()?.path}, ${ticked()} of ${parts().length} read`}
                      onClick={() =>
                        setUnfolded((all) => ({ ...all, [id]: !open() }))
                      }
                    >
                      {`${ticked()}/${parts().length}`}
                      <Icon name="arrow" />
                    </button>
                  </Show>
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
                <Show when={open()}>
                  <div
                    ref={group}
                    class="itemRanges"
                    classList={{ grouped: !!item()?.section }}
                  >
                    <Index each={parts()}>
                      {(part) => {
                        const lines = () =>
                          ranges([[part().first, part().last]]) ?? "";
                        const current = () =>
                          props.selected === id &&
                          props.range?.side === part().side &&
                          props.range.first === part().first &&
                          props.range.last === part().last;
                        return (
                          <div
                            class="rangeRow"
                            classList={{
                              current: current(),
                              read: part().read,
                            }}
                          >
                            <Tick
                              label={`Read ${target()?.path} ${part().side} ${lines()}`}
                              checked={part().read}
                              target={target()}
                              change={() => {
                                const value = item();
                                if (value)
                                  props.check(value, !part().read, part());
                              }}
                            />
                            <button
                              type="button"
                              aria-current={current() ? "true" : undefined}
                              onClick={() => {
                                const value = item();
                                if (value) props.openRange(value, part());
                              }}
                            >
                              {lines()}
                              <Show when={part().side === "base"}>
                                <small>Base</small>
                              </Show>
                              <Show when={part().gone}>
                                <small class="warning">Missing</small>
                              </Show>
                            </button>
                          </div>
                        );
                      }}
                    </Index>
                  </div>
                </Show>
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
