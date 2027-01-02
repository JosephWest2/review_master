import { element } from "./paint";
import { codeRange } from "./selection";

// Consume opaque spans before pairing emphasis. A wildcard in code must
// never close an outer span. Only open at a word or inline code and close
// at the end of a phrase. This keeps quoted globs and **/*.txt literal.
function inline(parent: HTMLElement, text: string) {
  const tokens =
    /(`+)(?!`)(.+?)(?<!`)\1(?!`)|(\{@code\s+)|\[[^\]]*\]\((?:[^()]|\([^()]*\))*(?:\)|$)|https?:\/\/\S+|<[^>]+>|__[\p{ID_Continue}]+__|\\.|`+|(\*+|_+)/gu;
  let start = 0;
  let open: { marker: string; span: HTMLElement } | undefined;
  for (let match = tokens.exec(text); match; match = tokens.exec(text)) {
    const [whole, , code, java, marker] = match;
    let literal = code;
    if (java) {
      // Javadoc inline tags can contain balanced braces, including "{} &&".
      // Leave an unfinished tag and its contents literal.
      let depth = 1;
      let end = tokens.lastIndex;
      while (depth && end < text.length) {
        const c = text[end++];
        if (c === "{") depth++;
        if (c === "}") depth--;
      }
      if (depth) break;
      literal = text.slice(tokens.lastIndex, end - 1);
      tokens.lastIndex = end;
    }
    const end = tokens.lastIndex;
    const current = open?.span ?? parent;
    if (marker) {
      if (marker.length > 2) continue;
      if (open) {
        if (
          open.marker !== marker ||
          /\s/u.test(text[match.index - 1]) ||
          !/^[.,;:!?)\]]*(?:\s|$)/u.test(text.slice(end))
        )
          continue;
        current.append(text.slice(start, match.index));
        parent.append(current);
        open = undefined;
      } else {
        if (
          (match.index > 0 && !/[\s(]/u.test(text[match.index - 1])) ||
          !/^[\p{L}\p{N}`]/u.test(text.slice(end))
        )
          continue;
        parent.append(text.slice(start, match.index));
        open = {
          marker,
          span: element(marker.length === 2 ? "strong" : "em", ""),
        };
      }
    } else if (literal !== undefined) {
      current.append(
        text.slice(start, match.index),
        element("code", "", literal),
      );
    } else if (whole.startsWith("`")) break;
    else continue;
    start = end;
  }
  if (open) parent.append(open.marker, ...open.span.childNodes);
  parent.append(text.slice(start));
}

// Optional JSDoc names can contain arrays and quoted defaults. Only
// separate the description at whitespace after the outermost bracket.
function parameter(text: string) {
  if (!text.startsWith("["))
    return /^(?:<\w+>|[\p{ID_Start}_$][\p{ID_Continue}$.]*(?:\[\])?)(?=\s|$)/u.exec(
      text,
    )?.[0];
  let depth = 0;
  let quote = "";
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = "";
    } else if (/["'`]/.test(c)) quote = c;
    else if (c === "[") depth++;
    else if (c === "]" && --depth === 0) {
      if (i > 1 && !/^\S/.test(text.slice(i + 1))) return text.slice(0, i + 1);
      return;
    }
  }
}

function tag(line: string) {
  const match = /^@(param|returns?|throws?|exception)\s+(.+)$/.exec(line);
  if (!match) return;
  const [, kind, value] = match;
  const param = kind === "param";
  const returns = kind.startsWith("return");
  const type = /^\{(?!@)([^{}]+)\}(?:\s+|$)/.exec(value);
  const rest = value.slice(type?.[0].length ?? 0);
  const name = param
    ? parameter(rest)
    : !returns && !type
      ? /^\S+/.exec(rest)?.[0]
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

// The first sentence. The dot of "e.g.", "vs." or an initial may not end one. The
// words that begin a comment of protobuf code are none. A comment that begins in
// Chinese or Japanese has other marks, without a space after them. They end no
// sentence inside a quote. Each quote can be read in one way only, or a long text
// with many of them would take for ever.
const cjk =
  /(?=\P{L}*[\p{sc=Han}\p{sc=Hira}\p{sc=Kana}])(?:「[^」]*」|『[^』]*』|（[^）]*）|“[^”]*”|"[^"]*"|[^「『（“"])*?[。！？]/u;
