import type { Side } from "../api";
import { badges } from "./links";
import { element } from "./paint";
import type { Rows } from "./rows";
import { shade } from "./selection";
import type { CodeTarget } from "./target";

// Use the same scalar-to-DOM mapping as selection, including names
// split across syntax and changed-word runs. No markup in the source.
export function hover(
  rows: Rows,
  lines: Map<number, HTMLElement>,
  delay: () => number,
) {
  let hint: HTMLElement | undefined;
  let timer: number | undefined;
  let last:
    | { node: HTMLElement; side: Side; rest: boolean; first: number }
    | undefined;
  function clear() {
    clearTimeout(timer);
    hint?.remove();
    hint = undefined;
    if (last) CSS.highlights.delete("follow");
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
      last.first === first &&
      last.rest === rest
    )
      return;
    clear();
    last = { node, side, first, rest };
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
    const answer = link.answer;
    if (!rest || answer.kind !== "jump" || !answer.target.signature) return;
    timer = window.setTimeout(() => {
      const range = layer?.values().next().value;
      if (
        !range ||
        !node.isConnected ||
        !document.hasFocus() ||
        document.querySelector("dialog[open], .blurb, .peek")
      )
        return;
      const box = (range as Range).getBoundingClientRect();
      hint = element("div", "signature");
      hint.role = "tooltip";
      hint.append(
        element("code", "cut", answer.target.signature),
        element("span", "provenance", badges[answer.badge]),
      );
      document.body.append(hint);
      hint.style.left = `${Math.max(8, Math.min(box.left, innerWidth - hint.offsetWidth - 8))}px`;
      hint.style.top = `${
        box.bottom + hint.offsetHeight + 12 < innerHeight
          ? box.bottom + 6
          : box.top - hint.offsetHeight - 6
      }px`;
    }, delay());
  }
  return { show, clear };
}
