import type { Side } from "../api";
import { reference } from "../reference";
import { candidateContent } from "./candidate";
import { type Answer, badges, type Link } from "./links";
import { element } from "./paint";
import type { Rows } from "./rows";
import { sourceRange } from "./selection";
import { signatureCard } from "./signature";
import type { CodeTarget, Preview } from "./target";

// Measure the ink, since the source elements fill their cells. Keep the
// card within its own pane, including when the other pane has shorter lines.
function place(
  hint: HTMLElement,
  range: Range,
  lines: Map<number, HTMLElement>,
) {
  const cell =
    range.startContainer.parentElement?.closest<HTMLElement>(".cell");
  const host = cell?.closest<HTMLElement>(".code");
  if (!cell || !host) return;
  const box = range.getBoundingClientRect();
  const view = host.getBoundingClientRect();
  const pane = cell.getBoundingClientRect();
  const left = Math.max(view.left, pane.left) + 8;
  const right = Math.min(view.left + host.clientWidth, pane.right) - 8;
  const top = view.top + 6;
  const bottom = view.top + host.clientHeight - 6;
  // Alternatives are one-line previews. They can use a narrower gap than
  // a full signature, keeping the list beside the name in wide files.
  const candidate = hint.classList.contains("candidateCard");
  const width = Math.min(candidate ? 260 : 320, innerWidth - 16);
  if (candidate) {
    hint.style.minWidth = `${width}px`;
    showChoices(hint, 5);
  }
  const clamp = (x: number, low: number, high: number) =>
    Math.max(low, Math.min(x, high));
  const y = (box.top + box.bottom) / 2;
  const measure = document.createRange();
  const selector = host.classList.contains("split")
    ? `[data-side=${cell.dataset.side}] .source`
    : ".source";
  function rightEdge(from: number, to: number) {
    let edge = box.right;
    for (const row of lines.values()) {
      if (edge + 16 + width > right) break;
      const rect = row.getBoundingClientRect();
      if (rect.bottom <= from || rect.top >= to) continue;
      const source = row.querySelector(selector);
      if (!source) continue;
      measure.selectNodeContents(source);
      edge = Math.max(edge, measure.getBoundingClientRect().right);
    }
    return edge;
  }
  // Prefer a consistent right edge as the pointer moves. A distant long
  // line needn't force a card above the file if it fits beside nearby rows.
  let edge = rightEdge(view.top, view.bottom);
  let offset = 24;
  if (
    right - left >= 2 * width &&
    right - edge - 16 < width &&
    right - box.right - 16 >= width
  ) {
    hint.style.maxWidth = `${width}px`;
    const height = hint.offsetHeight;
    // A tall choices list can extend up or down from the name. At its
    // narrowest width it needs the most vertical space.
    for (offset of [24, height / 2, height - 24]) {
      const start = clamp(y - offset, top, bottom - height);
      edge = rightEdge(start - 8, start + height + 8);
      if (right - edge - 16 >= width) break;
    }
  }
  const room = right - edge - 16;
  if (room >= width) hint.style.maxWidth = `${room}px`;
  if (room >= width && bottom - top >= hint.offsetHeight) {
    const height = hint.offsetHeight;
    const y0 = clamp(y - Math.min(offset, height - 12), top, bottom - height);
    hint.style.left = `${edge + 16}px`;
    hint.style.top = `${y0}px`;
    hint.style.setProperty("--tip", `${clamp(y - y0, 12, height - 12)}px`);
    return;
  }
  // Float above the source without reserving space or changing wrapping.
  // If the name is at the very top, use the free side of its painted line.
  hint.style.maxWidth = "";
  hint.classList.add("aboveSource");
  // Above the code we can use the pane's width for the name and arguments.
  const compact = Math.min(560, innerWidth - 16, Math.max(width, right - left));
  hint.style.width = `${compact}px`;
  const x = clamp(box.left - 32, left, right - compact);
  hint.style.left = `${clamp(x, 8, innerWidth - compact - 8)}px`;
  const height = hint.offsetHeight;
  const above = box.top - 8;
  const below = box.bottom + 8;
  if (candidate) {
    // Size the preview where the pinned list will open. Leave enough
    // room for the path under each declaration, even in a short pane.
    const choices = hint.querySelector<HTMLElement>(".candidateRows");
    if (!choices) return;
    const before = above - top;
    const after = bottom - below;
    const space = Math.max(before, after);
    if (height > space) {
      const end = choices.getBoundingClientRect().bottom + space - height;
      const shown = Array.from(choices.children).filter(
        (row) => row.getBoundingClientRect().bottom <= end,
      ).length;
      showChoices(hint, Math.max(1, shown));
    }
    const h = hint.getBoundingClientRect().height;
    // On a very short screen the first row can borrow room from the
    // reading note above the code. Never drop the last preview.
    const up = before >= h || (after < h && above >= h + 6);
    hint.style.top = `${up ? above - h : Math.min(below, innerHeight - h - 6)}px`;
    return;
  }
  if (above >= height + 6) {
    hint.style.top = `${above - height}px`;
    return;
  }
  // Peek occupies the area below this viewer. A fresh hover can still
  // use the code pane, without obscuring the excerpt or its controls.
  const under =
    (document.querySelector(".peek") ? view.bottom : innerHeight) - below;
  hint.style.top = under >= above ? `${below}px` : "6px";
  const space = Math.max(under, above) - 6;
  if (height <= space) return;

  hint.style.height = `${Math.max(0, space)}px`;
  // In a short viewport the declaration itself can run out of space.
  // Scroll only its own box, leaving the source and the path in place.
  const code = hint.querySelector<HTMLElement>(".declaration");
  if (!code || code.scrollHeight <= code.clientHeight) return;
  const functions = code.querySelectorAll(".t-function");
  const name = range.toString();
  const symbol =
    Array.from(functions).find((span) => span.textContent === name) ??
    (functions.length === 1 ? functions[0] : undefined);
  if (symbol) {
    const box = symbol.getBoundingClientRect();
    code.scrollTop +=
      box.top -
      code.getBoundingClientRect().top -
      (code.clientHeight - box.height) / 2;
  }
}

