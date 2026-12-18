import type { Side } from "../api";
import { reference } from "../reference";
import { badges, type Link } from "./links";
import type { Rows } from "./rows";
import { layerName, shade } from "./selection";
import { signatureCard } from "./signature";
import type { CodeTarget } from "./target";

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
  const width = Math.min(320, innerWidth - 16);
  const clamp = (x: number, low: number, high: number) =>
    Math.max(low, Math.min(x, high));
  const y = (box.top + box.bottom) / 2;
  const measure = document.createRange();
  let edge = box.right;
  const selector = host.classList.contains("split")
    ? `[data-side=${cell.dataset.side}] .source`
    : ".source";
  for (const row of lines.values()) {
    if (edge + 16 + width > right) break;
    const rect = row.getBoundingClientRect();
    if (rect.bottom <= view.top || rect.top >= view.bottom) continue;
    const source = row.querySelector(selector);
    if (!source) continue;
    measure.selectNodeContents(source);
    edge = Math.max(edge, measure.getBoundingClientRect().right);
  }
  // Fit the declaration and its location before measuring the card's height.
  const room = right - edge - 16;
  if (room >= width) hint.style.maxWidth = `${room}px`;
  if (room >= width && bottom - top >= hint.offsetHeight) {
    const height = hint.offsetHeight;
    const y0 = clamp(y - 24, top, bottom - height);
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
  const peek = host.closest(".peek")?.getBoundingClientRect();
  let space: number;
  if (peek) {
    // Keep the toolbar clear. A tall card in docked Peek may have more
    // room next to the hovered line than above the whole pane.
    const before = Math.min(above, peek.top - 8);
    space = Math.max(before - 6, above - top, bottom - below, 0);
    const shown = Math.min(height, space);
    const y0 =
      before - 6 >= shown
        ? before - shown
        : above - top >= shown
          ? above - shown
          : below;
    hint.style.top = `${y0}px`;
  } else if (above >= height + 6) {
    hint.style.top = `${Math.max(6, Math.min(view.top, box.top) - 8 - height)}px`;
    return;
  } else {
    const under = innerHeight - below;
    hint.style.top = under >= above ? `${below}px` : "6px";
    space = Math.max(under, above) - 6;
  }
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
  if (a.answer.kind === "outside" && b.answer.kind === "outside")
    return a.answer.reference === b.answer.reference;
  if (a.answer.kind !== "jump" || b.answer.kind !== "jump")
    return a.answer.kind === b.answer.kind;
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
    if (last) CSS.highlights.delete(layerName(rows, "follow"));
    last = undefined;
  }
  function show(target: CodeTarget | undefined, rest: boolean) {
    const node = target && lines.get(target.row);
    if (!target || !node) return clear();
    const { row, side, column, cell } = target;
    const link = rows.links.at(side, cell.line, column);
    if (!link || link.answer.kind === "none") return clear();
    const [first, end] = link.columns;
    if (
      last?.node === node &&
      last.side === side &&
      last.rest === rest &&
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
        place(hint, range, lines);
      }
      return;
    }
    clear();
    const layer = shade(
      rows,
      lines,
      {
        anchor: { row, side, column: first },
        focus: { row, side, column: end + 1 },
        whole: false,
      },
      "follow",
    );
    const range = layer?.values().next().value as Range | undefined;
    last = { node, side, link, rest };
    const answer = link.answer;
    if (!rest) return;
    const card =
      answer.kind === "outside"
        ? reference(answer.reference)
        : answer.kind === "jump" && answer.target.signature
          ? {
              form: answer.target.signature,
              tag: badges[answer.badge],
              origin: `${answer.target.path} · ${answer.target.line}`,
              help: link.documentation,
              path: answer.target.path,
              language:
                answer.target.path === target.path
                  ? (rows.page?.[side].language ?? undefined)
                  : undefined,
              container: answer.target.container,
            }
          : undefined;
    if (!card) return;
    const display = () => {
      pending = undefined;
      if (
        !range ||
        !node.isConnected ||
        !document.hasFocus() ||
        document.querySelector("dialog[open], .blurb") ||
        (!rows.input.source_side && document.querySelector(".peek"))
      )
        return;

      const hint = signatureCard(card);
      hint.classList.add("signature");
      hint.role = "tooltip";
      document.body.append(hint);
      visible = { hint, range, dirty: false };
      place(hint, visible.range, lines);
    };
    if (delay === 0) return display();
    pending = { since: performance.now(), display };
    setDelay(delay);
  }
  return {
    show,
    clear,
    hide,
    setDelay,
    layoutChanged,
  };
}
