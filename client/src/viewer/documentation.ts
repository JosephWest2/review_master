import { element } from "./paint";

// Only matched delimiters get a style. Literal text, including HTML, links
// and images, is always a text node. Keep code opaque inside emphasis.
function inline(parent: HTMLElement, text: string, emphasis = true) {
  const pattern = emphasis
    ? /`([^`]+)`|\{@code\s+([^}]+)\}|(?<![\p{L}\p{N}_])(\*\*|__|\*|_)(?=\S)(.+?)(?<!\s)\3(?![\p{L}\p{N}_])/gu
    : /`([^`]+)`|\{@code\s+([^}]+)\}/g;
  let start = 0;
  for (const match of text.matchAll(pattern)) {
    const [whole, code, java, marker, body] = match;
    parent.append(text.slice(start, match.index));
    if (marker) {
      const span = element(marker.length === 2 ? "strong" : "em", "");
      inline(span, body, false);
      parent.append(span);
    } else parent.append(element("code", "", code ?? java));
    start = match.index + whole.length;
  }
  parent.append(text.slice(start));
}

function tag(line: string) {
  const match = /^@(param|returns?|throws?|exception)\s+(.+)$/.exec(line);
  if (!match) return;
  const [, kind, value] = match;
  const param = kind === "param";
  const returns = kind.startsWith("return");
  const type = /^\{(?!@)([^{}]+)\}(?:\s+|$)/.exec(value);
  const rest = value.slice(type?.[0].length ?? 0);
  const name =
    param || (!returns && !type)
      ? /^(\[[^\]]+\]|\S+)/.exec(rest)?.[0]
      : undefined;
  if (
    (param && !name) ||
    (!type && rest.startsWith("{") && !rest.startsWith("{@"))
  )
    return;
  const row = element("div", "docTag");
  row.append(
    element(
      "span",
      "docLabel",
      param ? "Param" : returns ? "Returns" : "Throws",
    ),
  );
  if (name) row.append(" ", element("code", "", name));
  if (type) row.append(" ", element("code", "docType", type[1]));
  const description = rest
    .slice(name?.length ?? 0)
    .trimStart()
    .replace(/^-\s+/, "");
  if (description) {
    row.append(" — ");
    inline(row, description);
  }
  return row;
}

export function documentation(text: string) {
  const root = element("div", "documentation");
  const lines = text.split("\n");
  let paragraph: HTMLElement | undefined;
  let list: HTMLElement | undefined;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    const fence = /^(`{3,}|~{3,})\s*([\w+#.-]*)$/.exec(line);
    const item = /^(?:[-+*]|(\d+)[.)])\s+(.+)$/.exec(line);
    const heading = /^#{1,6}\s+(.+)$/.exec(line);
    const field = tag(line);
    if (!item) list = undefined;
    if (!line) paragraph = undefined;
    else if (fence) {
      paragraph = undefined;
      const start = ++i;
      while (i < lines.length && lines[i].trim() !== fence[1]) i++;
      const body = lines.slice(start, i).join("\n");
      root.append(element("pre", "", body || line));
    } else if (item) {
      const kind = item[1] ? "ol" : "ul";
      if (list?.localName !== kind) {
        list = element(kind, "");
        if (item[1]) list.setAttribute("start", item[1]);
        root.append(list);
      }
      paragraph = element("li", "");
      inline(paragraph, item[2]);
      list.append(paragraph);
    } else if (heading) {
      paragraph = undefined;
      const label = element("strong", "docHeading");
      inline(label, heading[1]);
      root.append(label);
    } else if (field) {
      paragraph = field;
      root.append(field);
    } else {
      if (!paragraph || line.startsWith("@")) {
        paragraph = element("p", "");
        root.append(paragraph);
      } else paragraph.append(" ");
      inline(paragraph, line);
    }
  }
  // Keep a simple, single paragraph as plain text.
  if (root.childNodes.length === 1 && root.firstElementChild?.localName === "p")
    root.replaceChildren(...root.firstElementChild.childNodes);
  return root;
}
