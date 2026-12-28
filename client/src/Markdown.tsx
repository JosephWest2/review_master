import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  Show,
} from "solid-js";
import { type Interval, request } from "./api";
import { release } from "./drawings";
import { element, highlight } from "./viewer/paint";
import type { Token } from "./viewer/rows";

export interface MarkdownEvent {
  kind: string;
  tag: string;
  lines: Interval;
  start?: number;
  text: string;
  language?: string;
  tokens?: Token[][];
  checked?: boolean;
  destination?: string;
}
const tags: Record<string, string> = {
  paragraph: "p",
  quote: "blockquote",
  list: "ul",
  item: "li",
  table: "table",
  header: "tr",
  row: "tr",
  cell: "td",
  emphasis: "em",
  strong: "strong",
  strike: "s",
  link: "span",
  code_block: "pre",
  front_matter: "pre",
  h1: "h1",
  h2: "h2",
  h3: "h3",
  h4: "h4",
  h5: "h5",
  h6: "h6",
};

// Documents of the notes around the open entry and of Summary, by their text.
const near = new Map<string, MarkdownEvent[]>();
export const noteEvents = (text: string): MarkdownEvent[] =>
  near.get(text) ?? [
    { kind: "source", tag: "", lines: [1, 1], text } satisfies MarkdownEvent,
  ];
// One at a time, to leave the browser's connections to the file on screen.
export async function readNotes(texts: string[], signal: AbortSignal) {
  for (const text of texts) {
    if (!text || near.has(text)) continue;
    const read = await request<{ events: MarkdownEvent[] }>(
      "markdown",
      { text },
      signal,
    ).catch(() => undefined);
    if (signal.aborted) return;
    if (read) near.set(text, read.events);
    if (near.size > 32) near.delete(near.keys().next().value ?? "");
  }
}

function build(events: MarkdownEvent[], signal: AbortSignal) {
  const root = element("article", "markdown");
  let node = root;
  const stack: MarkdownEvent[] = [];
  for (const event of events) {
    switch (event.kind) {
      case "start": {
        const tag = event.start !== undefined ? "ol" : tags[event.tag];
        // Virtual code rows, cells and reading-list items have their own layout.
        const child = element(tag, `md-${event.tag}`);
        child.dataset.lines = event.lines.join("-");
        if (child instanceof HTMLOListElement && event.start !== undefined)
          child.start = event.start;
        node.append(child);
        node = child;
        stack.push(event);
        break;
      }
      case "end": {
        const start = stack.pop();
        if (start?.destination) node.append(` (${start.destination})`);
        if (start?.language === "mermaid") {
          const pre = node;
          const across = /^\s*(flowchart|graph)\s+(LR|RL)\b/m;
          pre.dataset.diagram = across.test(pre.textContent) ? "wide" : "tall";
          // The fence is already readable, including if the optional renderer fails.
          import("./diagram")
            .then(({ diagram }) => diagram(pre, signal))
            .catch(() => release(pre));
        }
        if (start?.tokens) {
          const lines = node.textContent?.split("\n") ?? [];
          node.replaceChildren();
          lines.forEach((line, i) => {
            const span = element("span", "");
            highlight(span, line, start.tokens?.[i] ?? []);
            if (i) node.append("\n");
            node.append(span);
          });
        }
        node = node.parentElement ?? root;
        break;
      }
      case "task":
        node.append(event.checked ? "☑ " : "☐ ");
        break;
      case "break":
        node.append(document.createElement("br"));
        break;
      case "soft_break":
        node.append(" ");
        break;
      case "rule":
        node.append(document.createElement("hr"));
        break;
      case "source":
        node.append(element("p", "md-source", event.text));
        break;
      case "code":
        node.append(element("code", "", event.text));
        break;
      case "text":
        node.append(event.text);
        break;
    }
  }
  return root;
}
export function Markdown(props: {
  text?: string;
  document?: boolean;
  events?: MarkdownEvent[];
  // Shows the text as it is until its document is there.
  atOnce?: boolean;
}) {
  let host!: HTMLDivElement;
  const [error, setError] = createSignal("");
  const source = createMemo(() => props.text);
  createEffect(() => {
    const text = source();
    const abort = new AbortController();
    onCleanup(() => abort.abort());
    setError("");
    host.replaceChildren();
    const events =
      props.events ?? (text && props.atOnce ? noteEvents(text) : undefined);
    if (events) {
      const doc = build(events, abort.signal);
      host.replaceChildren(doc);
    }
    // A note arrives with its list, before anything has coloured its code or,
    // past the list's allowance, parsed it.
    const plain = events?.some(
      (e) =>
        e.kind === "source" ||
        (e.language && e.language !== "mermaid" && !e.tokens),
    );
    if (!text || (events && !plain)) return;
    request<{ events: MarkdownEvent[] }>("markdown", { text }, abort.signal)
      .then(({ events }) => {
        if (!abort.signal.aborted)
          host.replaceChildren(build(events, abort.signal));
      })
      .catch((err) => {
        if (!abort.signal.aborted && !events) setError(String(err));
      });
  });
  return (
    <>
      <div
        classList={{ document: props.document }}
        ref={host}
        tabindex={props.document ? 0 : undefined}
      />
      <Show when={error()}>
        <div role="alert">
          {error()}
          <pre>{props.text}</pre>
        </div>
      </Show>
    </>
  );
}
