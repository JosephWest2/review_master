import {
  batch,
  createEffect,
  createSignal,
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { type Comparison, request } from "./api";
import { Choices } from "./Choices";
import { candidate, type File, find } from "./fuzzy";
import { sameSnapshot } from "./locations";
import { Overlay, type SymbolBox } from "./Overlay";
import type { FileInfo } from "./viewer/rows";

// The files of the last snapshot, with those that the comparison deletes. The window then opens with them.
let kept: { snapshot: Comparison; files: File[] } | undefined;

export function Finder(props: {
  snapshot: Comparison;
  open: (path: string) => void;
  close: () => void;
  symbols: (id: SymbolBox) => void;
}) {
  let files: File[] = [];
  const [matches, setMatches] = createSignal<ReturnType<typeof find>>([]);
  let query = "",
    // Enter came before the files of this version, and opens a file with them.
    waiting = false;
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
      // What is highlighted stays so, because the person has seen it.
      const path = matches()[index()]?.file.path;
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
      // That file can be gone.
      const opens = waiting && !path === !selected;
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
  function choose(i: number) {
    const match = matches()[i];
    if (!match) return;
    props.close();
    props.open(match.file.path);
  }
  return (
    <Overlay
      class="lookup"
      title="Find a file"
      close={props.close}
      symbols={props.symbols}
    >
      <Choices
        label="Find a file"
        list="Matching files"
        placeholder="Type part of a file name or path"
        matches={matches()}
        none={message()}
        index={index}
        setIndex={setIndex}
        name={({ file }) => [file.path, file.status].join(" ").trim()}
        title={({ file }) => file.path}
        type={(text) => {
          query = text;
          waiting = false;
          setMatches(find(files, query));
        }}
        key={() => {
          waiting = false;
        }}
        choose={choose}
        enter={(i) => {
          waiting = message() === "Loading…";
          if (!waiting) choose(i);
        }}
      >
        {(match) => (
          <>
            <span class="cut" dir="rtl">
              <bdi dir="ltr">{marked(match.file.path, match.marks)}</bdi>
            </span>
            <small>{match.file.status}</small>
          </>
        )}
      </Choices>
      <Show when={old() && matches().length}>
        <div class="hint" role="status">
          An older version · {message()}
        </div>
      </Show>
    </Overlay>
  );
}

export function marked(path: string, marks: Set<number>) {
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
