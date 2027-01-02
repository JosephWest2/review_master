import type { Side } from "../api";
import { keys, shown, tip } from "../commands";
import { reference } from "../reference";
import { candidateContent, choicesTitle } from "./candidate";
import { type Answer, badges, type Link } from "./links";
import { element } from "./paint";
import { inkEdge, paneOf, placeCard, visibleInk } from "./popover";
import type { Rows } from "./rows";
import { sourceRange } from "./selection";
import { signatureCard } from "./signature";
import type { CodeTarget, Preview } from "./target";

// Alternatives are one-line previews and can use a narrower gap than a
// full signature. Show as many as fit, at least one.
function place(hint: HTMLElement, range: Range) {
  const name = range.startContainer.parentElement;
  const host = name?.closest<HTMLElement>(".code");
  const side = name?.closest<HTMLElement>(".cell")?.dataset.side ?? "head";
  if (!host) return;
  const low = document.querySelector('.panes[data-place="bottom"] .secondPane');
  const inLow = !!low?.contains(host);
  const pane = () => {
    const pane = paneOf(host, side);
    // A card for a name in a low pane can reach over the code above.
    return inLow ? { ...pane, top: Math.min(6, pane.top) } : pane;
  };
  const candidate = hint.classList.contains("candidateCard");
  // Choices are narrower than a signature's minimum width.
  if (candidate) hint.style.minWidth = `${Math.min(260, innerWidth - 16)}px`;
  // A card above or below the source has its own layout. Measure it so.
  const at = () =>
    placeCard(hint, visibleInk(host, range), pane(), inkEdge(host, side), {
      width: candidate ? 260 : 320,
      // A card for a name above the low pane leaves that in view.
      float: inLow || !low,
      // One for a name in it leaves the whole pane in view.
      roof: inLow ? low?.getBoundingClientRect().top : undefined,
      fit: candidate
        ? (room) => {
            // Its whole height, and not the one it is cut to. It is rounded.
            const { maxHeight } = hint.style;
            hint.style.maxHeight = "none";
            for (let n = 5; n; n--) {
              showChoices(hint, n);
              if (hint.offsetHeight + 0.5 <= room) break;
            }
            hint.style.maxHeight = maxHeight;
          }
        : undefined,
    });
  hint.style.height = "";
  const was = hint.classList.contains("aboveSource");
  at();
  const above = hint.dataset.arrow !== "left";
  if (above !== was) {
    hint.classList.toggle("aboveSource", above);
    at();
    hint.classList.toggle("aboveSource", hint.dataset.arrow !== "left");
  }
  const cap = Number.parseFloat(hint.style.maxHeight);
  if (candidate || !(hint.offsetHeight >= cap - 1)) return;
  // In a short viewport the declaration itself can run out of space.
  // Scroll only its own box, leaving the source and the path in place.
  hint.style.height = hint.style.maxHeight;
  const code = hint.querySelector<HTMLElement>(".declaration");
  if (!code || code.scrollHeight <= code.clientHeight) return;
  const functions = code.querySelectorAll(".t-function");
  const text = range.toString();
  const symbol =
    Array.from(functions).find((span) => span.textContent === text) ??
    (functions.length === 1 ? functions[0] : undefined);
  if (!symbol) return;
  const box = symbol.getBoundingClientRect();
  code.scrollTop +=
    box.top -
    code.getBoundingClientRect().top -
    (code.clientHeight - box.height) / 2;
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
    a.incomplete !== b.incomplete ||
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
  const count = `${answer.total ?? answer.targets.length}${answer.truncated ? "+" : ""}`;
  header.append(
    element("code", "cut", name),
    element(
      "span",
      "provenance",
      choicesTitle(answer.badge === "scip" ? "Multiple" : "Possible", count),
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
  else summary.dataset.total = count;
  footer.append(summary);
  const open = element("span", "candidateOpen");
  const [key] = keys("definition");
  const one = count === "1" && !pending;
  if (key)
    open.append(
      element("kbd", "", shown(key)),
      one ? " twice to go there" : " to choose",
    );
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
        tag: link.provisional
          ? "Checking…"
          : a.saved
            ? "No definition"
            : "External",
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
          origin: link.incomplete
            ? "Index incomplete · No definition found"
            : tip("No definition found", "uses", " · ", " Where used"),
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
export function hover(
  rows: Rows,
  lines: Map<number, HTMLElement>,
  underline = "follow",
) {
  let visible: { hint: HTMLElement; range: Range; dirty: boolean } | undefined;
  function layoutChanged() {
    if (visible) visible.dirty = true;
  }
  let timer: number | undefined;
  let delay: number | undefined;
  let pending: { since: number; display: () => void } | undefined;
  let redraw = () => {};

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
    if (last) CSS.highlights.delete(underline);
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
    return { element, box: element.getBoundingClientRect() };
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
        place(hint, range);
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
      CSS.highlights.set(underline, new Highlight(range));
    last = { node, side, link, rest };
    if (!rest) return;
    const display = (still = replace) => {
      pending = undefined;
      // Mouse movement can reach a visible window before it has keyboard
      // focus. A blocked preview must not leave a mark or a cached hit.
      if (
        !node.isConnected ||
        document.querySelector("dialog[open], .blurb:not([inert])")
      )
        return clear();

      const hint = preview(
        link,
        range.toString(),
        target.path,
        rows.page?.[side].language ?? undefined,
      );
      hint.classList.add("signature");
      hint.dataset.area = "pop-up";
      // A settled declaration stays above the uses list for this name.
      if (
        !link.provisional &&
        !link.unavailable &&
        ["jump", "outside", "external"].includes(link.answer.kind)
      )
        hint.dataset.declaration = "";
      hint.role = "tooltip";
      // A better answer for the same name takes the place of the first one.
      if (still) hint.style.animation = "none";
      document.body.append(hint);
      visible = { hint, range, dirty: false };
      place(hint, visible.range);
    };
    redraw = () => display(true);
    if (delay === 0 || replace) return display();
    pending = { since, display };
    setDelay(delay);
  }
  // The card names keys, which can change while it is open.
  function renew() {
    if (!visible) return;
    visible.hint.remove();
    redraw();
  }
  return {
    show,
    shown: () => !!visible,
    renew,
    take,
    clear,
    hide,
    setDelay,
    layoutChanged,
  };
}
