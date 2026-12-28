import {
  createEffect,
  createSignal,
  createUniqueId,
  For,
  onCleanup,
  Show,
} from "solid-js";
import { type Comparison, request } from "./api";
import { choice } from "./commands";
import { candidate, find } from "./fuzzy";
import { Overlay } from "./Overlay";
import type { FileInfo } from "./viewer/rows";

export function Finder(props: {
  snapshot: Comparison;
  open: (path: string) => void;
  close: () => void;
}) {
  const files: ReturnType<typeof candidate>[] = [];
  const [matches, setMatches] = createSignal<ReturnType<typeof find>>([]);
  // A closed window fades out beside one just opened, so ids differ in each.
  const listId = createUniqueId();
  // Named by file, not by position, so that another file taking the selected
  // position is announced. An id cannot hold a space.
  const optionId = (path: string) => `${listId}-${encodeURIComponent(path)}`;
  let query = "",
    moved = false,
    // Enter came before any match. The next page that has one opens it.
    waiting = false;
  let list!: HTMLDivElement;
  createEffect(() => {
    matches();
    index();
    queueMicrotask(() =>
      list.querySelector(".chosen")?.scrollIntoView({ block: "nearest" }),
    );
  });
  const [message, setMessage] = createSignal("Loading…");
  const [index, setIndex] = createSignal(0);
  // The list is that of the version before.
  const [old, setOld] = createSignal(false);
  // Another snapshot can come while the window is open. What is typed stays.
  createEffect(() => {
    const snapshot = props.snapshot;
    const stop = new AbortController();
    onCleanup(() => stop.abort());
    // The old list stays until all of the new one is there, and a file that was
    // chosen in it stays chosen.
    const again = files.length > 0;
    const read: typeof files = [];
    setOld(again);
    setMessage("Loading…");
    async function load() {
      let offset: number | null = 0;
      while (offset !== null) {
        const page: { files: FileInfo[]; next: number | null } = await request(
          "file_tree",
          { ...snapshot, limit: 4096, offset },
          stop.signal,
        );
        const added = page.files
          .filter((f) => f.after && f.after.mode !== 40960)
          .map(candidate);
        offset = page.next;
        read.push(...added);
        if (again && offset !== null) continue;
        if (again) files.length = 0;
        setOld(false);
        for (const file of again ? read : added) files.push(file);
        const path = moved ? matches()[index()]?.file.path : undefined;
        // Only the current leaders can survive another page.
        const pool = again
          ? read
          : matches()
              .map((m) => m.file)
              .concat(added);
        const selected = pool.find((f) => f.path === path);
        moved = !!selected;
        const next = find(pool, query, selected);
        setMatches(next);
        setIndex(
          Math.max(
            0,
            next.findIndex((m) => m.file === selected),
          ),
        );
        if (waiting && next.length) return choose(index());
      }
      setMessage("No matching files");
    }
    load().catch((e) => stop.signal.aborted || setMessage(e.message));
  });
  const chosen = () => {
    const match = matches()[index()];
    return match && optionId(match.file.path);
  };
  function choose(i: number) {
    const match = matches()[i];
    waiting = !match;
    if (match) {
      props.close();
      props.open(match.file.path);
    }
  }
  return (
    <Overlay class="lookup" title="Find a file" close={props.close}>
      <input
        data-first
        role="combobox"
        aria-label="Find a file"
        aria-autocomplete="list"
        aria-controls={listId}
        aria-expanded={matches().length > 0}
        aria-activedescendant={chosen()}
        placeholder="Type part of a file name or path"
        onInput={(e) => {
          query = e.currentTarget.value;
          moved = waiting = false;
          setMatches(find(files, query));
          setIndex(0);
        }}
        onKeyDown={(e) => {
          const id = choice(e, "open", "choose_previous", "choose_next");
          if (!id) return;
          e.preventDefault();
          if (id === "open") choose(index());
          else {
            moved = true;
            waiting = false;
            setIndex((i) =>
              Math.max(
                0,
                Math.min(
                  i + (id === "choose_previous" ? -1 : 1),
                  matches().length - 1,
                ),
              ),
            );
          }
        }}
      />
      <div
        class="finder"
        id={listId}
        role="listbox"
        // Otherwise a list that scrolls is a Tab stop of its own.
        tabindex="-1"
        aria-label="Matching files"
        ref={list}
        // Typing and the arrow keys go on in the field after a press here.
        onMouseDown={(e) => e.preventDefault()}
      >
        <For each={matches()} fallback={<div class="hint">{message()}</div>}>
          {(match, i) => (
            <button
              type="button"
              role="option"
              tabindex="-1"
              id={optionId(match.file.path)}
              aria-selected={index() === i()}
              class="option"
              aria-label={[match.file.path, match.file.status].join(" ").trim()}
              title={match.file.path}
              classList={{ chosen: index() === i() }}
              onClick={() => choose(i())}
            >
              <span class="cut" dir="rtl">
                <bdi dir="ltr">{marked(match.file.path, match.marks)}</bdi>
              </span>
              <small>{match.file.status}</small>
            </button>
          )}
        </For>
      </div>
      <Show when={old() && matches().length}>
        <div class="hint" role="status">
          An older version · {message()}
        </div>
      </Show>
    </Overlay>
  );
}

function marked(path: string, marks: Set<number>) {
  const chars = Array.from(path);
  const parts = [];
  let start = 0;
  for (let i = 1; i <= chars.length; i++) {
    if (i < chars.length && marks.has(i) === marks.has(start)) continue;
    const part = chars.slice(start, i).join("");
    parts.push(marks.has(start) ? <mark>{part}</mark> : part);
    start = i;
  }
  return parts;
}
