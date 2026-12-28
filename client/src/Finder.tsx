import {
  batch,
  createEffect,
  createSignal,
  createUniqueId,
  For,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { type Comparison, request } from "./api";
import { choice } from "./commands";
import { candidate, type File, find } from "./fuzzy";
import { sameSnapshot } from "./locations";
import { Overlay } from "./Overlay";
import type { FileInfo } from "./viewer/rows";

// The files of the last snapshot. The window then opens with them.
let kept: { snapshot: Comparison; files: File[] } | undefined;

export function Finder(props: {
  snapshot: Comparison;
  open: (path: string) => void;
  close: () => void;
}) {
  let files: File[] = [];
  const [matches, setMatches] = createSignal<ReturnType<typeof find>>([]);
  // A closed window fades out beside one just opened, so ids differ in each.
  const listId = createUniqueId();
  // Named by file, not by position, so that another file taking the selected
  // position is announced. An id cannot hold a space.
  const optionId = (path: string) => `${listId}-${encodeURIComponent(path)}`;
  let query = "",
    moved = false,
    // Enter came before the files of this version, and opens a file with them.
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
  // Another snapshot can come while the window is open. What is typed stays, and
  // the old list until the new one is there.
  createEffect(() => {
    const { snapshot } = props;
    const stop = new AbortController();
    onCleanup(() => stop.abort());
    function show(next: File[]) {
      const path = moved ? matches()[index()]?.file.path : undefined;
      const selected = next.find((f) => f.path === path);
      files = next;
      const found = find(files, query, selected);
      batch(() => {
        setOld(false);
        setMessage("No matching files");
        setMatches(found);
        setIndex(
          Math.max(
            0,
            found.findIndex((m) => m.file === selected),
          ),
        );
      });
      // The file that was chosen can be gone.
      const opens = waiting && moved === !!selected;
      moved = !!selected;
      waiting = false;
      if (opens) choose(index());
    }
    if (kept && sameSnapshot(kept.snapshot, snapshot))
      return untrack(() => show(kept?.files ?? []));
    setOld(files.length > 0);
    setMessage("Loading…");
    request<{ files: FileInfo[] }>(
      "file_tree",
      { ...snapshot, names: true },
      stop.signal,
    )
      .then(({ files }) => {
        kept = { snapshot, files: files.map(candidate) };
        if (!stop.signal.aborted) show(kept.files);
      })
      .catch((e) => stop.signal.aborted || setMessage(e.message));
  });
  const chosen = () => {
    const match = matches()[index()];
    return match && optionId(match.file.path);
  };
  function choose(i: number) {
    const match = matches()[i];
    if (!match) return;
    props.close();
    props.open(match.file.path);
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
          if (id === "open") {
            waiting = message() === "Loading…";
            if (!waiting) choose(index());
          } else {
            moved = matches().length > 0;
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
