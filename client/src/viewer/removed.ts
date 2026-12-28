import { closes, closesCard, tip } from "../commands";
import { element, paintRow } from "./paint";
import { inkEdge, paneOf, placeCard } from "./popover";
import type { Rows } from "./rows";

const shown = 12;

// The rules in New only where lines were removed. Pointing at one shows
// the lines in a card, and a click opens or folds them. The hit area is the
// sign column and the rule, so names beside it keep their own clicks. A click on
// a row for unchanged lines does the same. Returns whether an event is on one.
export function removedMarks(
  host: HTMLElement,
  rows: Rows,
  toggle: (row: number) => void,
  signal: AbortSignal,
) {
  let over: HTMLElement | undefined;
  let card: HTMLElement | undefined;
  let timer: number | undefined;
  // Counts what hides the card. Lines asked for before that show none.
  let hidden = 0;
  function markAt(target: EventTarget | null) {
    if (target instanceof Element)
      return (
        target.closest(".sign:has(.removed)")?.closest<HTMLElement>(".row") ??
        undefined
      );
  }
  const leftOut = (target: EventTarget | null) =>
    target instanceof Element
      ? target.closest<HTMLElement>(".row:has(> .leftOut)")
      : null;
  function hide() {
    hidden++;
    clearTimeout(timer);
    card?.remove();
    card = undefined;
  }
  function leave() {
    over = undefined;
    hide();
  }
  async function show(line: HTMLElement) {
    const runs = rows.runs(Number(line.dataset.row)).filter((r) => !r.open);
    if (!runs.length) return;
    const before = hidden;
    // A failed preview only leaves the card out. A click reports the error.
    const removed = await Promise.all(
      runs.map((run) => rows.preview(run, shown)),
    ).catch(() => []);
    const mark = line.querySelector<HTMLElement>(".removed");
    if (hidden !== before || !mark || !removed.length) return;
    const lines = removed.flat().slice(0, shown);
    card = element("div", "removedCard");
    card.role = "tooltip";
    const digits = getComputedStyle(host).getPropertyValue("--digits");
    card.style.setProperty("--digits", digits);
    const code = element("div", "removedLines");
    for (const row of lines) {
      const copy = { ...row, removed_before: undefined };
      const node = paintRow(copy, 0, lines.length, "single");
      node.removeAttribute("id");
      code.append(node);
    }
    const hint = element(
      "p",
      "hint",
      `${tip("Click", "removed_lines", " or ", "")} to show in place`,
    );
    card.append(code, hint);
    document.body.append(card);
    placeCard(
      card,
      mark.getBoundingClientRect(),
      paneOf(host, "head"),
      inkEdge(host, "head"),
      { width: 320 },
    );
    // A low window leaves room for only some of the lines.
    const { bottom } = code.getBoundingClientRect();
    const seen = [...code.children].filter(
      (node) => node.getBoundingClientRect().bottom < bottom + 1,
    ).length;
    const more = runs.reduce((sum, r) => sum + r.count, 0) - seen;
    if (more) hint.prepend(`${more} more · `);
    const { comments } = mark.dataset;
    if (comments) hint.prepend(`${comments} · `);
  }
  host.addEventListener(
    "pointerover",
    (e) => {
      const line = markAt(e.target);
      if (line === over) return;
      leave();
      over = line;
      if (line) timer = window.setTimeout(() => show(line), 120);
    },
    { signal },
  );
  host.addEventListener("pointerleave", leave, { signal });
  host.addEventListener("scroll", hide, { signal });
  // Like the card of a name, it goes before the key does anything else.
  document.addEventListener(
    "keydown",
    (e) => {
      closesCard(e, card);
      if (closes(e)) hide();
    },
    { capture: true, signal },
  );
  host.addEventListener(
    "click",
    (e) => {
      const line = markAt(e.target) ?? leftOut(e.target);
      if (line) toggle(Number(line.dataset.row));
    },
    { signal },
  );
  signal.addEventListener("abort", leave);
  return (e: Event) => !!(markAt(e.target) ?? leftOut(e.target));
}
