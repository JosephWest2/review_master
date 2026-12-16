import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  Show,
} from "solid-js";
import { type Interval, request } from "./api";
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
  h1: "h1",
  h2: "h2",
  h3: "h3",
  h4: "h4",
  h5: "h5",
  h6: "h6",
};

function webLink(destination?: string) {
  // URL.parse also accepts shorthand such as https:host and https:///host.
  if (!destination || !/^https?:\/\/[^/\\]/i.test(destination)) return;
  const url = URL.parse(destination);
  if (!url || url.username || url.password || url.origin === location.origin)
    return;
  const link = document.createElement("a");
  link.className = "md-link";
  link.href = url.href;
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  // Following a link inside a note, answer or location must leave it alone.
  link.addEventListener("click", (event) => {
    if (link.hasAttribute("href")) event.stopPropagation();
  });
  return link;
}

// Location titles and reasons are single-line previews. A clipped anchor
// still accepts clicks and Tab, even if its entire destination is hidden.
function previewLinks(host: HTMLElement, signal: AbortSignal) {
  const preview = host.closest(".cut");
  if (!preview) return;
  const links = host.querySelectorAll<HTMLAnchorElement>("a[href]");
  if (!links.length) return;
  const urls = new Map<Element, string>();
  const observer = new IntersectionObserver(
    (entries) => {
      for (const { target, intersectionRatio } of entries) {
        const url = urls.get(target);
        if (url && intersectionRatio === 1) target.setAttribute("href", url);
        else target.removeAttribute("href");
      }
    },
    { root: preview.closest("button") ?? preview, threshold: 1 },
  );
  for (const link of links) {
    urls.set(link, link.href);
    link.removeAttribute("href");
    observer.observe(link);
  }
  signal.addEventListener("abort", () => observer.disconnect());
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
        const link = event.tag === "link" ? webLink(event.destination) : null;
        const child = link ?? element(tag, `md-${event.tag}`);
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
        if (start?.destination && node.textContent !== start.destination)
          node.append(` (${start.destination})`);
        if (start?.language === "mermaid") {
          const pre = node;
          // The fence is already readable, including if the optional renderer fails.
          import("./diagram")
            .then(({ diagram }) => diagram(pre, signal))
            .catch(() => {});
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
  line?: number;
  document?: boolean;
  events?: MarkdownEvent[];
}) {
  let host!: HTMLDivElement;
  const [error, setError] = createSignal("");
  const source = createMemo(() => props.text);
  createEffect(() => {
    const text = source(),
      line = props.line;
    const abort = new AbortController();
    onCleanup(() => abort.abort());
    setError("");
    host.replaceChildren();
    function render(events: MarkdownEvent[]) {
      const doc = build(events, abort.signal);
      host.replaceChildren(doc);
      previewLinks(host, abort.signal);
      return doc;
    }
    if (props.events) {
      const doc = render(props.events);
      if (line) {
        const current = Array.from(doc.children).find(
          (node) =>
            Number((node as HTMLElement).dataset.lines?.split("-")[1]) >= line,
        );
        current?.scrollIntoView({ block: "start" });
      }
      return;
    }
    if (!text) return;
    request<{ events: MarkdownEvent[] }>("markdown", { text }, abort.signal)
      .then(({ events }) => {
        if (!abort.signal.aborted) render(events);
      })
      .catch((err) => {
        if (!abort.signal.aborted) setError(String(err));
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
