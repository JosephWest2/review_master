import {
  type Comparison,
  type Interval,
  request,
  response,
  type Side,
} from "../api";
import type { Page, Query } from "./rows";
import { type CodeTarget, ordered, units } from "./target";

export interface Span {
  line: number;
  columns: Interval;
}
export interface Destination extends Span {
  path: string;
  changed: boolean;
  signature?: string;
  excerpt?: string;
  kind?: string;
  container?: string;
}
export const badges = {
  scip: "SCIP",
  scip_uses: "SCIP uses",
  scoped: "Scoped",
  resolved: "Resolved",
  best_matches: "Best matches",
  syntactic: "Syntactic uses",
};
export type Badge = keyof typeof badges;
export type Answer =
  | { kind: "jump"; badge: Badge; target: Destination }
  | {
      kind: "matches";
      badge: Badge;
      targets: Destination[];
      truncated: boolean;
    }
  | {
      kind: "outside";
      path: string | null;
      line: number | null;
      statement: string;
      reference?: string;
    }
  | { kind: "external"; origin: string; signature?: string | null }
  | { kind: "none" | "name_only" };
export interface Lookup {
  answer: Answer;
  columns?: Interval | null;
  pending: boolean;
  incomplete: boolean;
}
export interface Link extends Span {
  doc?: number;
  documentation?: string;
  answer: Answer;
  provisional?: boolean;
}
type EncodedLink = Omit<Link, "answer"> & {
  answer: Answer | { kind: "candidates"; id: number };
};
interface Batch {
  docs?: string[];
  scip?: boolean;
  links: Link[];
  next: number | null;
  pending: boolean;
  incomplete: boolean;
}
// Indices are local to this page. Resolve them before merging pages.
type Encoded = Omit<Batch, "links"> & {
  links: EncodedLink[];
  candidates?: Answer[];
};
function semantic(answer: Answer) {
  return (
    answer.kind === "external" || ("badge" in answer && answer.badge === "scip")
  );
}
function attach(batch: Encoded): Batch {
  for (const link of batch.links) {
    if (link.answer.kind === "candidates")
      link.answer = batch.candidates?.[link.answer.id] ?? { kind: "none" };
    if (batch.pending && !semantic(link.answer)) link.provisional = true;
    if ((batch.pending || batch.incomplete) && link.answer.kind === "outside")
      link.answer.reference = undefined;
    if (link.doc !== undefined) link.documentation = batch.docs?.[link.doc];
  }
  return {
    links: batch.links as Link[],
    pending: batch.pending,
    incomplete: batch.incomplete,
    next: batch.next,
    scip: batch.scip,
  };
}
type Answers = Record<Side, Batch | null>;

export function subject({
  review_id,
  revision,
  base_revision,
  exploration_id,
}: Comparison): Comparison {
  return { review_id, revision, base_revision, exploration_id };
}