// A new index page creates fresh links, even for an unchanged occurrence.
// Compare the source span and what the card shows, including the resolved
// text of page-local documentation references.
function sameHover(a: Link, b: Link) {
  if (
    a.line !== b.line ||
    a.columns[0] !== b.columns[0] ||
    a.columns[1] !== b.columns[1]
  )
    return false;
  if (
    a.unavailable !== b.unavailable ||
    a.provisional !== b.provisional ||
    a.documentation !== b.documentation
  )
    return false;
  if (a.answer === b.answer) return true;
  if (a.answer.kind !== "jump" || b.answer.kind !== "jump")
    return (
      a.answer.kind === b.answer.kind &&
      JSON.stringify(a.answer) === JSON.stringify(b.answer)
    );
  const x = a.answer.target;
  const y = b.answer.target;
  return (
    x.path === y.path &&
    x.line === y.line &&
    x.columns[0] === y.columns[0] &&
    x.columns[1] === y.columns[1] &&
    x.signature === y.signature &&
    x.container === y.container &&
    a.answer.badge === b.answer.badge &&
    a.documentation === b.documentation
  );
}

function showChoices(card: HTMLElement, limit: number) {
  const rows = card.querySelectorAll<HTMLElement>(".candidateRow");
  const visible = Math.min(rows.length, limit);
  rows.forEach((row, i) => {
    row.hidden = i >= visible;
  });
  const summary = card.querySelector<HTMLElement>("[data-total]");
  const total = summary?.dataset.total;
  if (!summary || !total) return;
  summary.textContent =
    visible && String(visible) !== total
      ? `Showing ${visible} of ${total}`
      : `${total} possible ${total === "1" ? "match" : "matches"}`;
}

function alternatives(
  name: string,
  answer: Extract<Answer, { kind: "matches" }>,
  pending: boolean,
) {
  const card = element("div", "candidateCard");
  const header = element("div", "candidateHeading");
  const count = answer.total ?? answer.targets.length;
  header.append(
    element("code", "cut", name),
    element(
      "span",
      "provenance",
      answer.badge === "scip" ? "Multiple definitions" : "Possible definitions",
    ),
  );
  const choices = element("div", "candidateRows");
  for (const target of answer.targets.slice(0, 5)) {
    const row = element("div", "candidateRow");
    row.append(
      ...candidateContent(
        target.path,
        target.line,
        target.signature || target.container || name,
      ),
    );
    choices.append(row);
  }
  const footer = element("div", "candidateFoot");
  const summary = element("span", "");
  if (pending) summary.textContent = "Searching snapshot…";
  else summary.dataset.total = `${count}${answer.truncated ? "+" : ""}`;
  footer.append(summary);
  const open = element("span", "candidateOpen");
  open.append(element("kbd", "", "g"), " Pin list");
  footer.append(open);
  card.append(header, choices, footer);
  return card;
}

