import {
  createEffect,
  createMemo,
  createSignal,
  For,
  Index,
  on,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";
import { opens } from "./active";
import {
  basename,
  type Checks,
  checked,
  type Interval,
  type Item,
  type ItemRange,
  itemRanges,
  type ListDestination,
  type ListSummary,
  present,
  request,
  type Target,
  type Ticks,
} from "./api";
import { behaviour, starting } from "./behaviour";
import { Count } from "./Count";
import { tip } from "./commands";
import { type Thread, within } from "./comments/model";
import { Heading } from "./Heading";
import { Icon } from "./Icon";
import { when, writer } from "./Launcher";
import { Markdown, type MarkdownEvent, noteEvents } from "./Markdown";
import { Menu } from "./Menu";
import { NotePane, noteMoved, paneRoom, setNotePlace } from "./NotePane";
import { nameTip } from "./nameTip";
import { Keys, Overlay } from "./Overlay";

// Closed, a note has a place of fixed height in the bar. Open, it is a pane over the
// code, which opens from there. Undefined opens it by itself where there is room.
export type NoteView = boolean | undefined;
export interface NoteCard {
  // What the button and its key do.
  toggle: () => void;
  // Where the card is, or would be. None for a note that fits its place in the bar.
  box: () => DOMRect | undefined;
}
export function Note(props: {
  text: string;
  // What the note is about.
  name: string;
  events?: MarkdownEvent[];
  view: NoteView;
  // It is open without a person asking for it.
  unasked: boolean;
  show: (view: NoteView) => void;
  // The code takes over the focus from the card.
  close: () => void;
  bind: (card?: NoteCard) => void;
  // It has another size, or another place.
  sized: () => void;
  fail: (error: unknown) => void;
}) {
  let frame!: HTMLDivElement;
  let card!: HTMLDivElement;
  // A refresh sends the same document again. Rebuilding it would drop a
  // selection in the note. A changed text mounts a new Note.
  const events = untrack(() => props.events ?? noteEvents(props.text));
  const [more, setMore] = createSignal(false);
  // A pane that was moved shows the short notes too, which fit their place in the bar.
  const pane = () => more() || (!!props.view && noteMoved());
  const open = () => !!props.view && pane();
  // It was open for the entry before. The keys that move stay with the code then.
  let came = untrack(() => props.view === true);
  createEffect(() => {
    if (props.view) return;
    came = false;
    // It opens at the top right again.
    setNotePlace();
  });
  createEffect(() => {
    if (!open()) return;
    opens(frame, props.close, {
      scrolls: ".note",
      behind: props.unasked || came,
    });
  });
  onMount(() => {
    props.bind({
      toggle() {
        if (!pane()) return;
        if (props.view) return props.close();
        props.show(true);
        // The keys scroll it.
        card.focus({ preventScroll: true });
      },
      box() {
        measure();
        if (!more()) return;
        const was = card.classList.contains("expanded");
        card.classList.add("expanded");
        const box = frame.getBoundingClientRect();
        if (!was) card.classList.remove("expanded");
        return box;
      },
    });
    const slot = card.closest<HTMLElement>(".noteSlot") as HTMLElement;
    const head = slot.parentElement as HTMLElement;
    const body = card.firstElementChild as HTMLElement;
    // How high it can be: a few lines of the code stay below it, also over a second
    // pane at the bottom. One that was moved has all of the window.
    let main: Element | null = null;
    function reach() {
      const { top } = slot.getBoundingClientRect();
      const bottom = main?.getBoundingClientRect().bottom;
      if (noteMoved()) {
        const room = paneRoom(frame);
        slot.style.setProperty("--card-most", `${room.bottom - room.top}px`);
        slot.style.setProperty("--card-widest", `${room.right - room.left}px`);
      } else if (bottom)
        slot.style.setProperty(
          "--card-most",
          `max(5rem, ${bottom - top}px - 4rem)`,
        );
    }
    const reaches = new ResizeObserver(reach);
    createEffect(
      on(
        noteMoved,
        () => {
          measure();
        },
        { defer: true },
      ),
    );
    function measure() {
      const now = document.querySelector(".mainPane");
      if (now && now !== main) {
        main = now;
        reaches.observe(now);
      }
      const { paddingTop } = getComputedStyle(card);
      const room = slot.clientHeight - 2 * parseFloat(paddingTop);
      // Its edge can be told from the one of the side panel, and grabbed. A card
      // with a row of its own has no panel beside it.
      const widest = Math.max(slot.offsetWidth, head.clientWidth - 24);
      slot.style.setProperty("--card-widest", `${widest}px`);
      card.style.setProperty("--room", `${room}px`);
      slot.style.setProperty("--slot-height", `${slot.offsetHeight}px`);
      reach();
      // The buttons must never be the reason that a note needs them. The text can be
      // shorter meanwhile, which would leave the note scrolled less far.
      const { scrollTop } = card;
      const { left, top } = frame.style;
      frame.style.left = frame.style.top = "";
      card.classList.add("measuring");
      const hidden =
        !!body.querySelector("[data-diagram], .md-diagram") ||
        body.scrollHeight > body.clientHeight + 1 ||
        body.scrollWidth > body.clientWidth;
      card.classList.remove("measuring");
      Object.assign(frame.style, { left, top });
      card.scrollTop = scrollTop;
      setMore(hidden);
      // A narrower window does not open it then, unless a person did before.
      if (!hidden && props.unasked) props.show(false);
    }
    function sized() {
      measure();
      props.sized();
    }
    const resize = new ResizeObserver(sized);
    resize.observe(slot);
    resize.observe(head);
    window.addEventListener("resize", sized);
    // Code colours, and a long list's formatting, arrive later without a size change.
    const content = new MutationObserver(sized);
    content.observe(body, { childList: true });
    // The text stays where it is, so a double click still marks a word.
    // A drag marks text in the closed one too.
    function click({ target, detail }: MouseEvent) {
      if (
        more() &&
        !open() &&
        !(target as Element).closest("button, a, .md-link") &&
        (detail > 1 || document.getSelection()?.isCollapsed)
      )
        props.show(true);
    }
    // Tab can reach a link in a part of the note that is not shown. The browser has
    // scrolled to it by the closed height, so the open note does that again.
    function focus({ target }: FocusEvent) {
      const link = target as Element;
      if (!more() || open() || !link.matches("a:focus-visible")) return;
      props.show(true);
      const [at, box] = [link, card].map((el) => el.getBoundingClientRect());
      card.scrollTop += (at.top + at.bottom - box.top - box.bottom) / 2;
    }
    card.addEventListener("focusin", focus);
    frame.addEventListener("click", click);
    onCleanup(() => {
      props.bind();
      window.removeEventListener("resize", sized);
      resize.disconnect();
      reaches.disconnect();
      content.disconnect();
    });
  });
  return (
    <div
      class="noteFrame"
      data-area="note"
      classList={{ pressable: more() && !open() }}
      ref={frame}
    >
      {/* Only an open note shows these. */}
      <Show when={pane()}>
        <NotePane
          name={props.name}
          pane={() => frame}
          keep={() => props.show(true)}
          fail={props.fail}
        />
      </Show>
      <div
        ref={card}
        class="note"
        tabindex="-1"
        classList={{ expanded: open(), expandable: more() && !open() }}
      >
        <Markdown text={props.text} events={events} />
      </div>
      {/* It is the same one open and closed, and its key too. */}
      <Show when={pane()}>
        <button
          type="button"
          aria-expanded={open()}
          title={tip(
            open() ? "Back to the bar" : "Open the note over the code",
            "read_note",
          )}
          onClick={() => props.show(!open())}
        >
          <Keys id="read_note" first />
          <Icon name="down" />
          {/* Both words have the same place, so that the key stays where it is. */}
          <span class="either">
            <span inert={open()}>Expand</span>
            <span inert={!open()}>Collapse</span>
          </span>
        </button>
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
  // Those of the repository, and the one that is open.
  lists: ListSummary[];
  list?: string;
  openList: (id: string) => void;
  removeList: (list: ListSummary) => void;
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
  // The rows of the menu stay as they are from a removal until it closes, so that
  // another click at the same place meets no other list.
  const [removing, setRemoving] = createSignal<ListSummary[]>();
  const rows = () => removing() ?? props.lists;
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
        <Show
          when={rows().length > 1}
          fallback={
            <Show when={props.title && props.title !== "Reading list"}>
              <h3>{props.title}</h3>
            </Show>
          }
        >
          <h3>
            <Lists
              title={props.title}
              lists={props.lists}
              rows={rows()}
              closed={() => setRemoving()}
              list={props.list}
              open={props.openList}
              remove={(list) => {
                setRemoving(rows());
                props.removeList(list);
              }}
            />
          </h3>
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
                    t.comments.every((c) => c.draft)
                  )
                    return false;
                  return within(a, row);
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
                  class="item pressable"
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
                            class="rangeRow pressable"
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

// The title of the list, with the others under it.
function Lists(props: {
  title?: string;
  lists: ListSummary[];
  rows: ListSummary[];
  list?: string;
  open: (id: string) => void;
  remove: (list: ListSummary) => void;
  closed: () => void;
}) {
  return (
    <Menu
      id="lists"
      class="listTitle"
      closed={props.closed}
      label={`Reading lists: ${props.title}`}
      button={
        <>
          <span>{props.title}</span>
          <Icon name="down" />
        </>
      }
    >
      {/* By their ids, so that a row keeps the focus when its count changes. */}
      <For each={props.rows.map((l) => l.list_id)}>
        {(id) => {
          const listed = () => props.lists.find((l) => l.list_id === id);
          const list = () =>
            listed() ?? props.rows.find((l) => l.list_id === id);
          return (
            <div class="listRow">
              <button
                type="button"
                role="menuitemradio"
                aria-checked={id === props.list}
                aria-disabled={!listed()}
                tabindex="-1"
                onClick={(e) => {
                  if (!listed()) return;
                  e.currentTarget.closest<HTMLElement>(".menu")?.hidePopover();
                  props.open(id);
                }}
              >
                <Icon name="check" />
                <span>
                  {list()?.title}
                  <small>
                    {writer(list())} · {when(list()?.at ?? 0)}
                  </small>
                </span>
                <Count
                  n={list()?.read ?? 0}
                  total={list()?.total ?? 0}
                  unit="read"
                />
              </button>
              <button
                type="button"
                role="menuitem"
                data-beside
                aria-disabled={!listed()}
                tabindex="-1"
                title="Remove this list, with its ticks and your entries"
                aria-label={`Remove ${list()?.title}`}
                onClick={() => {
                  const gone = listed();
                  if (gone) props.remove(gone);
                }}
              >
                <Icon name="close" />
              </button>
            </div>
          );
        }}
      </For>
    </Menu>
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