// Decode complete records, including a split multibyte character or two
// records delivered together. Never await links before returning the rows.
async function* records(body: NonNullable<Response["body"]>) {
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return;
      const parts = (buffer + value).split("\n");
      buffer = parts.pop() ?? "";
      for (const record of parts) yield JSON.parse(record);
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

export class FileLinks {
  private answers?: Answers;
  private updated?: () => void;
  private active?: AbortController;
  private version = 0;
  private waiting = new Set<() => void>();
  private priority: Partial<Record<Side, () => void>> = {};

  invalidate() {
    this.version++;
    this.answers = { head: null, base: null };
    this.updated?.();
  }

  private notify() {
    for (const resume of this.waiting) resume();
  }

  // A comparison opens as a pair. Wake both pending halves together so
  // switching sides doesn't leave the other file on its old polling timer.
  private prioritize() {
    this.priority.head?.();
    this.priority.base?.();
  }

  async open(input: Query): Promise<Page> {
    const version = this.version;
    const result = await response("file_rows", {
      ...input,
      limit: 96,
      marks: true,
      navigation: true,
    });
    if (!result.body) throw Error("Missing file rows");
    const stream = records(result.body);
    const first = await stream.next();
    if (first.done) throw Error("Missing file rows");
    const page: Page = first.value;
    // Even a buffered, multi-megabyte answer must yield a paint to the page.
    requestAnimationFrame(() =>
      setTimeout(async () => {
        try {
          const answers = (await stream.next()).value;
          if (this.version !== version) return;
          this.answers = {
            head: attach(answers.head),
            base: answers.base && attach(answers.base),
          };
        } catch {
          // A broken tail can be recovered independently of the row cache.
        } finally {
          await stream.return();
        }
        this.answers ??= { head: null, base: null };
        this.updated?.();
      }, 0),
    );
    return page;
  }

  // Only a mounted viewer polls. A prefetched or revisited file already
  // holds its first batch, and resumes any unfinished side on attachment.
  watch(
    input: Query,
    page: Page,
    paint: () => void,
    signal: AbortSignal,
    fail: (error: unknown) => void,
  ) {
    this.active?.abort();
    let controller: AbortController;
    const start = () => {
      controller?.abort();
      controller = new AbortController();
      this.active = controller;
      const running = controller.signal;
      this.priority = {};
      if (!this.answers) return;
      for (const side of ["head", "base"] as const) {
        if (!page[side].lines) continue;
        const path = side === "head" ? page.path : (page.previous ?? page.path);
        this.finish(subject(input), path, side, paint, running).catch((e) => {
          if (!running.aborted) {
            controller.abort();
            this.notify();
            fail(e);
          }
        });
      }
      // Install the wake-ups before a stationary hover or queued Go sees
      // a provisional answer, including when the first tail arrives late.
      paint();
      this.notify();
    };
    this.updated = start;
    start();
    signal.addEventListener(
      "abort",
      () => {
        controller.abort();
        this.notify();
        if (this.active === controller) this.updated = undefined;
      },
      { once: true },
    );
  }

  private async finish(
    at: Comparison,
    path: string,
    side: Side,
    paint: () => void,
    signal: AbortSignal,
  ) {
    const answers = this.answers;
    if (!answers) return;
    let batch = answers[side];
    let delay = 100;
    // The first hover promotes the already running file lookup, even if it
    // has backed off. Subsequent pointer movement never starts more requests.
    let urgent = false;
    let wake: (() => void) | undefined;
    this.priority[side] = () => {
      urgent = true;
      wake?.();
      delete this.priority[side];
    };
    while (!batch || batch.pending || batch.next !== null) {
      if (batch?.pending) {
        await new Promise<void>((resolve) => {
          const timer = setTimeout(
            resolve,
            urgent ? Math.min(delay, 180) : delay,
          );
          wake = () => {
            clearTimeout(timer);
            resolve();
          };
        });
        wake = undefined;
        delay = Math.min(1500, delay * 2);
      }
      if (signal.aborted) return;
      const offset = batch && !batch.pending ? batch.next : 0;
      const more = await request<Encoded>(
        "navigation",
        { ...at, action: "links", path, side, offset },
        signal,
      );
      if (signal.aborted) return;
      // The server may evict an idle index between chunks. Restart at
      // zero instead of appending provisional results to a finished prefix.
      if (offset && more.pending) batch = null;
      else {
        const decoded = attach(more);
        if (offset && batch) {
          for (const link of decoded.links) batch.links.push(link);
          decoded.links = batch.links;
        }
        batch = decoded;
      }
      answers[side] = batch;
      paint();
      this.notify();
    }
    if (!signal.aborted) delete this.priority[side];
  }

  // Both the keyboard and the pointer consume the same stream. A semantic
  // answer is ready as soon as it arrives, even on a large, cold snapshot.
  async definition(
    side: Side,
    line: number,
    column: number,
    signal: AbortSignal,
  ): Promise<Lookup | undefined> {
    while (!signal.aborted && this.active && !this.active.signal.aborted) {
      const link = this.at(side, line, column);
      const batch = this.answers?.[side];
      if (link && !link.provisional)
        return {
          answer: link.answer,
          columns: link.columns,
          pending: false,
          incomplete: !!batch?.incomplete && !semantic(link.answer),
        };
      if (batch && !batch.pending && batch.next === null) return;
      this.prioritize();
      await new Promise<void>((resolve) => {
        const resume = () => {
          this.waiting.delete(resume);
          signal.removeEventListener("abort", resume);
          resolve();
        };
        this.waiting.add(resume);
        signal.addEventListener("abort", resume, { once: true });
      });
    }
  }

  hover(target: CodeTarget): Link | undefined {
    const { side, cell, column } = target;
    const link = this.at(side, cell.line, column);
    if (link) {
      this.prioritize();
      return link;
    }
    const batch = this.answers?.[side];
    if (batch && !batch.pending && batch.next === null) return;
    // The row can paint before the index has reached the file. Only use
    // identifier tokens here, never infer a destination from their spelling.
    const token = cell.tokens.find(
      ([a, b, kind]) =>
        a <= column &&
        column <= b &&
        /^(function|variable|method|property|type|constant|constructor|field|module|namespace)(\.|$)/.test(
          kind,
        ),
    );
    if (!token) return;
    this.prioritize();
    return {
      line: cell.line,
      columns: [token[0], token[1]],
      answer: { kind: "name_only" },
      provisional: true,
    };
  }

  attached(side: Side) {
    return !!this.answers?.[side]?.scip;
  }

  // The server supplies file order, including names without definitions.
  // Use that order for both pointer hit testing and keyboard navigation.
  private lowerBound(links: Link[], line: number, column: number) {
    let lo = 0,
      hi = links.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1,
        item = links[mid];
      if (item.line < line || (item.line === line && item.columns[1] < column))
        lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  at(side: Side, line: number, column: number) {
    const links = this.answers?.[side]?.links;
    if (!links) return;
    const link = links[this.lowerBound(links, line, column)];
    if (link?.line === line && link.columns[0] <= column) return link;
  }

  names(side: Side, line: number) {
    const links = this.answers?.[side]?.links;
    if (!links) return [];
    const start = this.lowerBound(links, line, 1);
    return links.slice(start, this.lowerBound(links, line + 1, 1));
  }

  name(target: CodeTarget) {
    const { side, cell, selection } = target;
    let column = target.column;
    let selected: Interval | undefined;
    if (selection && !selection.whole) {
      const [first, last] = ordered(selection);
      if (first.row === last.row && first.side === last.side) {
        const link = this.at(side, cell.line, first.column);
        if (
          link
            ? link.columns[0] === first.column &&
              link.columns[1] + 1 === last.column
            : /^[\p{ID_Start}_$][\p{ID_Continue}$]*$/u.test(
                cell.text.slice(
                  units(cell.text, first.column),
                  units(cell.text, last.column),
                ),
              )
        ) {
          column = first.column;
          selected = [first.column, last.column - 1];
        }
      }
    }
    const link = this.at(side, cell.line, column);
    const batch = this.answers?.[side];
    return {
      link,
      column,
      selected,
      pending: batch?.pending,
      incomplete: batch?.incomplete,
      complete: batch && !batch.pending && batch.next === null,
    };
  }
}
