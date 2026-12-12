import type { Interval, Side } from "../api";
import type { Cell, Page, Row, Token } from "./rows";

export function element(name: string, cls: string, text?: string) {
  const node = document.createElement(name);
  node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}

// Merge the two ordered decoration layers in scalar space. Only convert
// endpoints to UTF-16 as they are reached, including for very long lines.
export function highlight(
  node: HTMLElement,
  text: string,
  tokens: Token[],
  words: Interval[] = [],
) {
  if (!tokens.length && !words.length) {
    node.textContent = text;
    return;
  }
  let column = 1,
    offset = 0,
    t = 0,
    w = 0;
  while (offset < text.length) {
    const token = tokens[t],
      word = words[w];
    const syntax = token && token[0] <= column,
      emphasis = word && word[0] <= column;
    const next = Math.min(
      token ? (syntax ? token[1] + 1 : token[0]) : Infinity,
      word ? (emphasis ? word[1] + 1 : word[0]) : Infinity,
    );
    const from = offset;
    while (column < next && offset < text.length) {
      offset += (text.codePointAt(offset) ?? 0) > 65535 ? 2 : 1;
      column++;
    }
    const part = text.slice(from, offset);
    if (part)
      node.append(
        syntax || emphasis
          ? element(
              "span",
              `${syntax ? `t-${token[2].split(".")[0]}` : ""}${emphasis ? " word" : ""}`,
              part,
            )
          : part,
      );
    if (token && token[1] < column) t++;
    if (word && word[1] < column) w++;
  }
}
export function paintRow(row: Row, index: number, page: Page, split: boolean) {
  const line = element("div", "row");
  line.id = `row-${index}`;
  line.role = "option";
  line.ariaPosInSet = String(index + 1);
  line.ariaSetSize = String(page.total);
  line.dataset.row = String(index);
  const labels: string[] = [];
  function cell(side: Side) {
    const c = row[side];
    const changed = row.changed && c;
    const range = c?.selected || (!split && row.base?.selected);
    const box = element(
      "div",
      `cell ${changed ? side : ""}${range ? " range" : ""}`,
    );
    box.dataset.side = side;
    line.append(box);
    if (!c) return;
    const number = (value: Cell | null) =>
      element("span", "number", value ? String(value.line) : "");
    if (page.comparison && !split)
      box.append(number(row.base), number(row.head));
    else box.append(number(c));
    const source = element("code", "source");
    highlight(source, c.text, c.tokens, c.words);
    box.append(
      element("span", "sign", changed ? (side === "head" ? "+" : "−") : ""),
      source,
    );
    labels.push(
      `${side} line ${c.line}${changed ? (side === "head" ? ", added" : ", removed") : ""}, ${c.text || "blank"}`,
    );
  }
  if (split) {
    cell("base");
    cell("head");
  } else cell(row.head ? "head" : "base");
  line.ariaLabel = labels.join(". ");
  return line;
}

// Fenwick tree of extra pixels above the normal line height. Wrapped rows
// are measured only in the rendered window. Unwrapped lookups stay O(1).
export class Heights {
  private tree?: Float64Array;
  constructor(
    readonly count: number,
    readonly line: number,
    wrap: boolean,
  ) {
    if (wrap) this.tree = new Float64Array(count + 1);
  }
  top(n: number) {
    let value = n * this.line;
    if (this.tree) for (let i = n; i > 0; i -= i & -i) value += this.tree[i];
    return value;
  }
  measure(i: number, height: number) {
    if (!this.tree) return;
    const delta = height - (this.top(i + 1) - this.top(i));
    if (delta)
      for (let j = i + 1; j <= this.count; j += j & -j) this.tree[j] += delta;
  }
  row(y: number) {
    if (!this.tree)
      return Math.max(0, Math.min(this.count - 1, Math.floor(y / this.line)));
    let low = 0,
      high = this.count;
    while (low + 1 < high) {
      const mid = (low + high) >> 1;
      if (this.top(mid) <= y) low = mid;
      else high = mid;
    }
    return low;
  }
}

export function strip(
  root: HTMLElement,
  page: Page,
  jump: (row: number) => void,
) {
  const canvas = document.createElement("canvas");
  const vp = element("div", "viewport");
  root.replaceChildren(canvas, vp);
  const { total, marks } = page;
  function draw() {
    canvas.width = root.clientWidth;
    canvas.height = root.clientHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx || !marks) return;
    const ratio = canvas.height / total;
    function bars(ranges: Interval[], color: string, x: number, width: number) {
      if (!ctx) return;
      ctx.fillStyle = color;
      for (const [start, end] of ranges)
        ctx.fillRect(
          x,
          Math.min(canvas.height - 3, Math.floor(start * ratio)),
          width,
          Math.max(3, Math.min(24, (end - start + 1) * ratio)),
        );
    }
    bars(marks.changes, "#509f79", 2, 5);
    bars(marks.base, "#efbc68", canvas.width - 6, 3);
    bars(marks.head, "#efbc68", canvas.width - 6, 3);
  }
  root.onclick = (e) => {
    const { top, height } = root.getBoundingClientRect();
    const pos = ((e.clientY - top) / height) * total;
    const near = (r: Interval) => (Math.abs(pos - r[0]) * height) / total < 3;
    const hit =
      marks &&
      (marks.head.find(near) ??
        marks.base.find(near) ??
        marks.changes.find(near));
    jump(hit?.[0] ?? Math.floor(pos));
  };
  return {
    draw,
    move(first: number, last: number) {
      vp.style.top = `${(first * 100) / total}%`;
      vp.style.height = `${((last - first + 1) * 100) / total}%`;
    },
  };
}
