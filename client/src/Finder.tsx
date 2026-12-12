import { createMemo, createSignal, For, onCleanup, onMount } from "solid-js";
import { type Comparison, request } from "./api";
import { Overlay } from "./Overlay";
import type { FileInfo } from "./viewer/rows";

function score(path: string, query: string) {
  const name = path.toLowerCase();
  let at = -1,
    total = 0;
  for (const ch of query) {
    const next = name.indexOf(ch, at + 1);
    if (next < 0) return -1;
    total += next === at + 1 ? 8 : 1;
    if (next === 0 || "/_.-".includes(name[next - 1])) total += 10;
    at = next;
  }
  return (
    total + (name.slice(name.lastIndexOf("/") + 1).includes(query) ? 30 : 0)
  );
}
export function Finder(props: {
  snapshot: Comparison;
  open: (path: string) => void;
  close: () => void;
}) {
  const [files, setFiles] = createSignal<FileInfo[]>([]);
  const [text, setText] = createSignal("");
  const [message, setMessage] = createSignal("Loading…");
  const [index, setIndex] = createSignal(0);
  const stop = new AbortController();
  onCleanup(() => stop.abort());
  onMount(() => {
    async function load() {
      let offset: number | null = 0;
      while (offset !== null) {
        const page: { files: FileInfo[]; next: number | null } = await request(
          "file_tree",
          { ...props.snapshot, limit: 4096, offset },
          stop.signal,
        );
        setFiles((items) =>
          items.concat(
            page.files.filter((f) => f.after && f.after.mode !== 40960),
          ),
        );
        offset = page.next;
      }
      setMessage("No matching files");
    }
    load().catch((e) => setMessage(e.message));
  });
  const matches = createMemo(() => {
    const query = text().toLowerCase();
    return files()
      .map((file) => ({ file, rank: score(file.path, query) }))
      .filter((m) => m.rank >= 0)
      .sort(
        (a, b) =>
          Number(!!b.file.status) - Number(!!a.file.status) ||
          b.rank - a.rank ||
          a.file.path.length - b.file.path.length,
      )
      .slice(0, 100);
  });
  function choose(i: number) {
    const match = matches()[i];
    if (match) {
      props.close();
      props.open(match.file.path);
    }
  }
  return (
    <Overlay title="Find a file" close={props.close}>
      <input
        data-first
        aria-label="Find a file"
        placeholder="Type part of a file name or path"
        onInput={(e) => {
          setText(e.currentTarget.value);
          setIndex(0);
        }}
        onKeyDown={(e) => {
          if (e.isComposing) return;
          if (e.key === "Enter") choose(index());
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            setIndex((i) =>
              Math.max(
                0,
                Math.min(
                  i + (e.key === "ArrowUp" ? -1 : 1),
                  matches().length - 1,
                ),
              ),
            );
            e.currentTarget.parentElement
              ?.querySelector(".chosen")
              ?.scrollIntoView({ block: "nearest" });
          }
        }}
      />
      <div class="finder">
        <For each={matches()} fallback={<div class="hint">{message()}</div>}>
          {(match, i) => (
            <button
              type="button"
              class="option"
              classList={{ chosen: index() === i() }}
              onClick={() => choose(i())}
            >
              <span class="cut">{match.file.path}</span>
              <small>{match.file.status}</small>
            </button>
          )}
        </For>
      </div>
    </Overlay>
  );
}