const latin =
  /.*?[.!?](?<!(?:(?<![\p{L}\p{N}'’])\p{L}|\b(?:vs|cf|etc))\.)(?=\s+[^\s\p{Ll}]|\s*$)/su;
export const sentence = new RegExp(
  `^(?:(?:Required|Optional|Immutable|(?:Out|In)put only)\\.\\s+)*(?:${cjk.source}|${latin.source})`,
  "su",
);

// Above a list of uses a card has one signature and the first sentence. The
// comment from an index can begin with the signature. That one counts only
// where the card has just the name.
export function shorten(card: HTMLElement) {
  // The other forms of an overloaded Python function would take the list's room.
  const code = card.querySelector<HTMLElement>(".declaration");
  const form = code?.textContent.search(/\n(async )?def /) ?? -1;
  if (code && form > 0)
    codeRange(
      code,
      code.textContent,
      [...code.textContent.slice(0, form)].length + 1,
    ).deleteContents();
  const help = card.querySelector<HTMLElement>(".documentation");
  if (!help) return;
  const only = (tag: string) => help.querySelector(`:scope > ${tag}`);
  const bare = /^[\w.$]+$/.test(
    card.querySelector(".declaration")?.textContent ?? "",
  );
  // scip-python puts a line "---" after the signature, which is no text.
  const said = (tag: string) =>
    [...help.querySelectorAll(`:scope > ${tag}`)].find((n) =>
      /[\p{L}\p{N}]/u.test(n.textContent),
    );
  // A simple comment is plain text, without a paragraph around it.
  const text = only(":is(p, pre, div, ul, ol)")
    ? (said("p") ?? said(".docTag") ?? said(":is(ul, ol) > li"))
    : help;
  const all = text?.textContent ?? "";
  const first = sentence.exec(all)?.[0];
  if (text && first)
    codeRange(text, all, [...first].length + 1).deleteContents();
  if (text !== help) {
    const rest = element("p", "");
    if (text) rest.append(...text.childNodes);
    const kept = [bare && only("pre"), text && rest].filter((n) => !!n);
    help.replaceChildren(...kept);
    if (!kept.length) help.remove();
  }
}

export function documentation(text: string, language?: string) {
  const root = element("div", "documentation");
  const lines = text.split("\n");
  const php = /^(php8?|phtml)$/i.test(language ?? "");
  let paragraph: HTMLElement | undefined;
  let list: HTMLElement | undefined;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    const fence = /^(?:`{3,}(?=[^`]*$)|~{3,})/.exec(line)?.[0];
    const item = /^(?:[-+*]|(\d+)[.)])\s+(.+)$/.exec(line);
    const heading = /^#{1,6}\s+(.+)$/.exec(line);
    const field = php ? undefined : tag(line);
    if (!item) list = undefined;
    if (!line) paragraph = undefined;
    else if (fence) {
      paragraph = undefined;
      const start = ++i;
      while (i < lines.length) {
        const close = lines[i].trim();
        if (close.startsWith(fence) && /^(`+|~+)$/.test(close)) break;
        i++;
      }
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
      if (line.startsWith("@")) paragraph.append(line);
      else inline(paragraph, line);
    }
  }
  // Keep a simple, single paragraph as plain text.
  if (root.childNodes.length === 1 && root.firstElementChild?.localName === "p")
    root.replaceChildren(...root.firstElementChild.childNodes);
  return root;
}
