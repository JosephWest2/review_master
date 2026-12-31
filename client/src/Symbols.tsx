import { batch, createEffect, createSignal, onCleanup, Show } from "solid-js";
import { type Comparison, request, type Side } from "./api";
import { Choices } from "./Choices";
import { choice, tip } from "./commands";
import { marked } from "./Finder";
import type { Location } from "./locations";
import { Overlay } from "./Overlay";

interface Name {
  name: string;
  marks: number[];
  kind: string;
  path: string;
  line: number;
  columns: [number, number];
  // Only the base has it.
  removed?: boolean;
}
interface Reply {
  names: Name[];
  total: number;
  // More comes while the project is read.
  pending: boolean;
  // Files that a limit left out.
  unread: number;
  // Not all files could be read, and nobody knows how many.
  incomplete: boolean;
  // Whether the parser reads the names in the file.
  reads: boolean;
}

const same = (a: Name, b?: Name) =>
  a.path === b?.path && a.line === b.line && a.columns[0] === b.columns[0];

// Finds a function, class, method, type or constant by its name, in the open file or
// in all of them. The daemon searches, as a project can have a million names.
export function Symbols(props: {
  snapshot: Comparison;
  // The open file, with its name in the base.
  file?: { path: string; previous?: string | null };
  here: boolean;
  open: (place: Location) => void;
  close: () => void;
}) {
  const [here, setHere] = createSignal(props.here && !!props.file);
  const [query, setQuery] = createSignal("");
  const [reply, setReply] = createSignal<Reply>();
  const [failure, setFailure] = createSignal<string>();
  const [index, setIndex] = createSignal(0);
  // The rows are those of what is typed. Enter waits for them.
  let current = false,
    waiting = false;
  const rows = () => reply()?.names ?? [];
  createEffect(() => {
    const [text, { snapshot, file }] = [query().trim(), props];
    const stop = new AbortController();
    let again = 0;
    onCleanup(() => {
      stop.abort();
      clearTimeout(again);
    });
    current = false;
    setFailure();
    if (!here() && !text) return setReply();
    const names = here() && file && { ...file, previous: file.previous };
    async function ask(more: boolean) {
      try {
        const next = await request<Reply>(
          "symbols",
          { ...snapshot, query: text, ...names },
          stop.signal,
        );
        if (stop.signal.aborted) return;
        // A row that the person went to stays highlighted as more come. The first one
        // is the best of those that are there.
        const seen = more && index() ? rows()[index()] : undefined;
        const at = seen ? next.names.findIndex((row) => same(row, seen)) : 0;
        batch(() => {
          setReply(next);
          setIndex(Math.max(0, at));
        });
        current = true;
        if (next.pending) again = window.setTimeout(() => ask(true), 700);
        // Nobody has seen these rows, and a better one can still come.
        if (waiting && !next.pending) choose(index());
      } catch (e) {
        if (stop.signal.aborted) return;
        batch(() => {
          setReply();
          setFailure((e as Error).message);
        });
      }
    }
    void ask(false);
  });
  function choose(i: number) {
    waiting = false;
    const row = rows()[i];
    if (!row) return;
    const { path, line, columns } = row;
    const side: Side = row.removed ? "base" : "head";
    props.close();
    props.open({
      target: {
        path,
        [side === "base" ? "base_lines" : "lines"]: [[line, line]],
      },
      column: columns[0],
      lastColumn: columns[1],
    });
  }
  function look(only: boolean) {
    if (only && !props.file) return;
    waiting = false;
    setHere(only);
  }
  const none = () => {
    const wrong = failure();
    if (wrong) return wrong;
    if (!here() && !query().trim()) return "Type part of a name";
    const found = reply();
    if (!found) return "Loading…";
    if (found.pending)
      return "Still reading the project. Names come as it goes on.";
    if (!found.reads)
      return "The parser does not read the names in this kind of file.";
    if (here() && found.unread)
      return "The names in this file are not known. It is too large or took too long.";
    if (here()) return "No matching names in this file";
    const left = found.unread
      ? ` Files that were not read: ${found.unread}.`
      : found.incomplete
        ? " Not all files could be read."
        : "";
    return `No matching names in the languages that the parser reads.${left}`;
  };
  const hint = () => {
    const found = reply();
    if (!found?.names.length) return "";
    const more = found.total - found.names.length;
    return [
      more > 0 && `The first ${found.names.length} of ${found.total}`,
      found.pending && "Still reading the project. More names can come.",
    ]
      .filter(Boolean)
      .join(" · ");
  };
  const place = ({ path, line }: Name) =>
    here() ? `line ${line}` : `${path}:${line}`;
  const kind = (row: Name) => row.kind + (row.removed ? " · removed" : "");
  return (
    <Overlay class="lookup" title="Find a symbol" close={props.close}>
      <search
        onKeyDown={(e) => {
          const id = choice(e, "find_symbol", "file_symbols");
          if (!id) return;
          e.preventDefault();
          look(id === "file_symbols");
        }}
      >
        <div class="segment">
          <button
            type="button"
            aria-pressed={here()}
            // Typing goes on in the field after a press here.
            onMouseDown={(e) => e.preventDefault()}
            disabled={!props.file}
            title={tip("Names in the open file", "file_symbols")}
            onClick={() => look(true)}
          >
            File
          </button>
          <button
            type="button"
            aria-pressed={!here()}
            onMouseDown={(e) => e.preventDefault()}
            title={tip("Names in all files", "find_symbol")}
            onClick={() => look(false)}
          >
            All files
          </button>
        </div>
        <Choices
          label={here() ? "Find a symbol in the file" : "Find a symbol"}
          list="Matching names"
          placeholder="Function, class, method, type or constant"
          matches={rows()}
          none={none()}
          index={index}
          setIndex={setIndex}
          name={(row) => [row.name, kind(row), row.path, row.line].join(" ")}
          title={(row) => `${row.name} · ${row.path}:${row.line}`}
          type={(text) => {
            waiting = false;
            setQuery(text);
          }}
          key={() => {
            waiting = false;
          }}
          choose={choose}
          enter={(i) => {
            waiting = !current;
            if (current) choose(i);
          }}
        >
          {(row) => (
            <>
              <span class="cut">
                {marked(row.name, new Set(row.marks))}{" "}
                <small>{kind(row)}</small>
              </span>
              <small class="cut" dir="rtl">
                <bdi dir="ltr">{place(row)}</bdi>
              </small>
            </>
          )}
        </Choices>
        <Show when={hint()}>
          {(text) => (
            <div class="hint" role="status">
              {text()}
            </div>
          )}
        </Show>
      </search>
    </Overlay>
  );
}
