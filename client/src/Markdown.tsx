import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  Show,
} from "solid-js";
import { type Interval, request } from "./api";
import { release } from "./drawings";
import { headingName } from "./linked";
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
  // The number of a footnote, on the list item with its text.
  footnote?: number;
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
  footnotes: "ol",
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

// Whether a click is the end of a drag that selects text in the link. A click on selected
// text is not. Chrome selects no text from inside an element that a press gives the focus,
// so the link is without the attribute that lets it have that during the press.
function dragged(node: HTMLElement, attribute: "tabindex" | "href") {
  const chosen = () => getSelection()?.toString();
  const value = node.getAttribute(attribute) ?? "";
  const restore = () => node.setAttribute(attribute, value);
  let before: string | undefined;
  node.addEventListener("mousedown", (e) => {
    before = chosen();
    // The browser's menu for a link needs its address.
    if (e.button || e.ctrlKey) return;
    node.removeAttribute(attribute);
    setTimeout(restore);
  });
  // A quick click can end before that.
  node.addEventListener("mouseup", restore);
  return () => !!chosen() && chosen() !== before;
}

// Without an address, so that nothing but `follow` acts on it.
function link(to: string, follow: (to: string) => void) {
  const node = element("span", "md-link");
  node.role = "link";
  node.tabIndex = 0;
  node.title = to;
  const selects = dragged(node, "tabindex");
  node.addEventListener("click", (e) => {
    if (!e.defaultPrevented && !selects()) follow(to);
  });
  node.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    follow(to);
  });
  return node;
}

// The address of a web page as the browser spells it, so that the one on screen is the one
// that opens. One with a user name can pass for another site.
function webAddress(destination: string) {
  const url = URL.parse(destination);
  const web = url && /^https?:$/.test(url.protocol);
  return web && !url.username && !url.password ? url.href : undefined;
}

function webLink(address: string) {
  const node = document.createElement("a");
  node.className = "md-link";
  // Text around it that sets the direction of writing cannot turn an address around.
  node.dir = "ltr";
  node.href = address;
  node.title = address;
  node.target = "_blank";
  node.rel = "noopener noreferrer";
  // A link that is dropped on the page would open there.
  node.draggable = false;
  const selects = dragged(node, "href");
  node.addEventListener("click", (e) => {
    // Enter also arrives as a click, without a count.
    if (e.detail && selects()) e.preventDefault();
  });
  return node;
}

// In a document, `follow` opens links to files and headings. In a note, which belongs to
// no file, those show where they lead. So do web links in `plain` text, which stands in a
// button or a title.
function build(
  events: MarkdownEvent[],
  signal: AbortSignal,
  { follow, plain }: { follow?: (to: string) => void; plain?: boolean },
) {
  const root = element("article", "markdown");
  let node = root;
  // The text of the heading that is being read.
  let heading: string | undefined;
  const taken = new Map<string, number>();
  const leads = ({ destination }: MarkdownEvent) =>
    destination && !/^https?:/.test(destination) ? follow : undefined;
  const stack: MarkdownEvent[] = [];
  for (const event of events) {
    switch (event.kind) {
      case "start": {
        const tag = event.start !== undefined ? "ol" : tags[event.tag];
        // Virtual code rows, cells and reading-list items have their own layout.
        const go = event.tag === "link" && leads(event);
        const web = plain ? undefined : webAddress(event.destination ?? "");
        const child = go
          ? link(event.destination ?? "", go)
          : web
            ? webLink(web)
            : element(tag, `md-${event.tag}`);
        child.dataset.lines = event.lines.join("-");
        if (child instanceof HTMLOListElement && event.start !== undefined)
          child.start = event.start;
        if (event.footnote) child.dataset.name = `^${event.footnote}`;
        if (/^h\d$/.test(event.tag)) heading = "";
        // A table that is too wide for the text scrolls in a box of its own.
        const box = follow && event.tag === "table" && node === root;
        if (box) {
          const view = element("div", "tableView");
          view.dataset.lines = child.dataset.lines;
          view.append(child);
          node.append(view);
        } else node.append(child);
        node = child;
        stack.push(event);
        break;
      }
      case "end": {
        const start = stack.pop();
        if (start?.destination && !leads(start)) {
          const address = webAddress(start.destination) ?? start.destination;
          // Nor can the text of the link.
          const shown = element("bdi", "", address);
          shown.dir = "ltr";
          if (![address, address.replace(/\/$/, "")].includes(node.textContent))
            node.append(" (", shown, ")");
        }
        if (heading !== undefined && start && /^h\d$/.test(start.tag)) {
          node.dataset.name = headingName(heading, taken);
          heading = undefined;
        }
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
        node =
          node.parentElement?.closest<HTMLElement>(":not(.tableView)") ?? root;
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
      case "footnote": {
        const mark = element("sup", "");
        const number = follow
          ? link(`#^${event.text}`, follow)
          : element("span", "");
        number.textContent = event.text;
        mark.append(number);
        node.append(mark);
        break;
      }
      case "code":
        node.append(element("code", "", event.text));
        if (heading !== undefined) heading += event.text;
        break;
      case "text":
        node.append(event.text);
        if (heading !== undefined) heading += event.text;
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
  // Opens what a link in a document leads to.
  follow?: (to: string) => void;
  // Shows web links as text.
  plain?: boolean;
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
      const doc = build(events, abort.signal, props);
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
          host.replaceChildren(build(events, abort.signal, props));
      })
      .catch((err) => {
        if (!abort.signal.aborted && !events) setError(String(err));
      });
  });
  return (
    <>
      <div
        classList={{ document: props.document }}
        data-area={props.document ? "document" : undefined}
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
