import { createEffect, createRoot } from "solid-js";
import { closes, is, keepOpen, keys, shown } from "../commands";
import { interfaceScale, rowsInView } from "../look";
import { fadeOut } from "../motion";
import { element, lineHeight } from "../viewer/paint";
import { signatureCode } from "../viewer/signature";
import catalog from "./catalog.txt?raw";
import "./reference.css";

const python = "CPython 3.14.10";
const versions = new Map([
  ["python", python],
  ["statistics", python],
  ["js", "JavaScript · ECMAScript 2025"],
  ["go", "Go 1.24"],
  ["rust", "Rust 1.95"],
]);

interface Source {
  path: string;
  at: number;
  end: number;
  symbol: string;
}
const builtins = "Python/bltinmodule.c";
const statistics = "Lib/statistics.py";
const sources = new Map<string, Source>([
  [
    "python.sum",
    { path: builtins, at: 2792, end: 3025, symbol: "builtin_sum_impl" },
  ],
  [
    "python.len",
    { path: builtins, at: 1914, end: 1925, symbol: "builtin_len" },
  ],
  ["statistics.mean", { path: statistics, at: 158, end: 178, symbol: "mean" }],
  [
    "statistics.median",
    { path: statistics, at: 327, end: 348, symbol: "median" },
  ],
]);

const entries = new Map(
  catalog
    .trim()
    .split("\n")
    .map((line) => {
      const [key, form, help] = line.split("|");
      const family = key.split(".")[0];
      return [
        key,
        {
          form,
          language: family,
          help,
          tag: versions.get(family),
          origin:
            family === "statistics" || key.includes("::")
              ? "Library · Reference"
              : "Built-in · Reference",
          source: sources.get(key),
        },
      ];
    }),
);

export function reference(key?: string) {
  return key ? entries.get(key) : undefined;
}

type Rows = [string, number][][];
const files = new Map<string, Rows>();
async function load(path: string) {
  const cached = files.get(path);
  if (cached) return cached;
  const file =
    path === builtins
      ? await import("./bltinmodule.c.txt?raw")
      : await import("./statistics.py.txt?raw");
  const rows: Rows = JSON.parse(file.default);
  files.set(path, rows);
  return rows;
}

export async function openReference(
  source: Source,
  card: { form: string; help: string },
  quick: boolean,
  signal: AbortSignal,
) {
  const rows = await load(source.path);
  if (signal.aborted) return;
  const modal = document.createElement("dialog");
  modal.className = quick ? "reference quick" : "reference";
  // Clicking the text keeps the keys in the dialog.
  modal.tabIndex = -1;
  modal.setAttribute("aria-label", `CPython reference · ${source.symbol}`);
  const add = (to: HTMLElement, kind: string, css: string, t = "") => {
    const item = element(kind, css, t);
    to.append(item);
    return item;
  };
  const head = add(modal, "header", "refHead bar");
  add(head, "span", "provenance", python);
  add(head, "span", "refFile", `${source.path} · ${source.at}`);
  const button = (title: string, fn: () => void) => {
    const b = add(head, "button", "", title);
    b.addEventListener("click", fn);
    return b;
  };
  const box = add(modal, "section", "refIntro");
  box.append(signatureCode(card.form, "python"));
  add(box, "div", "", card.help);
  const pre = add(modal, "div", "refSource");
  pre.tabIndex = 0;
  pre.setAttribute("role", "region");
  pre.setAttribute("aria-label", "Read-only implementation");
  let active: HTMLElement | undefined;
  let drawVisible: (() => void) | undefined;
  function fill(full: boolean) {
    pre.replaceChildren();
    const start = full ? 0 : Math.max(0, source.at - 3),
      finish = full ? rows.length : Math.min(rows.length, source.end);
    const table = add(pre, "div", "refLineBox");
    // Reserve every line up front, then paint only the blocks around the target
    // and any new blocks brought into view by scrolling or resizing.
    const groups: HTMLElement[] = [];
    const count = 32;
    for (let i = start; i < finish; i += count) {
      const part = add(table, "div", "refBlock");
      part.style.height = `${(Math.min(finish, i + count) - i) * 1.7}em`;
      groups.push(part);
    }
    const show = (index: number) => {
      const part = groups[index];
      if (!part || part.firstChild) return;
      const first = start + index * count;
      for (let i = first; i < Math.min(first + count, finish); i++) {
        const line = add(
          part,
          "div",
          i + 1 === source.at ? "refLine refActive" : "refLine",
        );
        line.dataset.sourceLine = String(i + 1);
        add(line, "span", "refNumber", String(i + 1));
        for (const [token, style] of rows[i])
          add(line, "span", `refT${style}`, token);
        if (i + 1 === source.at) active = line;
      }
    };
    const firstGroup = Math.floor((source.at - 1 - start) / count);
    show(firstGroup);
    show(firstGroup - 1);
    show(firstGroup + 1);
    drawVisible = () => {
      const height = groups[0]?.getBoundingClientRect().height;
      if (!height) return;
      const from = Math.max(0, Math.floor(pre.scrollTop / height) - 1);
      const limit = Math.min(
        groups.length,
        Math.ceil((pre.scrollTop + pre.clientHeight) / height) + 1,
      );
      for (let index = from; index < limit; index++) show(index);
    };
  }
  const resize = new ResizeObserver(() => drawVisible?.());
  resize.observe(pre);

  function reposition() {
    if (active)
      pre.scrollTop = active.offsetTop - 3 * (active.clientHeight || 21);
  }
  if (quick) {
    const open = button("Open source", () => {
      modal.classList.remove("quick");
      open.remove();
      fill(true);
      reposition();
      pre.focus({ preventScroll: true });
    });
  }
  const leave = () => {
    fadeOut(modal);
    modal.close();
    modal.remove();
  };
  button("Back", leave);
  const foot = add(modal, "footer", "refFoot");
  add(foot, "span", "", "Offline reference · Read-only");
  const help = add(foot, "span", "");
  createRoot((dispose) => {
    const { scroll } = rowsInView(
      () => pre,
      () => {
        interfaceScale();
        return lineHeight(pre);
      },
      () => drawVisible?.(),
    );
    pre.addEventListener("scroll", scroll, { passive: true });
    signal.addEventListener("abort", dispose, { once: true });
    modal.addEventListener("close", dispose, { once: true });
    createEffect(() => {
      const ways = [...keys("close"), ...keys("back")].map(shown);
      help.textContent = ways.length ? `${ways.join(" or ")} to return` : "";
    });
  });
  modal.addEventListener("keydown", (e) => {
    e.stopPropagation();
    keepOpen(e);
    if (closes(e) || is(e, "back")) {
      e.preventDefault();
      leave();
    }
  });
  // The browser and `requestClose()` ask with this event.
  modal.addEventListener("cancel", (e) => {
    e.preventDefault();
    leave();
  });
  modal.addEventListener("click", (e) => {
    if (e.target === modal && e.clientY < modal.getBoundingClientRect().top)
      leave();
  });
  signal.addEventListener("abort", leave, { once: true });
  const closed = new Promise<void>((resolve) => {
    modal.addEventListener(
      "close",
      () => {
        resize.disconnect();
        signal.removeEventListener("abort", leave);
        resolve();
      },
      { once: true },
    );
  });
  fill(!quick);
  document.body.append(modal);
  modal.showModal();
  pre.focus({ preventScroll: true });
  reposition();
  await closed;
}
