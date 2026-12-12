import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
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
import { Overlay } from "./Overlay";

function ranges(lines?: Interval[]) {
  return lines?.map(([a, b]) => (a === b ? a : `${a}–${b}`)).join(", ");
}
export function Reading(props: {
  repository?: boolean;
  title?: string;
  items: Item[];
  checks: Checks;
  threads: Thread[];
  changed: string[];
  selected?: string;
  editable: boolean;
  hidden: boolean;
  toggle: () => void;
  open: (item: Item) => void;
  check: (item: Item, read: boolean) => void;
  remove: (item: Item) => void;
  add: () => void;
  rubric: () => void;
  warning: boolean;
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
        <Show when={!props.repository}>
          <button
            type="button"
            aria-label="Rubric and policy"
            title="Rubric and policy"
            classList={{ warning: props.warning }}
            onClick={props.rubric}
          >
            <Icon name="book" />
          </button>
        </Show>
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
                    onClick={() => {
                      const value = item();
                      if (value) props.open(value);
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