function preview(link: Link, name: string, path: string, language?: string) {
  if (link.unavailable)
    return signatureCard({
      form: name,
      tag: "Unavailable",
      origin: "Couldn’t load definitions for this file",
      language,
    });
  const a = link.answer;
  switch (a.kind) {
    case "matches":
      return alternatives(name, a, !!link.provisional);
    case "outside":
      return signatureCard(
        reference(a.reference) ?? {
          form: a.statement || name,
          tag: "External",
          origin: a.path
            ? `${a.path} · ${a.line}`
            : "Defined outside this repository",
          language,
        },
      );
    case "external":
      return signatureCard({
        form: a.signature || name,
        tag: link.provisional ? "Checking…" : "External",
        origin:
          a.origin ||
          (link.provisional
            ? "Looking for definitions in this snapshot"
            : "No definition in this snapshot"),
        help: link.documentation,
        language,
      });
    case "jump":
      return signatureCard({
        form: a.target.signature || name,
        tag: link.provisional ? "Checking…" : badges[a.badge],
        origin: `${a.target.path} · ${a.target.line}`,
        help: link.documentation,
        path: a.target.path,
        language: a.target.path === path ? language : undefined,
        container: a.target.container,
      });
    case "none":
      if (!link.provisional)
        return signatureCard({
          form: name,
          tag: "Unresolved",
          origin: "No definition found · w Where used",
          language,
        });
      break;
    default:
      break;
  }
  return signatureCard({
    form: name,
    tag: "Resolving…",
    origin: "Looking for definitions in this snapshot",
  });
}

// Use the same scalar-to-DOM mapping as selection, including names
// split across syntax and changed-word runs. No markup in the source.
export function hover(rows: Rows, lines: Map<number, HTMLElement>) {
  let visible: { hint: HTMLElement; range: Range; dirty: boolean } | undefined;
  function layoutChanged() {
    if (visible) visible.dirty = true;
  }
  let timer: number | undefined;
  let delay: number | undefined;
  let pending: { since: number; display: () => void } | undefined;

  // Only the card waits for settings. Count time already spent on this name.
  function setDelay(ms: number | undefined) {
    delay = ms;
    clearTimeout(timer);
    if (!pending || ms === undefined) return;
    const remaining = pending.since + ms - performance.now();
    if (remaining > 0) timer = window.setTimeout(pending.display, remaining);
    else pending.display();
  }

  let last:
    | {
        node: HTMLElement;
        side: Side;
        rest: boolean;
        link: Link;
      }
    | undefined;
  function hide() {
    clearTimeout(timer);
    pending = undefined;
    visible?.hint.remove();
    visible = undefined;
    if (last) last.rest = false;
  }
  function clear() {
    hide();
    if (last) CSS.highlights.delete("follow");
    last = undefined;
  }
  function take(
    point: CodeTarget | undefined,
    column: number,
  ): Preview | undefined {
    if (
      !visible ||
      !point ||
      !last ||
      last.node !== lines.get(point.row) ||
      last.side !== point.side ||
      column < last.link.columns[0] ||
      column > last.link.columns[1]
    )
      return;
    const element = visible.hint;
    return {
      element,
      box: element.getBoundingClientRect(),
      beside: !element.classList.contains("aboveSource"),
    };
  }
  function show(target: CodeTarget | undefined, rest: boolean) {
    const node = target && lines.get(target.row);
    if (!target || !node) return clear();
    const { side, column, cell } = target;
    const link = rest
      ? rows.links.hover(target)
      : rows.links.at(side, cell.line, column);
    if (!link) return clear();
    const [first, end] = link.columns;
    const sameName =
      last?.node === node &&
      last.side === side &&
      last.rest === rest &&
      last.link.columns[0] === first &&
      last.link.columns[1] === end;
    if (
      sameName &&
      last &&
      (last.link === link || sameHover(last.link, link))
    ) {
      last.link = link;
      // Scrolling or late rows can change the free space around the same name.
      if (visible?.dirty) {
        const { hint, range } = visible;
        visible.dirty = false;
        hint.classList.remove("aboveSource");
        hint.style.width = "";
        hint.style.height = "";
        hint.style.maxWidth = "";
        place(hint, range, lines);
      }
      return;
    }
    // A new page can turn a token into a provisional choice, then into a
    // final answer. Count the delay once, from pointing at the occurrence.
    const since = sameName && pending ? pending.since : performance.now();
    const replace = sameName && !!visible;
    clear();
    const range = sourceRange(node, side, cell.text, first, end + 1);
    if (!range) return;
    // A syntax token can give a pending card a position, but only an
    // actual navigation answer gets an underline.
    if (
      !link.unavailable &&
      link.answer.kind !== "name_only" &&
      link.answer.kind !== "none"
    )
      CSS.highlights.set("follow", new Highlight(range));
    last = { node, side, link, rest };
    if (!rest) return;
    const display = () => {
      pending = undefined;
      // Mouse movement can reach a visible window before it has keyboard
      // focus. A blocked preview must not leave a mark or a cached hit.
      if (!node.isConnected || document.querySelector("dialog[open], .blurb"))
        return clear();

      const hint = preview(
        link,
        range.toString(),
        target.path,
        rows.page?.[side].language ?? undefined,
      );
      hint.classList.add("signature");
      hint.role = "tooltip";
      document.body.append(hint);
      visible = { hint, range, dirty: false };
      place(hint, visible.range, lines);
    };
    if (delay === 0 || replace) return display();
    pending = { since, display };
    setDelay(delay);
  }
  return {
    show,
    take,
    clear,
    hide,
    setDelay,
    layoutChanged,
  };
}
